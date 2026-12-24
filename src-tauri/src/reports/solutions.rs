//! Known solutions (stage 1): the owner's words for a group of the game's
//! crashes, which the crash window shows instead of the general explanation.
//!
//! The launcher downloads the whole list from crash.lapi.sh and finds its crash in
//! it here, so nothing about the crash leaves the computer for it. It asks in the
//! player's language: each solution comes in the owner's two originals and,
//! once the service has it translated, in that language too. The list is kept on
//! disk and asked again every few hours, with the tag of the copy kept.
//! Each solution is checked as strictly as the service checks it: plain words
//! of one line, no link or address, at most one of the crash window's own
//! buttons. One that fails is left out; the window shows it as plain text.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::launch::crash::CrashAction;
use crate::storage::paths::DataRoot;

pub const SOLUTIONS_URL: &str = "https://crash.lapi.sh/v1/solutions";
/// The languages the owner writes a solution in, as the service takes them; the
/// service adds the player's own where it has it translated.
pub const LANGS: [&str; 2] = ["en", "ru"];
/// The buttons a solution may offer, as the service takes them: the crash
/// window's own, none that downloads, `disable_mod` by a mod's id only.
pub const ACTIONS: [&str; 8] = [
    "open_mods",
    "open_config",
    "memory_settings",
    "java_settings",
    "loader_settings",
    "repair",
    "backups",
    "disable_mod",
];
pub const MAX_TEXT: usize = 300;
pub const MAX_SOLUTIONS: usize = 500;
/// Fixed marks in the list at most, as the service sends them.
pub const MAX_FIXED: usize = 500;
/// Groups with enough reports in the list at most, as the service sends them.
pub const MAX_ENOUGH: usize = 1000;
/// The list at most: 500 solutions of three languages each fit well within.
/// (Three: the originals and the player's.)
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// How long the kept list counts as fresh.
const FRESH: i64 = 6 * 3600;
const TIMEOUT: Duration = Duration::from_secs(15);

/// One solution as the list gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Solution {
    pub kind: String,
    pub signature: String,
    pub text: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, rename = "mod", skip_serializing_if = "Option::is_none")]
    pub mod_id: Option<String>,
}

/// A group of the game's crashes the owner marked fixed in a launcher version
/// as the list gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FixedIn {
    pub kind: String,
    pub signature: String,
    pub version: String,
}

/// The list: the owner's solutions, the fixed marks and the groups with enough reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    pub solutions: Vec<Solution>,
    pub fixed: Vec<FixedIn>,
    /// [`short_name`]s of the groups the service has enough reports of.
    pub enough: Vec<String>,
}

/// What the crash window is told about its crash: the owner's solution, the launcher
/// version the crash is fixed in when the update to it is offered, and whether
/// the developers have enough reports of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashSolution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known: Option<Known>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_in: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enough: bool,
}

/// What the crash window shows: the words in the player's language (or the
/// nearest one there is) and the button, with the jar `disable_mod` turns off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Known {
    pub text: String,
    /// The language the words are in, for the page's `lang` and direction.
    pub lang: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<CrashAction>,
    /// The jar in `mods/` that `disable_mod` turns off, found by the mod's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable: Option<String>,
    /// The mod's id, to name it on the button.
    #[serde(rename = "mod", skip_serializing_if = "Option::is_none")]
    pub mod_id: Option<String>,
}

/// The list as kept on disk.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    fetched: i64,
    /// The language it was asked in: another one asks again.
    #[serde(default)]
    lang: String,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    solutions: Vec<Solution>,
    #[serde(default)]
    fixed: Vec<FixedIn>,
    #[serde(default)]
    enough: Vec<String>,
}

impl Kept {
    fn listed(&self) -> Listed {
        Listed {
            solutions: self.solutions.clone(),
            fixed: self.fixed.clone(),
            enough: self.enough.clone(),
        }
    }
}

