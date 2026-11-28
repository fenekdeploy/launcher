//! The game's language: the game speaks the launcher's language until the
//! player picks another, in the game or in Settings → Game.
//!
//! Which game language a launcher language means is data, not code: the list of the
//! game's languages with their own names and the launcher tags (BCP 47) that pick each
//! one comes signed from the update server (`shared/game-languages.json`) and is
//! built in as well. Either is read the same strict way: plain codes, short names, at
//! most [`MAX_LANGUAGES`].
//!
//! The launcher writes a language only where that version of the game has it: the
//! game falls back to `en_us` for a code it does not know and writes `en_us` back,
//! which would read as the player's own choice.

use std::collections::BTreeSet;
use std::io::{self, Read};

use serde::Serialize;
use serde_json::Value;

use super::options::{Form, Lines};
use crate::storage::models::ArtifactRole;
use crate::storage::paths::{DataRoot, InstanceId};
use crate::storage::reconcile::{self, LockState};

/// The game's languages as the launcher was built with them.
const BUILT_IN: &str = include_str!("../../../shared/game-languages.json");

/// The most languages taken (the game has about 150).
pub const MAX_LANGUAGES: usize = 400;
/// The most launcher tags one language is picked by.
const MAX_TAGS: usize = 8;
/// The longest name or region, in characters.
const MAX_NAME: usize = 64;
/// The largest asset index read (the newest is under 1 MB).
const MAX_INDEX_BYTES: u64 = 16 * 1024 * 1024;
/// The language the game is made in: every version has it.
pub const ENGLISH: &str = "en_us";

/// One language of the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLanguage {
    /// The game's code, lower case: `pt_br`.
    pub code: String,
    /// Its name in itself ("Deutsch" for `de_de`).
    pub name: String,
    /// Its region in itself ("Deutschland").
    pub region: String,
    /// Launcher tags that pick it: `pt-BR`, `zh-Hant`.
    #[serde(skip)]
    pub tags: Vec<String>,
}

/// A code of the game's form: `pt_br`, `bar`, `cbk_zam`, `zlm_arab`.
pub fn plain_code(code: &str) -> bool {
    let mut parts = code.split('_');
    let first = parts.next().unwrap_or_default();
    let second = parts.next();
    let letters = |p: &str, min: usize| {
        (min..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_lowercase())
    };
    letters(first, 2)
        && second.is_none_or(|p| {
            (2..=8).contains(&p.len())
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
        && parts.next().is_none()
}

/// A tag of BCP 47's form, short.
fn plain_tag(tag: &str) -> bool {
    (2..=35).contains(&tag.len())
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !tag.starts_with('-')
        && !tag.ends_with('-')
}

fn plain_name(name: &str) -> bool {
    let count = name.chars().count();
    (1..=MAX_NAME).contains(&count) && !name.chars().any(char::is_control)
}

/// The languages `data` holds, or `None` when any of it is not of the form: one bad
/// entry refuses the whole list, so a damaged file never half-applies.
pub fn parse(data: &Value) -> Option<Vec<GameLanguage>> {
    let list = data.get("languages")?.as_array()?;
    if list.is_empty() || list.len() > MAX_LANGUAGES {
        return None;
    }
    let mut codes = BTreeSet::new();
    let mut tags_seen = BTreeSet::new();
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let code = entry.get("code")?.as_str()?;
        let name = entry.get("name")?.as_str()?;
        let region = entry.get("region")?.as_str()?;
        if !plain_code(code) || !plain_name(name) || !plain_name(region) {
            return None;
        }
        if !codes.insert(code.to_owned()) {
            return None;
        }
        let mut tags = Vec::new();
        if let Some(list) = entry.get("tags") {
            let list = list.as_array()?;
            if list.len() > MAX_TAGS {
                return None;
            }
            for tag in list {
                let tag = tag.as_str()?;
                if !plain_tag(tag) || !tags_seen.insert(tag.to_ascii_lowercase()) {
                    return None;
                }
                tags.push(tag.to_owned());
            }
        }
        out.push(GameLanguage {
            code: code.to_owned(),
            name: name.to_owned(),
            region: region.to_owned(),
            tags,
        });
    }
    out.iter().any(|l| l.code == ENGLISH).then_some(out)
}

/// The built-in list.
pub fn built_in() -> Vec<GameLanguage> {
    serde_json::from_str(BUILT_IN)
        .ok()
        .and_then(|data| parse(&data))
        .unwrap_or_default()
}

/// The list in use: the signed one while it holds, else the built-in one.
pub fn table() -> Vec<GameLanguage> {
    crate::signed_data::current(crate::signed_data::GAME_LANGUAGES)
        .and_then(|data| parse(&data))
        .unwrap_or_else(built_in)
}

/// The game language a launcher language means: the tag itself, then without its
/// region, then its language alone (`pt-BR`, `zh-Hant-TW` → `zh-Hant`, `de-AT` → `de`).
pub fn for_tag<'a>(table: &'a [GameLanguage], tag: &str) -> Option<&'a GameLanguage> {
    let parts: Vec<&str> = tag.split('-').collect();
    let mut tries: Vec<String> = Vec::new();
    for len in (1..=parts.len()).rev() {
        tries.push(parts[..len].join("-"));
    }
    // `language-REGION` when a script came between: `sr-Latn-RS` → `sr-RS`.
    if parts.len() == 3 {
        tries.insert(1, format!("{}-{}", parts[0], parts[2]));
    }
    tries.iter().find_map(|wanted| {
        table
            .iter()
            .find(|l| l.tags.iter().any(|t| t.eq_ignore_ascii_case(wanted)))
    })
}

