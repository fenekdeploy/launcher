//! The licences of the game's libraries a phone build carries:
//! the engine's parts in `assets/game/licenses` and the Java runtime's
//! in `assets/game/jre/legal`, read from the APK by the app's Kotlin side and shown on
//! the About screen. A computer build has none: the game's libraries come with the game.
//!
//! The APK is ours, but what comes back from the Kotlin side is still bounded and
//! checked before it goes to the page.

use serde::{Deserialize, Serialize};

/// Parts at most (the engine has about 15, the Java runtime one).
const MAX_PARTS: usize = 64;
/// Files of one part at most.
const MAX_FILES: usize = 256;
/// One licence text at most.
const MAX_TEXT: usize = 512 * 1024;
/// All the texts together at most.
const MAX_TOTAL: usize = 8 * 1024 * 1024;
/// A part's or a file's name at most.
const MAX_NAME: usize = 128;
/// The versions list at most.
const MAX_VERSIONS: usize = 8 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLicenses {
    /// `versions.txt`: each part, its version and its commit.
    pub versions: String,
    pub parts: Vec<LicensePart>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicensePart {
    pub name: String,
    pub files: Vec<LicenseFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseFile {
    pub name: String,
    pub text: String,
}

/// A name as the build writes them: letters, digits and `._+-`, folders by `/`, never
/// hidden or `..`.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
        })
}

/// Text for the page: no control characters but line breaks and tabs.
fn plain_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// What the Kotlin side answered, checked: `None` when it is not what the build writes.
pub fn check(raw: serde_json::Value) -> Option<GameLicenses> {
    let licenses: GameLicenses = serde_json::from_value(raw).ok()?;
    if licenses.versions.len() > MAX_VERSIONS
        || licenses.parts.is_empty()
        || licenses.parts.len() > MAX_PARTS
    {
        return None;
    }
    let mut total = 0usize;
    let mut parts = Vec::with_capacity(licenses.parts.len());
    for part in licenses.parts {
        if !plain_name(&part.name) || part.files.is_empty() || part.files.len() > MAX_FILES {
            return None;
        }
        let mut files = Vec::with_capacity(part.files.len());
        for file in part.files {
            if !plain_name(&file.name) || file.text.len() > MAX_TEXT {
                return None;
            }
            total += file.text.len();
            if total > MAX_TOTAL {
                return None;
            }
            files.push(LicenseFile {
                name: file.name,
                text: plain_text(&file.text),
            });
        }
        parts.push(LicensePart {
            name: part.name,
            files,
        });
    }
    Some(GameLicenses {
        versions: plain_text(&licenses.versions),
        parts,
    })
}

/// The licences this build carries, or `None` on a computer or when the APK has none.
pub fn load() -> Option<GameLicenses> {
    #[cfg(target_os = "android")]
    {
        crate::launch::android::licenses().and_then(check)
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(name: &str, file: &str, text: &str) -> serde_json::Value {
        json!({
            "versions": "lwjgl 3.4.1 702c210\n",
            "parts": [{ "name": name, "files": [{ "name": file, "text": text }] }],
        })
    }

    #[test]
    fn what_the_build_writes_passes() {
        let licenses = check(one(
            "mobileglues-SPIRV-Cross",
            "LICENSE",
            "Apache\tLicense\n",
        ))
        .expect("checked");
        assert_eq!(licenses.parts[0].name, "mobileglues-SPIRV-Cross");
        assert_eq!(licenses.parts[0].files[0].text, "Apache\tLicense\n");
        assert!(check(one("openjdk", "java.base/LICENSE", "GPL")).is_some());
    }

    #[test]
    fn odd_names_are_refused() {
        for name in [
            "", "../etc", "a/../b", ".hidden", "a//b", "/abs", "a b", "a\\b", "<script>", "naïve",
        ] {
            assert!(check(one(name, "LICENSE", "x")).is_none(), "part {name:?}");
            assert!(check(one("lwjgl", name, "x")).is_none(), "file {name:?}");
        }
        assert!(check(one(&"a".repeat(MAX_NAME + 1), "LICENSE", "x")).is_none());
    }

    #[test]
    fn control_characters_go() {
        let licenses = check(one("lwjgl", "LICENSE", "a\u{1b}[31mb\u{0}c\r\nd")).expect("checked");
        assert_eq!(licenses.parts[0].files[0].text, "a[31mbc\nd");
    }

    #[test]
    fn sizes_are_bounded() {
        assert!(check(one("lwjgl", "LICENSE", &"x".repeat(MAX_TEXT + 1))).is_none());
        let big = "x".repeat(MAX_TEXT);
        let parts: Vec<_> = (0..(MAX_TOTAL / MAX_TEXT + 1))
            .map(|i| json!({ "name": format!("p{i}"), "files": [{ "name": "LICENSE", "text": big }] }))
            .collect();
        assert!(check(json!({ "versions": "", "parts": parts })).is_none());
        let many: Vec<_> = (0..=MAX_PARTS)
            .map(|i| json!({ "name": format!("p{i}"), "files": [{ "name": "LICENSE", "text": "x" }] }))
            .collect();
        assert!(check(json!({ "versions": "", "parts": many })).is_none());
        assert!(check(json!({ "versions": "x".repeat(MAX_VERSIONS + 1), "parts": [{ "name": "a", "files": [{ "name": "b", "text": "c" }] }] })).is_none());
    }

    #[test]
    fn junk_is_refused() {
        for raw in [
            json!(null),
            json!("text"),
            json!({ "versions": "", "parts": [] }),
            json!({ "versions": "", "parts": [{ "name": "a", "files": [] }] }),
            json!({ "versions": 1, "parts": [{ "name": "a", "files": [{ "name": "b", "text": "c" }] }] }),
            json!({ "parts": [{ "name": "a", "files": [{ "name": "b", "text": "c" }] }] }),
        ] {
            assert!(check(raw.clone()).is_none(), "{raw}");
        }
    }

    #[test]
    fn a_computer_has_none() {
        if !cfg!(target_os = "android") {
            assert!(load().is_none());
        }
    }
}