/// Plain words for a player: one line, no control or direction characters, no
/// link or address, no markup.
pub fn text_ok(text: &str) -> bool {
    let n = text.chars().count();
    let lower = text.to_lowercase();
    (1..=MAX_TEXT).contains(&n)
        && text.trim() == text
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{FEFF}'
                        | '<'
                        | '>'
                        | '`'
                )
        })
        && !["://", "www.", "@", "http"]
            .iter()
            .any(|w| lower.contains(w))
}

/// A mod's id as loaders write them.
pub fn mod_ok(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b))
}

/// A cause as the launcher names them, and a signature of one line.
fn key_ok(kind: &str, signature: &str) -> bool {
    (1..=40).contains(&kind.len())
        && kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        && (1..=300).contains(&signature.len())
        && !signature.chars().any(char::is_control)
}

/// Whether a solution from the list may be shown.
pub fn fine(s: &Solution) -> bool {
    key_ok(&s.kind, &s.signature)
        && !s.text.is_empty()
        && s.text.len() <= LANGS.len() + 1
        && s.text
            .iter()
            .all(|(lang, text)| crate::i18n::TAGS.contains(&lang.as_str()) && text_ok(text))
        // The player's language beside the originals, one at most.
        && s.text.keys().filter(|l| !LANGS.contains(&l.as_str())).count() <= 1
        && match (s.action.as_deref(), s.mod_id.as_deref()) {
            (None, None) => true,
            (Some("disable_mod"), Some(id)) => mod_ok(id),
            (Some(action), None) => action != "disable_mod" && ACTIONS.contains(&action),
            _ => false,
        }
}

/// A launcher version's numbers (`1.1.1`, `1.1.1-beta` as `1.1.1`); none for
/// anything else.
fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let v = semver::Version::parse(version).ok()?;
    Some((v.major, v.minor, v.patch))
}

/// Whether a fixed mark may be used: a cause and signature as the launcher names
/// them, and a release's version.
pub fn fixed_fine(f: &FixedIn) -> bool {
    key_ok(&f.kind, &f.signature)
        && f.version.len() <= 32
        && numbers(&f.version).is_some()
        && !f.version.contains('-')
        && !f.version.contains('+')
}

/// A crash's group as the list names those with enough reports: 16 hex of a SHA-256, as
/// the service makes it (`services/crash/src/solutions.rs`).
pub fn short_name(kind: &str, signature: &str) -> String {
    use sha2::Digest;
    hex::encode(&sha2::Sha256::digest(format!("{kind}|{signature}"))[..8])
}

fn short_ok(name: &str) -> bool {
    name.len() == 16
        && name
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The list from the service's answer:
/// `{"schema":1,"solutions":[…],"fixed":[…],"enough":[…]}`, only the solutions, marks
/// and short names that may be used, at most [`MAX_SOLUTIONS`], [`MAX_FIXED`] and
/// [`MAX_ENOUGH`]. None when the answer is not the list at all.
pub fn parse(body: &[u8]) -> Option<Listed> {
    #[derive(Deserialize)]
    struct List {
        schema: u32,
        solutions: Vec<serde_json::Value>,
        #[serde(default)]
        fixed: Vec<serde_json::Value>,
        #[serde(default)]
        enough: Vec<serde_json::Value>,
    }
    let list: List = serde_json::from_slice(body).ok()?;
    if list.schema != 1 {
        return None;
    }
    Some(Listed {
        solutions: list
            .solutions
            .into_iter()
            .take(MAX_SOLUTIONS)
            .filter_map(|v| serde_json::from_value::<Solution>(v).ok())
            .filter(fine)
            .collect(),
        fixed: list
            .fixed
            .into_iter()
            .take(MAX_FIXED)
            .filter_map(|v| serde_json::from_value::<FixedIn>(v).ok())
            .filter(fixed_fine)
            .collect(),
        enough: list
            .enough
            .into_iter()
            .take(MAX_ENOUGH)
            .filter_map(|v| serde_json::from_value::<String>(v).ok())
            .filter(|name| short_ok(name))
            .collect(),
    })
}

/// The version the crash is fixed in, when it is newer than the launcher that
/// runs (`running`) and the update the launcher offers (`offered`) reaches it:
/// the crash window then offers that update instead of the crash's own fixes.
pub fn fixed_in(
    fixed: &[FixedIn],
    kind: &str,
    signature: &str,
    running: &str,
    offered: Option<&str>,
) -> Option<String> {
    let mark = fixed
        .iter()
        .find(|f| f.kind == kind && f.signature == signature && fixed_fine(f))?;
    let fixed = numbers(&mark.version)?;
    let newer = numbers(running).is_some_and(|running| running < fixed);
    let reached = offered
        .and_then(numbers)
        .is_some_and(|offered| offered >= fixed);
    (newer && reached).then(|| mark.version.clone())
}

/// The words in `lang`, else in either original, else any.
fn words<'a>(s: &'a Solution, lang: &str) -> Option<(&'a str, &'a str)> {
    let base = lang.split('-').next().unwrap_or(lang);
    [lang, base, "en", "ru"]
        .iter()
        .find_map(|l| s.text.get_key_value(*l))
        .or_else(|| s.text.iter().next())
        .map(|(l, t)| (l.as_str(), t.as_str()))
}