/// What the player chose in Settings → Game, as kept in `settings.json`
/// (`gameSettings.lang`): missing for a launcher from before empty for "Same as
/// the launcher", else a game code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// Not decided yet: settings from before.
    Unset,
    /// The launcher's language.
    Launcher,
    /// This game language.
    Game(String),
}

impl Choice {
    /// From the stored text; a code of another form means the launcher's language.
    pub fn from_stored(value: Option<&str>) -> Self {
        match value {
            None => Self::Unset,
            Some(code) if plain_code(code) => Self::Game(code.to_owned()),
            Some(_) => Self::Launcher,
        }
    }

    /// The stored text.
    pub fn stored(&self) -> Option<&str> {
        match self {
            Self::Unset => None,
            Self::Launcher => Some(""),
            Self::Game(code) => Some(code),
        }
    }

    /// The first decision, for settings from before a language the player had
    /// picked in a game (the kept `lang`, other than `en_us` and the launcher's own)
    /// stays; otherwise the game follows the launcher.
    pub fn decided(&self, kept: Option<&str>, launcher: Option<&str>) -> Self {
        match self {
            Self::Unset => match kept {
                Some(code) if plain_code(code) && code != ENGLISH && Some(code) != launcher => {
                    Self::Game(code.to_owned())
                }
                _ => Self::Launcher,
            },
            other => other.clone(),
        }
    }

    /// The game code wanted, before asking the version.
    pub fn wanted(&self, launcher: Option<&str>) -> Option<String> {
        match self {
            Self::Unset | Self::Launcher => launcher.map(str::to_owned),
            Self::Game(code) => Some(code.clone()),
        }
    }
}

/// Whether this installation's game has `code`: its asset index names
/// `minecraft/lang/<code>.json` (1.13 on) or `.lang` (1.6 to 1.12), or, for older
/// games, its jar holds `lang/<code>.lang`. `en_us` always. Unknown means no.
pub fn version_has(root: &DataRoot, id: InstanceId, code: &str) -> bool {
    if code == ENGLISH {
        return true;
    }
    if !plain_code(code) {
        return false;
    }
    let Ok(LockState::Complete(lock)) = reconcile::read_lock(&root.install_lock(id)) else {
        return false;
    };
    if index_has(&root.asset_index_source(&lock.asset_index.sha1), code) {
        return true;
    }
    let Some(client) = lock
        .artifacts
        .iter()
        .find(|a| a.role == ArtifactRole::Client)
    else {
        return false;
    };
    // Paths in the lock are relative to the data root and never climb out of it.
    if client
        .path
        .split('/')
        .any(|part| part == ".." || part.is_empty())
    {
        return false;
    }
    jar_has(&root.path().join(&client.path), code)
}

