//! Starting an installation from outside the launcher: a shortcut on the
//! desktop or in the Start or applications menu, and a tile in Steam.
//!
//! - `--instance <id> [--from shortcut|steam]` on the command line starts the
//!   installation's game: only a program on this computer can start the launcher with
//!   arguments, and a start from a website link honours none (`site_link::from_link`).
//! - `fenek://instance/<id>?k=<key>` does the same from a Windows or macOS shortcut,
//!   which can only hold a link. Any web page can hold such a link too, so the game
//!   starts only with the installation's key: 128 random bits kept in the launcher's
//!   data folder (`instance-keys.json`), written only into this installation's shortcuts
//!   and compared in constant time. A link without the key, or with a wrong one, only
//!   opens the installation, as any other link only opens a screen.
//!
//! A deleted installation's key goes with it, so its old shortcuts start nothing.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::storage::paths::{DataRoot, InstanceId};

/// The file in the data folder that holds the installations' keys.
pub const FILE: &str = "instance-keys.json";
const SCHEMA_VERSION: u32 = 1;
/// A larger file is not read (and its keys are made again).
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Keys kept at most; an installation past it gets none.
const MAX_KEYS: usize = 2000;
/// A key's length in hex digits: 128 bits.
const KEY_CHARS: usize = 32;

/// Where a start from outside came from, as the interface and the counters see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// A shortcut on the desktop or in a menu.
    Shortcut,
    /// A tile in Steam.
    Steam,
}

impl From {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Shortcut => "shortcut",
            Self::Steam => "steam",
        }
    }

    fn of(word: &str) -> Option<Self> {
        match word {
            "shortcut" => Some(Self::Shortcut),
            "steam" => Some(Self::Steam),
            _ => None,
        }
    }
}

/// The launcher was started by a Steam tile of an installation: once its game ends
/// well and nothing else runs, the launcher closes too, so Steam sees the game end.
static STARTED_BY_STEAM: AtomicBool = AtomicBool::new(false);

/// Notes that this launcher was started by an installation's Steam tile.
pub fn mark_started_by_steam() {
    STARTED_BY_STEAM.store(true, Ordering::Relaxed);
}

/// Whether the launcher closes after this game: started by a tile, and asked once.
pub fn close_after_game() -> bool {
    STARTED_BY_STEAM.swap(false, Ordering::Relaxed)
}

/// A start of an installation from the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub id: InstanceId,
    pub from: From,
}

/// `--instance <id> [--from shortcut|steam]` among a start's arguments. A start from a
/// link never takes them; a malformed id or an unknown `--from` refuses the start.
pub fn in_args(args: &[String]) -> Option<Start> {
    if crate::site_link::from_link(args) {
        return None;
    }
    let value = |flag: &str| {
        let at = args.iter().skip(1).position(|arg| arg == flag)? + 1;
        args.get(at + 1).map(String::as_str)
    };
    let id = value("--instance")?.parse().ok()?;
    let from = if args.iter().skip(1).any(|arg| arg == "--from") {
        From::of(value("--from")?)?
    } else {
        From::Shortcut
    };
    Some(Start { id, from })
}

/// The link a Windows or macOS shortcut opens.
pub fn link(id: &str, key: &str) -> String {
    format!("fenek://instance/{id}?k={key}")
}

/// Whether `text` looks like a key: 32 lowercase hex digits.
pub fn key_shape(text: &str) -> bool {
    text.len() == KEY_CHARS
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileData {
    schema_version: u32,
    #[serde(default)]
    keys: BTreeMap<InstanceId, String>,
}

fn path(root: &DataRoot) -> std::path::PathBuf {
    root.path().join(FILE)
}

fn read_file(root: &DataRoot) -> FileData {
    let path = path(root);
    let fits = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES);
    if !fits {
        return FileData::default();
    }
    let mut data = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<FileData>(&bytes).ok())
        .filter(|data| data.schema_version == SCHEMA_VERSION && data.keys.len() <= MAX_KEYS)
        .unwrap_or_default();
    data.keys.retain(|_, key| key_shape(key));
    data
}

fn write_file(root: &DataRoot, data: &FileData) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(data).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    std::fs::create_dir_all(root.path())?;
    crate::storage::atomic::write_private(&path(root), &bytes)
}