fn action_of(name: &str) -> Option<CrashAction> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
}

/// The crash's solution in the list, for a player reading `lang`; a
/// `disable_mod` whose jar is not found in `mods` loses its button.
pub fn find(
    list: &[Solution],
    kind: &str,
    signature: &str,
    lang: &str,
    mods: Option<&Path>,
) -> Option<Known> {
    let s = list
        .iter()
        .find(|s| s.kind == kind && s.signature == signature && fine(s))?;
    let (lang, text) = words(s, lang)?;
    let mut known = Known {
        text: text.to_owned(),
        lang: lang.to_owned(),
        action: s.action.as_deref().and_then(action_of),
        disable: None,
        mod_id: s.mod_id.clone(),
    };
    if known.action == Some(CrashAction::DisableMod) {
        known.disable = mods
            .zip(s.mod_id.as_deref())
            .and_then(|(mods, id)| crate::launch::crash::fix::jar_of_mod(mods, id));
        if known.disable.is_none() {
            known.action = None;
        }
    }
    Some(known)
}

fn kept_path(root: &DataRoot) -> PathBuf {
    root.path().join("reports").join("solutions.json")
}

fn read_kept(path: &Path) -> Option<Kept> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > MAX_BYTES * 2 {
        return None;
    }
    let mut kept: Kept = serde_json::from_slice(&bytes).ok()?;
    // What is on disk is checked again: it may be older than today's rules.
    kept.solutions.truncate(MAX_SOLUTIONS);
    kept.solutions.retain(fine);
    kept.fixed.truncate(MAX_FIXED);
    kept.fixed.retain(fixed_fine);
    kept.enough.truncate(MAX_ENOUGH);
    kept.enough.retain(|name| short_ok(name));
    Some(kept)
}

fn write_kept(path: &Path, kept: &Kept) {
    let Ok(bytes) = serde_json::to_vec(kept) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let part = path.with_extension("json.part");
    if std::fs::write(&part, bytes).is_ok() {
        let _ = std::fs::rename(&part, path);
    }
}

/// The list in `lang` (a launcher language): the kept one while fresh and in it,
/// else asked again (with the kept one's tag when it is in it); offline or on any
/// failure, the kept one however old, or none.
pub async fn list(
    client: &crate::net::PublicClient,
    root: &DataRoot,
    lang: &'static str,
    now: i64,
) -> Listed {
    let path = kept_path(root);
    let kept = {
        let path = path.clone();
        tauri::async_runtime::spawn_blocking(move || read_kept(&path))
            .await
            .ok()
            .flatten()
    };
    let same_lang = kept.as_ref().is_some_and(|k| k.lang == lang);
    if let Some(kept) = &kept
        && same_lang
        && (0..FRESH).contains(&(now - kept.fetched))
    {
        return kept.listed();
    }
    let tag = kept
        .as_ref()
        .filter(|_| same_lang)
        .and_then(|k| k.tag.as_deref());
    let fetched = fetch(client, lang, tag).await;
    let fresh = match (fetched, kept) {
        (Some(Fetched::Same), Some(mut kept)) if same_lang => {
            kept.fetched = now;
            kept
        }
        (Some(Fetched::List(listed, tag)), _) => Kept {
            fetched: now,
            lang: lang.to_owned(),
            tag,
            solutions: listed.solutions,
            fixed: listed.fixed,
            enough: listed.enough,
        },
        (_, kept) => {
            return kept.map(|k| k.listed()).unwrap_or_default();
        }
    };
    let listed = fresh.listed();
    let _ = tauri::async_runtime::spawn_blocking(move || write_kept(&path, &fresh)).await;
    listed
}

