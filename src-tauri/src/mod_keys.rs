//! Buttons on a phone for the keys of mods. A phone
//! has no keyboard, so a mod whose map or zoom opens by a key could not be used until the
//! player added that key in the touch controls' editor by themselves.
//!
//! Which mods have a key worth a button is in `touchKeys` of `shared/mod-knowledge.json`,
//! built in and signed from the update server: the mod's ID, the key's ID as the
//! game writes it in `options.txt`, a short name, whether it is held, and the key it has
//! until the game wrote one. Before a game with mods the launcher looks for those mods in
//! its `mods/`, keeps each one's own picture beside the run and tells the game screen
//! ([`Button`]). Which key to press the game screen reads from `options.txt` itself
//! (`ModKeys.kt`), so a key the player changed in the game is the one that is pressed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::download::CancelToken;
use crate::launch::crash::fix::{MAX_JAR_BYTES, jars_in, open_jar};

/// The knowledge the launcher is built with.
const BUILT_IN: &str = include_str!("../../shared/mod-knowledge.json");
/// The most keys a list may name, and the most buttons one game gets.
pub const MAX_KEYS: usize = 128;
pub const MAX_BUTTONS: usize = 24;
/// The mods' names in the launcher's language, by the word an entry gives
/// (`ui.native.phoneMods`); an entry with a word not here shows its own name.
pub const WORDS: [&str; 19] = [
    "zoom",
    "card",
    "chests",
    "runes",
    "backpack",
    "lights",
    "physics",
    "health",
    "shaders",
    "nemesis",
    "elytra",
    "eating",
    "sounds",
    "christmas",
    "ledger",
    "map",
    "voice",
    "emotes",
    "roll",
];

/// A mod's key as the list names it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModKey {
    /// The mod's ID.
    pub r#mod: String,
    /// The key's ID, `key_<it>` in `options.txt`.
    pub key: String,
    /// What the button says where there is no `word`.
    pub name: String,
    #[serde(default)]
    pub word: Option<String>,
    /// The key it has before the game wrote its settings, as the game names it
    /// (`key.keyboard.c`).
    #[serde(default)]
    pub usual: Option<String>,
    /// Held while it works (a zoom): it always gets a button of its own.
    #[serde(default)]
    pub hold: bool,
}

/// A button for the game screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Button {
    pub id: String,
    pub key: String,
    pub usual: Option<String>,
    pub hold: bool,
    pub name: String,
    /// The mod's own picture, a PNG in the run's folder.
    pub icon: Option<PathBuf>,
}

