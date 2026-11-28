//! The Minecraft skins an account wore before: Mojang keeps none, so
//! the launcher keeps the last [`KEPT`] of each account in its data folder,
//! `minecraft-skins/<profile id>/`, a PNG per skin named by its SHA-256 and
//! `history.json` with their order, arms and the texture each one had at
//! Mojang. It also keeps the texture the launcher last put on, so a change
//! made elsewhere (minecraft.net) can be told. Everything read back is
//! checked: a key is 64 hex digits, a PNG must hash to its key.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::wire::{Variant, is_texture};
use crate::storage::atomic;

/// Skins kept per account.
pub const KEPT: usize = 10;
/// The longest `history.json` read.
const MAX_LIST_BYTES: usize = 16 * 1024;
/// The longest skin PNG kept or read back (Mojang's are a few kilobytes).
pub const MAX_PNG_BYTES: usize = 256 * 1024;
const LIST: &str = "history.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// SHA-256 of the PNG, its file's name.
    pub key: String,
    /// The texture it had at Mojang, when known.
    pub texture: Option<String>,
    pub variant: Variant,
    /// When it was put away (seconds since 1970).
    pub at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    /// The texture the launcher last put on this account.
    #[serde(default)]
    pub set: Option<String>,
    /// Newest first.
    #[serde(default)]
    pub skins: Vec<Entry>,
}

fn is_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn key_of(png: &[u8]) -> String {
    hex::encode(Sha256::digest(png))
}

/// The folder of one account's skins, for a profile id of 32 hex digits only.
pub fn folder(root: &Path, profile_id: &str) -> Option<PathBuf> {
    crate::skins::mojang::is_profile_id(profile_id)
        .then(|| root.join("minecraft-skins").join(profile_id))
}

/// The account's history; an empty one for a missing or broken file, and
/// without entries that break a rule.
pub fn load(dir: &Path) -> History {
    let Ok(bytes) = crate::skins::read_within(&dir.join(LIST), MAX_LIST_BYTES) else {
        return History::default();
    };
    let Ok(mut history) = serde_json::from_slice::<History>(&bytes) else {
        return History::default();
    };
    history.set = history.set.filter(|t| is_texture(t));
    let mut seen = Vec::new();
    history.skins.retain(|e| {
        let ok =
            is_key(&e.key) && e.texture.as_deref().is_none_or(is_texture) && !seen.contains(&e.key);
        seen.push(e.key.clone());
        ok
    });
    history.skins.truncate(KEPT);
    history
}

fn save(dir: &Path, history: &History) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let bytes = serde_json::to_vec(history).map_err(std::io::Error::other)?;
    atomic::write(&dir.join(LIST), &bytes)
}

/// A kept skin's PNG, if it is still there and still hashes to its key.
pub fn png(dir: &Path, key: &str) -> Option<Vec<u8>> {
    if !is_key(key) {
        return None;
    }
    let bytes = crate::skins::read_within(&dir.join(format!("{key}.png")), MAX_PNG_BYTES).ok()?;
    (key_of(&bytes) == key).then_some(bytes)
}

/// Puts a skin first in the history (moved there if it is in it already),
/// keeping [`KEPT`] and removing the PNGs that fell out.
pub fn remember(
    dir: &Path,
    skin: &[u8],
    texture: Option<&str>,
    variant: Variant,
    at: i64,
) -> std::io::Result<()> {
    if skin.len() > MAX_PNG_BYTES || !skin.starts_with(crate::skins::PNG_SIGNATURE) {
        return Err(std::io::Error::other("not a skin"));
    }
    let key = key_of(skin);
    let mut history = load(dir);
    std::fs::create_dir_all(dir)?;
    let file = dir.join(format!("{key}.png"));
    if png(dir, &key).is_none() {
        atomic::write(&file, skin)?;
    }
    history
        .skins
        .retain(|e| e.key != key && (texture.is_none() || e.texture.as_deref() != texture));
    history.skins.insert(
        0,
        Entry {
            key,
            texture: texture.filter(|t| is_texture(t)).map(str::to_owned),
            variant,
            at,
        },
    );
    let dropped: Vec<Entry> = history.skins.split_off(history.skins.len().min(KEPT));
    save(dir, &history)?;
    for gone in dropped {
        if !history.skins.iter().any(|e| e.key == gone.key) {
            let _ = std::fs::remove_file(dir.join(format!("{}.png", gone.key)));
        }
    }
    Ok(())
}

