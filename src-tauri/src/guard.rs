//! "Stop the broken thing" (variant C): with the installation's guard on, the
//! launcher's skins mod catches an entity, block entity or inventory item whose tick throws,
//! skips it from then on in memory only, and lists it in the run's [`FILE`], one JSON line
//! per kind of thing. The launcher reads that file when the game ends, with the bounds of a
//! crash report, and keeps what it says on the installation for the player to see.
//!
//! The mod's side is `mod/core/…/guard/Guard.java` and `mod/guard/`.

use std::io::Read;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The run's file the mod writes (`-Dfenekskins.guard=<run>/guard.jsonl`).
pub const FILE: &str = "guard.jsonl";
/// The system property naming it.
pub const PROPERTY: &str = "fenekskins.guard";
/// The mod's own bound is 64 lines of a few hundred bytes; anything larger is not its file.
const MAX_BYTES: u64 = 64 * 1024;
/// Kinds of thing kept, as many as the mod writes.
pub const MAX_LINES: usize = 64;
/// Longest id, dimension or error kept, as the mod's own bound.
const MAX_TEXT: usize = 160;

/// What kind of thing was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Entity,
    Block,
    Item,
}

/// One kind of thing stopped in a game: the first one's place and how many of its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stopped {
    pub kind: Kind,
    /// Its registry id (`alexsmobs:crow`); for an item from 1.16.5 to 1.20.1, its text key's.
    pub id: String,
    /// `minecraft:the_nether`; absent when the mod could not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension: Option<String>,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// The class of the error's deepest cause, never its message.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
    pub count: u32,
}

/// What the guard stopped in the last game of an installation that stopped anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guarded {
    pub at: DateTime<Utc>,
    pub items: Vec<Stopped>,
}