fn new_key() -> Option<String> {
    let mut bytes = [0u8; KEY_CHARS / 2];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The installation's key, made and kept the first time a shortcut needs it.
pub fn key_for(root: &DataRoot, id: InstanceId) -> std::io::Result<String> {
    let mut data = read_file(root);
    if let Some(key) = data.keys.get(&id) {
        return Ok(key.clone());
    }
    if data.keys.len() >= MAX_KEYS {
        return Err(std::io::Error::other("too many keys"));
    }
    let key = new_key().ok_or_else(|| std::io::Error::other("no random key"))?;
    data.schema_version = SCHEMA_VERSION;
    data.keys.insert(id, key.clone());
    write_file(root, &data)?;
    Ok(key)
}

/// Whether `key` is the installation's key, compared in constant time.
pub fn key_matches(root: &DataRoot, id: InstanceId, key: &str) -> bool {
    if !key_shape(key) {
        return false;
    }
    let data = read_file(root);
    let Some(kept) = data.keys.get(&id) else {
        return false;
    };
    let difference = kept
        .bytes()
        .zip(key.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    kept.len() == key.len() && difference == 0
}

/// Forgets a deleted installation's key: its shortcuts and tiles start nothing more.
pub fn forget(root: &DataRoot, id: InstanceId) {
    let mut data = read_file(root);
    if data.keys.remove(&id).is_some() {
        let _ = write_file(root, &data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e";

    fn args(words: &[&str]) -> Vec<String> {
        std::iter::once("launcher")
            .chain(words.iter().copied())
            .map(str::to_owned)
            .collect()
    }

    fn root() -> (tempfile::TempDir, DataRoot) {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        (dir, root)
    }

    #[test]
    fn reads_an_installation_from_the_command_line() {
        let id: InstanceId = ID.parse().unwrap();
        assert_eq!(
            in_args(&args(&["--instance", ID])),
            Some(Start {
                id,
                from: From::Shortcut
            })
        );
        assert_eq!(
            in_args(&args(&["--from", "steam", "--instance", ID])),
            Some(Start {
                id,
                from: From::Steam
            })
        );
        for words in [
            &["--instance"][..],
            &["--instance", "../../etc"],
            &["--instance", &ID.to_uppercase()],
            &["--instance", "0b1e5c1a7e0f4b8e9d5c2f3a4b5c6d7e"],
            &["--instance", ID, "--from"],
            &["--instance", ID, "--from", "web"],
            &["--instance", ID, "--from", "Steam"],
            &[&format!("--instance={ID}")],
            &["--instance", ID, "fenek://mod/sodium"],
            &["FENEK://open/mods", "--instance", ID],
        ] {
            assert_eq!(in_args(&args(words)), None, "{words:?}");
        }
        // The program's own name is not a flag.
        assert_eq!(in_args(&[String::from("--instance"), ID.to_owned()]), None);
    }

    #[test]
    fn a_key_is_made_once_and_matches_only_itself() {
        let (_dir, root) = root();
        let id: InstanceId = ID.parse().unwrap();
        let key = key_for(&root, id).unwrap();
        assert!(key_shape(&key), "{key}");
        assert_eq!(key_for(&root, id).unwrap(), key);
        assert!(key_matches(&root, id, &key));
        let other = InstanceId::generate();
        assert!(!key_matches(&root, other, &key));
        let other_key = key_for(&root, other).unwrap();
        assert_ne!(other_key, key);
        for wrong in [
            "",
            &key[..31],
            &format!("{key}0"),
            &key.to_uppercase(),
            &"0".repeat(32),
            &other_key,
        ] {
            assert!(!key_matches(&root, id, wrong), "{wrong}");
        }
        forget(&root, id);
        assert!(!key_matches(&root, id, &key));
        assert!(key_matches(&root, other, &other_key));
        // A new key after the installation's key was forgotten.
        assert_ne!(key_for(&root, id).unwrap(), key);
    }

    #[test]
    fn a_damaged_or_forged_file_gives_no_key() {
        let (_dir, root) = root();
        let id: InstanceId = ID.parse().unwrap();
        std::fs::create_dir_all(root.path()).unwrap();
        for junk in [
            "nonsense".to_owned(),
            format!(
                r#"{{"schemaVersion":2,"keys":{{"{ID}":"{}"}}}}"#,
                "a".repeat(32)
            ),
            format!(r#"{{"schemaVersion":1,"keys":{{"{ID}":"short"}}}}"#),
            format!(
                r#"{{"schemaVersion":1,"keys":{{"{ID}":"{}"}}}}"#,
                "G".repeat(32)
            ),
        ] {
            std::fs::write(path(&root), &junk).unwrap();
            assert!(!key_matches(&root, id, &"a".repeat(32)), "{junk}");
            assert!(!key_matches(&root, id, "short"), "{junk}");
        }
        // Too large: not read.
        std::fs::write(path(&root), " ".repeat(MAX_FILE_BYTES as usize + 1)).unwrap();
        assert!(!key_matches(&root, id, &"a".repeat(32)));
        let key = key_for(&root, id).unwrap();
        assert!(key_matches(&root, id, &key));
    }

    #[test]
    fn a_link_holds_only_the_id_and_key() {
        assert_eq!(
            link(ID, &"a".repeat(32)),
            format!("fenek://instance/{ID}?k={}", "a".repeat(32))
        );
        assert!(key_shape("0123456789abcdef0123456789abcdef"));
        assert!(!key_shape("0123456789abcdef0123456789abcdeg"));
    }
}