/// Whether the asset index at `path` names the language.
pub fn index_has(path: &std::path::Path, code: &str) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut text = String::new();
    if file
        .take(MAX_INDEX_BYTES + 1)
        .read_to_string(&mut text)
        .is_err()
        || text.len() as u64 > MAX_INDEX_BYTES
    {
        return false;
    }
    let Ok(index) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    let Some(objects) = index.get("objects").and_then(Value::as_object) else {
        return false;
    };
    objects.keys().any(|key| {
        key.strip_prefix("minecraft/lang/")
            .and_then(|name| {
                name.strip_suffix(".json")
                    .or_else(|| name.strip_suffix(".lang"))
            })
            .is_some_and(|name| name.eq_ignore_ascii_case(code))
    })
}

/// Whether the game jar at `path` holds `lang/<code>.lang` (the games before 1.6).
pub fn jar_has(path: &std::path::Path, code: &str) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(jar) = zip::ZipArchive::new(io::BufReader::new(file)) else {
        return false;
    };
    jar.file_names().any(|name| {
        name.ok().is_some_and(|name| {
            name.strip_prefix("lang/")
                .and_then(|n| n.strip_suffix(".lang"))
                .is_some_and(|n| n.eq_ignore_ascii_case(code))
        })
    })
}

/// Writes the language into a brand-new `options.txt`, for an installation whose
/// settings the shared ones do not write (its own settings, or the language group
/// off): a file the game made is the player's. `game` is the data version of the
/// game (0 before 1.10); without it no file is made. Returns whether it was written.
pub fn into_new_file(
    root: &DataRoot,
    id: InstanceId,
    game: Option<u32>,
    code: &str,
) -> io::Result<bool> {
    if !plain_code(code) {
        return Ok(false);
    }
    let Some(data) = game else {
        return Ok(false);
    };
    let _one = crate::sync::lock(&super::KEPT);
    let dir = root.game_dir(id);
    if super::read_options(&dir)?.is_some() {
        return Ok(false);
    }
    let mut lines = Lines::empty();
    if data > 0 {
        lines.set_data_version(data);
    }
    let form = Form {
        data,
        modifiers: false,
    };
    let Some(value) = super::options::encode("lang", code, form) else {
        return Ok(false);
    };
    lines.set("lang", &value);
    std::fs::create_dir_all(&dir)?;
    crate::storage::atomic::write(&dir.join(super::OPTIONS), lines.text().as_bytes())?;
    Ok(true)
}