/// Notes the texture the launcher just put on.
pub fn set(dir: &Path, texture: Option<&str>) -> std::io::Result<()> {
    let mut history = load(dir);
    history.set = texture.filter(|t| is_texture(t)).map(str::to_owned);
    save(dir, &history)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(n: u8) -> Vec<u8> {
        crate::skins_import::encode(64, 64, &[n; 64 * 64 * 4]).unwrap()
    }

    #[test]
    fn the_last_ten_are_kept_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..12u8 {
            let texture = format!("{n:02x}");
            remember(
                dir.path(),
                &skin(n),
                Some(&texture),
                Variant::Classic,
                i64::from(n),
            )
            .unwrap();
        }
        let history = load(dir.path());
        assert_eq!(history.skins.len(), KEPT);
        assert_eq!(history.skins[0].texture.as_deref(), Some("0b"));
        assert_eq!(history.skins[9].texture.as_deref(), Some("02"));
        // The two that fell out took their files with them.
        assert!(png(dir.path(), &key_of(&skin(0))).is_none());
        assert!(png(dir.path(), &key_of(&skin(2))).is_some());
        let files = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(files, KEPT + 1);
    }

    #[test]
    fn a_skin_worn_again_moves_to_the_front() {
        let dir = tempfile::tempdir().unwrap();
        remember(dir.path(), &skin(1), Some("aa"), Variant::Classic, 1).unwrap();
        remember(dir.path(), &skin(2), None, Variant::Slim, 2).unwrap();
        remember(dir.path(), &skin(1), Some("aa"), Variant::Classic, 3).unwrap();
        let history = load(dir.path());
        assert_eq!(history.skins.len(), 2);
        assert_eq!(history.skins[0].key, key_of(&skin(1)));
        assert_eq!(history.skins[0].at, 3);
        assert_eq!(history.skins[1].variant, Variant::Slim);
    }

    #[test]
    fn junk_on_disk_is_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(LIST), b"{not json").unwrap();
        assert_eq!(load(dir.path()), History::default());
        let bad = serde_json::json!({
            "set": "../../x",
            "skins": [
                { "key": "../../etc/passwd", "texture": null, "variant": "classic", "at": 1 },
                { "key": "a".repeat(64), "texture": "zz", "variant": "classic", "at": 1 },
                { "key": "b".repeat(64), "texture": "ab", "variant": "slim", "at": 2 },
                { "key": "b".repeat(64), "texture": "ab", "variant": "slim", "at": 3 },
            ],
        });
        std::fs::write(dir.path().join(LIST), bad.to_string()).unwrap();
        let history = load(dir.path());
        assert_eq!(history.set, None);
        assert_eq!(history.skins.len(), 1);
        assert_eq!(history.skins[0].key, "b".repeat(64));
        // A PNG that does not hash to its name is not read back.
        std::fs::write(dir.path().join(format!("{}.png", "b".repeat(64))), skin(1)).unwrap();
        assert!(png(dir.path(), &"b".repeat(64)).is_none());
        assert!(png(dir.path(), "../history").is_none());
        // A huge list is not read.
        std::fs::write(dir.path().join(LIST), vec![b' '; MAX_LIST_BYTES + 1]).unwrap();
        assert_eq!(load(dir.path()), History::default());
        assert!(remember(dir.path(), b"not a png", None, Variant::Classic, 1).is_err());
    }

    #[test]
    fn only_a_profile_id_names_a_folder() {
        let root = Path::new("/data");
        assert!(folder(root, &"a".repeat(32)).is_some());
        for bad in ["", "..", "../../x", &"A".repeat(32), &"a".repeat(33)] {
            assert!(folder(root, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_texture_put_on_is_noted() {
        let dir = tempfile::tempdir().unwrap();
        set(dir.path(), Some("abc")).unwrap();
        assert_eq!(load(dir.path()).set.as_deref(), Some("abc"));
        set(dir.path(), Some("not hex")).unwrap();
        assert_eq!(load(dir.path()).set, None);
    }
}