/// The run's file, read with bounds: `None` when the guard stopped nothing, the file is
/// missing, a link, too large, or holds nothing that reads as the mod's lines.
pub fn read(run_dir: &Path, at: DateTime<Utc>) -> Option<Guarded> {
    let path = run_dir.join(FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .ok()?
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    parse(&bytes, at)
}

/// The file's lines: each one the mod's shape or skipped, at most [`MAX_LINES`].
pub fn parse(bytes: &[u8], at: DateTime<Utc>) -> Option<Guarded> {
    let text = std::str::from_utf8(bytes).ok()?;
    let items: Vec<Stopped> = text.lines().take(MAX_LINES).filter_map(line).collect();
    (!items.is_empty()).then_some(Guarded { at, items })
}

#[derive(Deserialize)]
struct Line {
    kind: String,
    id: String,
    #[serde(default)]
    dimension: Option<String>,
    x: i64,
    y: i64,
    z: i64,
    #[serde(default)]
    error: String,
    count: u64,
}

fn line(raw: &str) -> Option<Stopped> {
    let line: Line = serde_json::from_str(raw.trim()).ok()?;
    let kind = match line.kind.as_str() {
        "entity" => Kind::Entity,
        "block" => Kind::Block,
        "item" => Kind::Item,
        _ => return None,
    };
    let name = id(&line.id)?;
    let dimension = line.dimension.as_deref().and_then(id);
    let error = class(&line.error).unwrap_or_default();
    let place = |v: i64| i32::try_from(v.clamp(-30_000_000, 30_000_000)).ok();
    Some(Stopped {
        kind,
        id: name,
        dimension,
        x: place(line.x)?,
        y: place(line.y)?,
        z: place(line.z)?,
        error,
        count: u32::try_from(line.count.clamp(1, 1_000_000)).ok()?,
    })
}

/// A registry id as the game writes it (`namespace:path`, lower case, digits, `_-./`), or a
/// bare path; nothing else, so no markup, direction marks or spaces reach the screen.
fn id(raw: &str) -> Option<String> {
    let ok = !raw.is_empty()
        && raw.len() <= MAX_TEXT
        && raw.matches(':').count() <= 1
        && raw
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-./:".contains(&b));
    ok.then(|| raw.to_owned())
}

/// A Java class name (`java.lang.IllegalStateException`, `a.b.C$D`).
fn class(raw: &str) -> Option<String> {
    let ok = !raw.is_empty()
        && raw.len() <= MAX_TEXT
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.$".contains(&b));
    ok.then(|| raw.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_794_772_000, 0).unwrap()
    }

    const PIG: &str = r#"{"kind":"entity","id":"minecraft:pig","dimension":"minecraft:overworld","x":53,"y":70,"z":33,"error":"java.lang.IllegalStateException","count":75,"at":1794772439}"#;
    const STAND: &str = r#"{"kind":"block","id":"minecraft:brewing_stand","x":-1,"y":73,"z":6,"error":"","count":1,"at":1}"#;

    #[test]
    fn the_mods_lines_read_as_what_was_stopped() {
        let text = format!("{PIG}\n{STAND}\n");
        let guarded = parse(text.as_bytes(), now()).unwrap();
        assert_eq!(guarded.items.len(), 2);
        let pig = &guarded.items[0];
        assert_eq!(pig.kind, Kind::Entity);
        assert_eq!(pig.id, "minecraft:pig");
        assert_eq!(pig.dimension.as_deref(), Some("minecraft:overworld"));
        assert_eq!((pig.x, pig.y, pig.z, pig.count), (53, 70, 33, 75));
        assert_eq!(pig.error, "java.lang.IllegalStateException");
        let stand = &guarded.items[1];
        assert_eq!(stand.kind, Kind::Block);
        assert_eq!(stand.dimension, None);
        assert_eq!(stand.error, "");
    }

    #[test]
    fn junk_and_injection_are_skipped() {
        let bad = [
            "",
            "not json",
            r#"{"kind":"player","id":"minecraft:pig","x":0,"y":0,"z":0,"count":1}"#,
            r#"{"kind":"entity","id":"<b>x</b>","x":0,"y":0,"z":0,"count":1}"#,
            r#"{"kind":"entity","id":"a:b:c","x":0,"y":0,"z":0,"count":1}"#,
            r#"{"kind":"entity","id":"Mod:Pig","x":0,"y":0,"z":0,"count":1}"#,
            "{\"kind\":\"entity\",\"id\":\"mod:pig\u{202e}\",\"x\":0,\"y\":0,\"z\":0,\"count\":1}",
            r#"{"kind":"entity","id":"mod:pig","x":"0","y":0,"z":0,"count":1}"#,
            r#"{"kind":"entity","id":"mod:pig","x":0,"y":0,"z":0}"#,
        ];
        for line in bad {
            assert!(parse(line.as_bytes(), now()).is_none(), "{line}");
        }
        let odd = r#"{"kind":"entity","id":"mod:pig","dimension":"Bad World","x":1,"y":-99999999999,"z":0,"error":"x y","count":99999999999}"#;
        let item = &parse(odd.as_bytes(), now()).unwrap().items[0];
        assert_eq!(item.dimension, None);
        assert_eq!(item.error, "");
        assert_eq!((item.y, item.count), (-30_000_000, 1_000_000));
        assert!(parse(&[0xff, 0xfe], now()).is_none());
    }

    #[test]
    fn the_file_is_read_with_bounds() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(dir.path(), now()).is_none());
        let many = format!("{PIG}\n").repeat(MAX_LINES + 10);
        std::fs::write(dir.path().join(FILE), &many).unwrap();
        assert_eq!(read(dir.path(), now()).unwrap().items.len(), MAX_LINES);
        let large = "x".repeat(usize::try_from(MAX_BYTES).unwrap() + 1);
        std::fs::write(dir.path().join(FILE), large).unwrap();
        assert!(read(dir.path(), now()).is_none());
        #[cfg(unix)]
        {
            let other = dir.path().join("other.jsonl");
            std::fs::write(&other, PIG).unwrap();
            std::fs::remove_file(dir.path().join(FILE)).unwrap();
            std::os::unix::fs::symlink(&other, dir.path().join(FILE)).unwrap();
            assert!(read(dir.path(), now()).is_none(), "a link is not followed");
        }
    }
}