fn plain(text: &str, max: usize, extra: &[u8]) -> bool {
    (1..=max).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

fn key_ok(key: &ModKey) -> bool {
    plain(&key.r#mod, 64, b"_-")
        && !key.r#mod.bytes().any(|b| b.is_ascii_uppercase())
        && plain(&key.key, 96, b"._-")
        && (1..=24).contains(&key.name.chars().count())
        && !key
            .name
            .chars()
            .any(|c| c.is_control() || "<>&{}".contains(c))
        && key.usual.as_deref().is_none_or(|usual| {
            plain(usual, 48, b".")
                && (usual.starts_with("key.keyboard.") || usual.starts_with("key.mouse."))
        })
}

/// The keys `data` names; one that is not right, or a second one of a mod, is left out.
/// None when it names no list.
pub fn read(data: &Value) -> Option<Vec<ModKey>> {
    let list = data.get("touchKeys")?.as_array()?;
    let mut mods = BTreeSet::new();
    Some(
        list.iter()
            .take(MAX_KEYS)
            .filter_map(|key| serde_json::from_value::<ModKey>(key.clone()).ok())
            .filter(key_ok)
            .filter(|key| mods.insert(key.r#mod.clone()))
            .collect(),
    )
}

/// The list in use: the signed one where it names keys, else the built-in one.
pub fn list() -> Vec<ModKey> {
    crate::signed_data::current(crate::signed_data::MOD_KNOWLEDGE)
        .and_then(|data| read(&data))
        .or_else(|| read(&serde_json::from_str(BUILT_IN).ok()?))
        .unwrap_or_default()
}

/// The buttons for the mods in `mods`, in the list's order, their pictures written to the
/// run's folder `run`. A cancelled start stops before the next jar.
pub fn buttons(
    mods: &Path,
    run: &Path,
    list: &[ModKey],
    language: &str,
    cancel: &CancelToken,
) -> Vec<Button> {
    let mut found: Vec<(usize, Option<Vec<u8>>)> = Vec::new();
    for jar in jars_in(mods) {
        if cancel.is_cancelled() || found.len() == list.len() {
            break;
        }
        let Some(file) = open_jar(mods, &jar, MAX_JAR_BYTES) else {
            continue;
        };
        let mut file = std::io::BufReader::new(file);
        let manifests = mod_meta::read(&mut file);
        let own = |id: &str| {
            manifests
                .iter()
                .flat_map(|m| &m.mods)
                .any(|m| !m.nested && !m.alias && m.id == id)
        };
        let Some(at) = list.iter().position(|key| own(&key.r#mod)) else {
            continue;
        };
        if !found.iter().any(|(had, _)| *had == at) {
            found.push((at, mod_meta::icon(&mut file)));
        }
    }
    found.sort_by_key(|(at, _)| *at);
    found.truncate(MAX_BUTTONS);
    found
        .into_iter()
        .enumerate()
        .map(|(n, (at, icon))| {
            let key = &list[at];
            let icon = icon.and_then(|png| {
                let name = format!("mod-key-{n}.png");
                crate::storage::plain::replace(run, &name, &png, false).ok()?;
                Some(run.join(name))
            });
            Button {
                id: key.r#mod.clone(),
                key: key.key.clone(),
                usual: key.usual.clone(),
                hold: key.hold,
                name: name(key, language),
                icon,
            }
        })
        .collect()
}

fn name(key: &ModKey, language: &str) -> String {
    key.word
        .as_deref()
        .and_then(|word| WORDS.iter().find(|known| **known == word))
        .map_or_else(
            || key.name.clone(),
            |word| crate::i18n::t(language, &format!("phoneMods.{word}")).to_owned(),
        )
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn built_in() -> Vec<ModKey> {
        read(&serde_json::from_str(BUILT_IN).unwrap()).unwrap()
    }

    #[test]
    fn the_built_in_list_is_right_and_its_words_are_known() {
        let text: Value = serde_json::from_str(BUILT_IN).unwrap();
        let list = built_in();
        assert_eq!(list.len(), text["touchKeys"].as_array().unwrap().len());
        for key in &list {
            if let Some(word) = &key.word {
                assert!(WORDS.contains(&word.as_str()), "{word}");
            }
        }
        for language in ["en", "ru", "de", "ar"] {
            for word in WORDS {
                let said = crate::i18n::t(language, &format!("phoneMods.{word}"));
                assert!(
                    (1..=24).contains(&said.chars().count()),
                    "{language} {word}"
                );
            }
        }
    }

    #[test]
    fn junk_is_left_out() {
        let read = |keys: Value| read(&serde_json::json!({ "touchKeys": keys }));
        assert_eq!(super::read(&serde_json::json!({})), None);
        assert_eq!(read(serde_json::json!("x")), None);
        let fine = serde_json::json!({"mod": "a", "key": "key.a.b", "name": "A"});
        for (field, bad) in [
            ("mod", serde_json::json!("A")),
            ("mod", serde_json::json!("a/b")),
            ("key", serde_json::json!("key a")),
            ("key", serde_json::json!("key.a:b")),
            ("name", serde_json::json!("")),
            ("name", serde_json::json!("<b>")),
            ("name", serde_json::json!("x".repeat(25))),
            ("usual", serde_json::json!("c")),
            ("usual", serde_json::json!("key.keyboard.c\n")),
            ("hold", serde_json::json!("yes")),
            ("path", serde_json::json!("/x")),
        ] {
            let mut key = fine.clone();
            key[field] = bad;
            assert_eq!(
                read(serde_json::json!([key.clone()])),
                Some(vec![]),
                "{key}"
            );
        }
        // A mod has one button.
        assert_eq!(read(serde_json::json!([fine, fine])).unwrap().len(), 1);
    }

    #[test]
    fn the_mods_there_get_their_buttons_with_their_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let (mods, run) = (dir.path().join("mods"), dir.path().join("run"));
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::create_dir_all(&run).unwrap();
        let png = b"\x89PNG\r\n\x1a\n and the rest";
        let jar = |name: &str, meta: Value, icon: &[u8]| {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(mods.join(name)).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("fabric.mod.json", options).unwrap();
            zip.write_all(meta.to_string().as_bytes()).unwrap();
            zip.start_file("icon.png", options).unwrap();
            zip.write_all(icon).unwrap();
            zip.finish().unwrap();
        };
        let meta = |id: &str| serde_json::json!({"schemaVersion": 1, "id": id, "version": "1", "icon": "icon.png"});
        jar("a.jar", meta("voicechat"), png);
        jar("b.jar", meta("fenekzoom"), png);
        jar("c.jar", meta("curios"), b"GIF89a");
        jar("d.jar", meta("another"), png);
        jar("e.jar.disabled", meta("freecam"), png);
        let made = buttons(&mods, &run, &built_in(), "en", &CancelToken::default());
        let ids: Vec<&str> = made.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["fenekzoom", "voicechat", "curios"]);
        assert!(made[0].hold && made[0].usual.as_deref() == Some("key.keyboard.c"));
        assert_eq!(made[0].name, "Zoom");
        assert_eq!(std::fs::read(made[0].icon.as_ref().unwrap()).unwrap(), png);
        // Not a PNG: the button says its name instead.
        assert_eq!(made[2].icon, None);
        assert!(
            buttons(
                &dir.path().join("none"),
                &run,
                &built_in(),
                "en",
                &CancelToken::default()
            )
            .is_empty()
        );
    }
}