/// The kept `lang` of the shared settings, if any.
pub fn kept(root: &DataRoot) -> Option<String> {
    let kept = super::load(&super::kept_path(root));
    kept.values.get("lang").cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_list_reads_and_has_every_launcher_language() {
        let table = built_in();
        assert!(table.len() > 100, "{}", table.len());
        for (tag, code) in [
            ("en", "en_us"),
            ("ru", "ru_ru"),
            ("ar", "ar_sa"),
            ("ru-RU", "ru_ru"),
            ("pt-BR", "pt_br"),
            ("pt", "pt_pt"),
            ("zh-Hans", "zh_cn"),
            ("zh-Hant", "zh_tw"),
            ("zh-Hant-TW", "zh_tw"),
            ("es-419", "es_mx"),
            ("sr-Latn-RS", "sr_cs"),
            ("uk", "uk_ua"),
            ("kk", "kk_kz"),
        ] {
            assert_eq!(
                for_tag(&table, tag).map(|l| l.code.as_str()),
                Some(code),
                "{tag}"
            );
        }
        assert!(for_tag(&table, "xx").is_none());
    }

    #[test]
    fn junk_refuses_the_whole_list() {
        let en = serde_json::json!({"code": "en_us", "name": "English", "region": "US"});
        assert!(parse(&serde_json::json!({"languages": [en.clone()]})).is_some());
        for bad in [
            serde_json::json!({"code": "../x", "name": "a", "region": "b"}),
            serde_json::json!({"code": "RU_RU", "name": "a", "region": "b"}),
            serde_json::json!({"code": "ru_ru", "name": "", "region": "b"}),
            serde_json::json!({"code": "ru_ru", "name": "a\nb", "region": "b"}),
            serde_json::json!({"code": "ru_ru", "name": "a", "region": "b", "tags": ["a b"]}),
            serde_json::json!({"code": "en_us", "name": "a", "region": "b"}),
            serde_json::json!({"code": "ru_ru", "name": "a", "region": "b", "tags": "ru"}),
        ] {
            assert!(
                parse(&serde_json::json!({"languages": [en.clone(), bad.clone()]})).is_none(),
                "{bad}"
            );
        }
        // No `en_us`: refused.
        assert!(
            parse(
                &serde_json::json!({"languages": [{"code": "ru_ru", "name": "a", "region": "b"}]})
            )
            .is_none()
        );
    }

    #[test]
    fn codes_of_the_game_form() {
        for good in ["ru_ru", "bar", "cbk_zam", "zlm_arab", "be_latn", "en_us"] {
            assert!(plain_code(good), "{good}");
        }
        for bad in [
            "", "r", "ru_", "_ru", "ru_ru_ru", "RU_ru", "ru-ru", "ru_ru\n", "../en",
        ] {
            assert!(!plain_code(bad), "{bad}");
        }
    }

    #[test]
    fn the_first_decision_keeps_a_language_the_player_picked() {
        let unset = Choice::Unset;
        assert_eq!(unset.decided(None, Some("ru_ru")), Choice::Launcher);
        assert_eq!(
            unset.decided(Some("en_us"), Some("ru_ru")),
            Choice::Launcher
        );
        assert_eq!(
            unset.decided(Some("ru_ru"), Some("ru_ru")),
            Choice::Launcher
        );
        assert_eq!(
            unset.decided(Some("uk_ua"), Some("ru_ru")),
            Choice::Game("uk_ua".to_owned())
        );
        assert_eq!(
            Choice::Launcher.decided(Some("uk_ua"), Some("ru_ru")),
            Choice::Launcher
        );
        assert_eq!(Choice::from_stored(Some("")), Choice::Launcher);
        assert_eq!(Choice::from_stored(Some("x y")), Choice::Launcher);
        assert_eq!(Choice::from_stored(None), Choice::Unset);
        assert_eq!(
            Choice::Launcher.wanted(Some("ar_sa")).as_deref(),
            Some("ar_sa")
        );
        assert_eq!(
            Choice::Game("uk_ua".to_owned())
                .wanted(Some("ar_sa"))
                .as_deref(),
            Some("uk_ua")
        );
    }

    #[test]
    fn a_version_has_a_language_by_its_index_or_jar() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index.json");
        std::fs::write(
            &index,
            r#"{"objects": {"minecraft/lang/ru_RU.lang": {}, "minecraft/lang/ar_sa.json": {}}}"#,
        )
        .unwrap();
        assert!(index_has(&index, "ru_ru"));
        assert!(index_has(&index, "ar_sa"));
        assert!(!index_has(&index, "uk_ua"));
        assert!(!index_has(&dir.path().join("none.json"), "ru_ru"));
        let jar = dir.path().join("client.jar");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&jar).unwrap());
        zip.start_file("lang/ru_RU.lang", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.finish().unwrap();
        assert!(jar_has(&jar, "ru_ru"));
        assert!(!jar_has(&jar, "ar_sa"));
    }
}