enum Fetched {
    Same,
    List(Listed, Option<String>),
}

async fn fetch(
    client: &crate::net::PublicClient,
    lang: &str,
    tag: Option<&str>,
) -> Option<Fetched> {
    let mut url = url::Url::parse(SOLUTIONS_URL).ok()?;
    url.query_pairs_mut().append_pair("lang", lang);
    let url = crate::routes::on_way(crate::routes::Service::Crash, &url);
    let tag_header = tag.filter(|t| tag_ok(t));
    let (status, headers, body) = client
        .fetch_document(
            &url,
            |mut request| {
                request = request.timeout(TIMEOUT);
                // A tag as the service makes them only: quoted hex.
                if let Some(tag) = tag_header {
                    request = request.header(reqwest::header::IF_NONE_MATCH, tag);
                }
                request
            },
            MAX_BYTES,
        )
        .await
        .ok()?;
    match status.as_u16() {
        304 if tag.is_some() => Some(Fetched::Same),
        200 => {
            let tag = headers
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .filter(|t| tag_ok(t))
                .map(str::to_owned);
            parse(&body).map(|list| Fetched::List(list, tag))
        }
        _ => None,
    }
}

fn tag_ok(tag: &str) -> bool {
    tag.len() <= 64
        && tag.len() >= 3
        && tag.starts_with('"')
        && tag.ends_with('"')
        && tag[1..tag.len() - 1].bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn jar(dir: &Path, name: &str, id: &str, needs: &[&str]) {
        let depends: serde_json::Map<String, serde_json::Value> = needs
            .iter()
            .map(|n| ((*n).to_owned(), serde_json::Value::from("*")))
            .collect();
        let manifest =
            json!({ "schemaVersion": 1, "id": id, "version": "1.0.0", "depends": depends });
        let file = std::fs::File::create(dir.join(name)).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(manifest.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    fn one(text: &[(&str, &str)], action: Option<&str>, id: Option<&str>) -> Solution {
        Solution {
            kind: "missing_dependency".into(),
            signature: "missing_dependency:geckolib>fabric-api".into(),
            text: text
                .iter()
                .map(|(l, t)| ((*l).to_owned(), (*t).to_owned()))
                .collect(),
            action: action.map(str::to_owned),
            mod_id: id.map(str::to_owned),
        }
    }

    #[test]
    fn only_plain_words_and_our_buttons_are_shown() {
        let ok = "Нужен Fabric API: поставьте его или выключите GeckoLib.";
        assert!(fine(&one(&[("ru", ok)], None, None)));
        assert!(fine(&one(
            &[("ru", ok)],
            Some("disable_mod"),
            Some("geckolib")
        )));
        assert!(fine(&one(&[("ar", "أعد التثبيت.")], Some("repair"), None)));
        for text in [
            "",
            " x",
            "a\nb",
            "see https://x.example",
            "HTTP x",
            "www.x.example",
            "me@x.example",
            "<img>",
            "`rm`",
            "a\u{202E}b",
            "a\u{200B}b",
            "a\u{FEFF}b",
            &"я".repeat(MAX_TEXT + 1),
        ] {
            assert!(!fine(&one(&[("ru", text)], None, None)), "{text:?}");
        }
        // The player's language beside the originals: one, and one of ours.
        assert!(fine(&one(&[("en", "Fine."), ("de", ok)], None, None)));
        assert!(!fine(&one(&[("xx", ok)], None, None)));
        assert!(!fine(&one(&[("de", ok), ("fr", ok)], None, None)));
        assert!(!fine(&one(&[], None, None)));
        for (action, id) in [
            (Some("disable_mod"), None),
            (Some("disable_mod"), Some("../x")),
            (Some("disable_mod"), Some("GeckoLib")),
            (Some("repair"), Some("geckolib")),
            (Some("update_mod"), None),
            (Some("install_java"), None),
            (Some("raise_memory"), None),
            (None, Some("geckolib")),
        ] {
            assert!(!fine(&one(&[("ru", ok)], action, id)), "{action:?} {id:?}");
        }
        let mut odd = one(&[("ru", ok)], None, None);
        odd.kind = "Kind Of".into();
        assert!(!fine(&odd));
        odd.kind = "unknown".into();
        odd.signature = "a\u{0}b".into();
        assert!(!fine(&odd));
    }

    #[test]
    fn the_list_is_read_strictly_and_its_bad_entries_left_out() {
        let good = json!({ "kind": "unknown", "signature": "unknown:x",
            "text": { "en": "Repair the installation." }, "action": "repair" });
        let body = json!({ "schema": 1, "solutions": [
            good,
            { "kind": "unknown", "signature": "unknown:y", "text": { "en": "see http://x" } },
            { "kind": "unknown", "signature": "unknown:z", "text": { "en": "x" }, "run": "calc" },
            "junk",
            42,
        ]});
        let list = parse(body.to_string().as_bytes()).unwrap().solutions;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].action.as_deref(), Some("repair"));
        assert!(parse(br#"{"schema":2,"solutions":[]}"#).is_none());
        assert!(parse(b"[]").is_none());
        assert!(parse(b"<html>").is_none());
        let many: Vec<_> = (0..MAX_SOLUTIONS + 50)
            .map(|n| {
                json!({ "kind": "unknown", "signature": format!("unknown:{n}"),
                "text": { "en": "Repair." } })
            })
            .collect();
        let body = json!({ "schema": 1, "solutions": many });
        assert_eq!(
            parse(body.to_string().as_bytes()).unwrap().solutions.len(),
            MAX_SOLUTIONS
        );
    }

    #[test]
    fn fixed_marks_are_read_strictly_and_offered_only_with_the_update_that_has_the_fix() {
        let mark = |version: &str| {
            json!({ "kind": "game_crash", "signature": "game_crash:description=Loading JNA",
                "version": version })
        };
        // A list without marks (an older service) reads as none.
        let old = parse(br#"{"schema":1,"solutions":[]}"#).unwrap();
        assert!(old.fixed.is_empty());
        let body = json!({ "schema": 1, "solutions": [], "fixed": [
            mark("1.1.1"),
            mark("1.1"),
            mark("1.1.1-beta"),
            mark("x.y.z"),
            mark(&"1".repeat(40)),
            { "kind": "Game Crash", "signature": "x", "version": "1.1.1" },
            { "kind": "unknown", "signature": "unknown:x", "version": "1.1.1", "run": "calc" },
            "junk",
        ]});
        let fixed = parse(body.to_string().as_bytes()).unwrap().fixed;
        assert_eq!(fixed.len(), 1);
        let (k, sig) = ("game_crash", "game_crash:description=Loading JNA");
        // Offered when the running launcher is older and the update reaches the fix.
        assert_eq!(
            fixed_in(&fixed, k, sig, "1.1.0", Some("1.1.1")).as_deref(),
            Some("1.1.1")
        );
        assert_eq!(
            fixed_in(&fixed, k, sig, "1.0.9", Some("1.2.0")).as_deref(),
            Some("1.1.1")
        );
        for (running, offered) in [
            // The fix is already here (a test build of it counts).
            ("1.1.1", Some("1.1.2")),
            ("1.1.1-beta", Some("1.1.2")),
            ("1.2.0", Some("1.2.1")),
            // No update, or one that stops short of the fix.
            ("1.1.0", None),
            ("1.1.0", Some("1.1.0")),
            ("1.0.9", Some("1.1.0")),
            ("junk", Some("1.1.1")),
            ("1.1.0", Some("junk")),
        ] {
            assert_eq!(
                fixed_in(&fixed, k, sig, running, offered),
                None,
                "{running} {offered:?}"
            );
        }
        assert_eq!(
            fixed_in(&fixed, k, "game_crash:other", "1.1.0", Some("1.1.1")),
            None
        );
        let many: Vec<_> = (0..MAX_FIXED + 50)
            .map(|n| json!({ "kind": "unknown", "signature": format!("unknown:{n}"), "version": "1.0.0" }))
            .collect();
        let body = json!({ "schema": 1, "solutions": [], "fixed": many });
        assert_eq!(
            parse(body.to_string().as_bytes()).unwrap().fixed.len(),
            MAX_FIXED
        );
    }

    #[test]
    fn groups_with_enough_reports_are_known_by_their_short_names() {
        // The service's test holds the same pair.
        let name = short_name("game_crash", "game_crash:x");
        assert_eq!(name, "2e816b4b88bc4c07");
        // An older service sends none.
        let old = parse(br#"{"schema":1,"solutions":[]}"#).unwrap();
        assert!(old.enough.is_empty());
        let body = json!({ "schema": 1, "solutions": [], "enough": [
            name, "ABCDEF0123456789", "abc", "../../../../etc/pw", 42, { "x": 1 },
        ]});
        assert_eq!(
            parse(body.to_string().as_bytes()).unwrap().enough,
            [name.as_str()]
        );
        let many: Vec<_> = (0..MAX_ENOUGH + 50).map(|n| format!("{n:016x}")).collect();
        let body = json!({ "schema": 1, "solutions": [], "enough": many });
        let listed = parse(body.to_string().as_bytes()).unwrap();
        assert_eq!(listed.enough.len(), MAX_ENOUGH);
        // Kept on disk with the rest; a list kept before it had them reads as none.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("solutions.json");
        let kept = Kept {
            enough: vec![name.clone(), "junk".into()],
            ..Kept::default()
        };
        write_kept(&path, &kept);
        assert_eq!(read_kept(&path).unwrap().listed().enough, [name.as_str()]);
        std::fs::write(&path, br#"{"fetched":1}"#).unwrap();
        assert!(read_kept(&path).unwrap().listed().enough.is_empty());
    }

    #[test]
    fn the_crash_finds_its_solution_in_the_players_language() {
        let list = vec![
            one(
                &[
                    ("ru", "Поставьте Fabric API."),
                    ("en", "Install Fabric API."),
                    ("de", "Installiere die Fabric API."),
                ],
                Some("open_mods"),
                None,
            ),
            Solution {
                kind: "unknown".into(),
                signature: "unknown:x".into(),
                ..one(&[("ar", "أعد التثبيت.")], None, None)
            },
        ];
        let sig = "missing_dependency:geckolib>fabric-api";
        let ru = find(&list, "missing_dependency", sig, "ru", None).unwrap();
        assert_eq!(
            (ru.text.as_str(), ru.lang.as_str()),
            ("Поставьте Fabric API.", "ru")
        );
        assert_eq!(ru.action, Some(CrashAction::OpenMods));
        let de = find(&list, "missing_dependency", sig, "de", None).unwrap();
        assert_eq!(de.lang, "de");
        let fr = find(&list, "missing_dependency", sig, "fr", None).unwrap();
        assert_eq!(fr.lang, "en");
        // A tag with its region finds its language's text.
        let regional = vec![one(
            &[
                ("ar", "\u{062b}\u{0628}\u{0651}\u{062a}."),
                ("en", "Install."),
            ],
            None,
            None,
        )];
        let k = "missing_dependency";
        assert_eq!(find(&regional, k, sig, "ar-EG", None).unwrap().lang, "ar");
        assert_eq!(
            find(&list, "unknown", "unknown:x", "ru", None)
                .unwrap()
                .lang,
            "ar"
        );
        assert!(
            find(
                &list,
                "missing_dependency",
                "missing_dependency:other",
                "ru",
                None
            )
            .is_none()
        );
        assert!(find(&list, "unknown", sig, "ru", None).is_none());
    }

    #[test]
    fn a_mod_is_turned_off_only_when_its_jar_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let list = vec![one(
            &[("en", "Turn GeckoLib off.")],
            Some("disable_mod"),
            Some("geckolib"),
        )];
        let sig = "missing_dependency:geckolib>fabric-api";
        // No such jar: the words stay, the button goes.
        let known = find(&list, "missing_dependency", sig, "en", Some(dir.path())).unwrap();
        assert_eq!((known.action, known.disable), (None, None));
        let known = find(&list, "missing_dependency", sig, "en", None).unwrap();
        assert_eq!(known.action, None);
        // Its jar: the button turns that one off.
        jar(dir.path(), "geckolib-4.2.jar", "geckolib", &[]);
        jar(dir.path(), "other-1.0.jar", "other", &[]);
        let known = find(&list, "missing_dependency", sig, "en", Some(dir.path())).unwrap();
        assert_eq!(known.action, Some(CrashAction::DisableMod));
        assert_eq!(known.disable.as_deref(), Some("geckolib-4.2.jar"));
        // Another mod needs it: no button.
        jar(dir.path(), "needs-1.0.jar", "needs", &["geckolib"]);
        let known = find(&list, "missing_dependency", sig, "en", Some(dir.path())).unwrap();
        assert_eq!((known.action, known.disable), (None, None));
        // Never a mod nearly all others need.
        let kept = vec![one(&[("en", "x")], Some("disable_mod"), Some("fabric-api"))];
        let known = find(&kept, "missing_dependency", sig, "en", Some(dir.path())).unwrap();
        assert_eq!(known.action, None);
    }

    #[test]
    fn the_kept_list_is_checked_again_and_its_tag_only_hex() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("solutions.json");
        write_kept(
            &path,
            &Kept {
                fetched: 5,
                lang: "en".into(),
                tag: Some("\"0a1b\"".into()),
                solutions: vec![
                    one(&[("en", "Fine words.")], None, None),
                    one(&[("en", "see http://x")], None, None),
                ],
                enough: Vec::new(),
                fixed: vec![
                    FixedIn {
                        kind: "unknown".into(),
                        signature: "unknown:x".into(),
                        version: "1.1.1".into(),
                    },
                    FixedIn {
                        kind: "unknown".into(),
                        signature: "unknown:y".into(),
                        version: "1.1".into(),
                    },
                ],
            },
        );
        let kept = read_kept(&path).unwrap();
        assert_eq!((kept.fetched, kept.solutions.len()), (5, 1));
        assert_eq!(kept.fixed.len(), 1);
        assert!(tag_ok("\"0a1b\""));
        for bad in ["0a1b", "\"x\r\nSet-Cookie: a\"", "\"\"", "\"zz\""] {
            assert!(!tag_ok(bad), "{bad:?}");
        }
        std::fs::write(&path, b"junk").unwrap();
        assert!(read_kept(&path).is_none());
    }
}

/// The service takes only these languages and buttons
/// (`services/crash/src/solutions.rs`): the launcher's are the same.
#[cfg(dev_tree)]
#[test]
fn the_words_are_the_services() {
    let source = include_str!("../../../services/crash/src/solutions.rs");
    let originals = include_str!("../../../services/service-texts/src/translated.rs");
    let list_in = |source: &str, name: &str| -> Vec<String> {
        let start = source.find(&format!("pub const {name}: [&str; ")).unwrap();
        let rest = &source[start..];
        let body = &rest[rest.find("= [").unwrap() + 3..rest.find("];").unwrap()];
        body.split(',')
            .map(|w| w.trim().trim_matches('"').to_owned())
            .filter(|w| !w.is_empty())
            .collect()
    };
    // The service's languages are the originals the translator works from.
    assert!(source.contains("pub const LANGS: [&str; 2] = service_texts::translated::ORIGINALS;"));
    assert_eq!(list_in(originals, "ORIGINALS"), LANGS);
    assert_eq!(list_in(source, "ACTIONS"), ACTIONS);
    assert!(source.contains(&format!("pub const MAX_TEXT: usize = {MAX_TEXT};")));
    assert!(source.contains(&format!(
        "pub const MAX_SOLUTIONS: usize = {MAX_SOLUTIONS};"
    )));
}
