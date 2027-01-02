//! Fixes of the phone's game engine from the update server.
//! The OpenGL libraries (gl4es, MobileGlues) and LWJGL are inside the APK,
//! so a fix of theirs had to wait for the next launcher.
//!
//! Such a fix is an entry with an `engine` number in the signed list of mods' libraries
//! (`shared/phone-mod-libraries.json`), which leaves out what a launcher cannot
//! read: one without this code passes it by. The files are published, downloaded, checked
//! and kept as native patches are (`crate::phone_natives`). The game process takes each in
//! place of the APK's file of the same name (`GameLaunch.kt`, `GameActivity.kt`); without
//! the entry it is back on the APK's own.

use serde::Deserialize;

use crate::loader::LoaderKind;
use crate::phone_natives::{self, NativeFile, Patch};

/// What the engine's parts and the launcher expect of each other. A fix is for one number
/// alone. It goes up with another LWJGL and with a change that an engine file built before
/// it would not run with (the game host, the window stand-ins, `GameActivity.kt`).
pub const ENGINE: u32 = 1;
/// The Javas a phone's game runs on; the engine's jars differ between 25 and the others.
const JAVAS: &[u16] = &[8, 17, 21, 25];

/// One fix, its files at `/phone-natives/<id>/<name>`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fix {
    id: String,
    engine: u32,
    /// The Javas it is for: Java 25 alone, or some of the others. A fix with LWJGL's jars
    /// is published once for each kind.
    java: Vec<u16>,
    #[serde(default)]
    games: Vec<String>,
    /// The first launcher version whose APK carries the fix.
    #[serde(default)]
    below: Option<String>,
    files: Vec<NativeFile>,
}

/// A file of the engine that a fix may bring: an OpenGL library, LWJGL's native part or one
/// of its jars.
pub fn name_ok(name: &str) -> bool {
    if ["libgl4es.so", "libmobileglues.so"].contains(&name) {
        return true;
    }
    let part = |rest: &str, between: char| {
        rest.is_empty()
            || rest.strip_prefix(between).is_some_and(|rest| {
                rest.split(between).all(|word| {
                    !word.is_empty()
                        && word
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                })
            })
    };
    name.len() <= 64
        && (name
            .strip_prefix("liblwjgl")
            .and_then(|n| n.strip_suffix(".so"))
            .is_some_and(|n| part(n, '_'))
            || name
                .strip_prefix("lwjgl")
                .and_then(|n| n.strip_suffix(".jar"))
                .is_some_and(|n| part(n, '-')))
}

/// The fix as a patch, which is how it is downloaded, kept and checked; None when it is not
/// in shape.
fn patch(fix: Fix) -> Option<Patch> {
    let java_ok = !fix.java.is_empty()
        && fix.java.iter().all(|java| JAVAS.contains(java))
        && (fix.java == [25] || !fix.java.contains(&25));
    let patch = Patch {
        id: fix.id,
        games: fix.games,
        below: fix.below,
        files: fix.files,
    };
    (java_ok && phone_natives::shape_ok(&patch, name_ok)).then_some(patch)
}

/// The fixes in `entries` (the list's `libraries`) for an engine `engine` on `java`.
fn fixes(entries: Vec<serde_json::Value>, engine: u32, java: u16) -> Vec<Patch> {
    entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value::<Fix>(entry).ok())
        .filter(|fix| fix.engine == engine && fix.java.contains(&java))
        .filter_map(patch)
        .collect()
}

/// The fix a game of version `game` takes on `java` and a launcher of version `launcher`:
/// the first one that fits.
pub fn for_game(
    game: &str,
    loader: Option<LoaderKind>,
    java: u16,
    launcher: &str,
) -> Option<Patch> {
    fixes(crate::phone_mod_libraries::entries(), ENGINE, java)
        .into_iter()
        .find(|patch| phone_natives::fits(patch, game, loader, launcher))
}

/// The folders ([`phone_natives::key`]) of every fix the list names, for this engine.
pub fn keys() -> Vec<String> {
    JAVAS
        .iter()
        .flat_map(|java| fixes(crate::phone_mod_libraries::entries(), ENGINE, *java))
        .map(|patch| phone_natives::key(&patch))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn fix() -> Value {
        json!({
            "id": "engine-1", "engine": 1, "java": [8, 17, 21], "games": ["1.12.2-forge"],
            "below": "1.3.2",
            "files": [
                {"name": "libgl4es.so", "sha256": "ab".repeat(32), "size": 4},
                {"name": "lwjgl-opengl.jar", "sha256": "cd".repeat(32), "size": 5},
            ],
        })
    }

    #[test]
    fn a_fix_is_for_its_engine_java_game_and_older_launchers() {
        let of = |engine, java| fixes(vec![fix()], engine, java);
        assert_eq!(of(1, 8).len(), 1);
        assert!(of(2, 8).is_empty() && of(1, 25).is_empty());
        let patch = &of(1, 8)[0];
        let fits = |game, loader, launcher| phone_natives::fits(patch, game, loader, launcher);
        assert!(fits("1.12.2", Some(LoaderKind::Forge), "1.3.1"));
        assert!(!fits("1.12.2", None, "1.3.1"));
        assert!(!fits("1.7.10", Some(LoaderKind::Forge), "1.3.1"));
        assert!(!fits("1.12.2", Some(LoaderKind::Forge), "1.3.2-beta"));
    }

    #[test]
    fn junk_is_left_out() {
        for (pointer, value) in [
            ("/id", json!("../x")),
            ("/java", json!([])),
            ("/java", json!([11])),
            ("/java", json!([21, 25])),
            ("/below", json!("1.3.2-beta")),
            ("/games", json!(["../x"])),
            ("/files", json!([])),
            ("/files/0/name", json!("libgamehost.so")),
            ("/files/0/name", json!("../libgl4es.so")),
            ("/files/0/sha256", json!("ab")),
            ("/files/0/size", json!(0)),
            ("/files/0/name", json!("lwjgl-opengl.jar")),
        ] {
            let mut bad = fix();
            *bad.pointer_mut(pointer).unwrap() = value.clone();
            assert!(fixes(vec![bad], 1, 21).is_empty(), "{pointer} {value}");
        }
        let mut extra = fix();
        extra["url"] = "https://example.com".into();
        assert!(fixes(vec![extra], 1, 21).is_empty());
        for good in [
            "liblwjgl.so",
            "liblwjgl_opengl.so",
            "lwjgl.jar",
            "lwjgl-lwjglx.jar",
        ] {
            assert!(name_ok(good), "{good}");
        }
        for bad in [
            "",
            "lwjglx.jar",
            "lwjgl-.jar",
            "lwjgl-a--b.jar",
            "liblwjgl-x.so",
            "asm.jar",
            "lwjgl-A.jar",
            "lwjgl.jar/x",
        ] {
            assert!(!name_ok(bad), "{bad}");
        }
    }

    /// A fix is made from a later build of the same LWJGL: with another one the number
    /// goes up, and older launchers keep to fixes of theirs.
    #[test]
    fn another_lwjgl_is_another_engine() {
        let pins = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../android/engine/build.sh"),
        )
        .unwrap();
        let tree = pins
            .lines()
            .find_map(|line| line.strip_prefix("LWJGL_TREE="))
            .unwrap();
        assert_eq!(
            (ENGINE, tree),
            (1, "2c625771752aa19b08f53eb79ecc317f4533b76f"),
            "raise ENGINE with another LWJGL, then write its tree here"
        );
    }
}
