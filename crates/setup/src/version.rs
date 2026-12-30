//! The launcher's version in this installer, and how it stands to the one installed
//! an older one is updated, the same one can be opened or put in again, and a
//! newer one is only opened.

use std::cmp::Ordering;

/// The launcher version this installer puts in: `src-tauri/Cargo.toml`, read by
/// `build.rs`, the same file the NSIS package inside was built from.
pub const OURS: &str = env!("SETUP_LAUNCHER_VERSION");

/// Longer version text is not a version: the registry value is anyone's to write.
const MAX_LEN: usize = 32;

/// A version as semver orders it: three numbers, then an optional pre-release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    numbers: [u64; 3],
    pre: Vec<String>,
}

/// `1.2.3` or `1.2.3-beta.1`, with an optional `+build` that semver ignores.
/// Anything else, too long or with other characters, is `None`.
pub fn parse(text: &str) -> Option<Version> {
    let text = text.trim();
    if text.is_empty()
        || text.len() > MAX_LEN
        || !text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    {
        return None;
    }
    let text = text.split('+').next()?;
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    let mut numbers = [0u64; 3];
    let mut parts = core.split('.');
    for n in &mut numbers {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre {
        None => Vec::new(),
        Some(pre) => {
            let ids: Vec<String> = pre.split('.').map(str::to_owned).collect();
            // Semver lets a pre-release id hold hyphens: 1.0.0-alpha-1.
            if ids.iter().any(String::is_empty) {
                return None;
            }
            ids
        }
    };
    Some(Version { numbers, pre })
}

fn compare_ids(a: &str, b: &str) -> Ordering {
    let numeric = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    match (numeric(a), numeric(b)) {
        (true, true) => (a.len(), a).cmp(&(b.len(), b)),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A pre-release comes before its release.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = compare_ids(a, b);
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The installed launcher next to the one in this installer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Older, or its version is unknown: this installer updates it.
    Older,
    Same,
    /// Newer than this installer's: it is only opened.
    Newer,
}

/// How `installed` stands to `ours`; an unreadable version counts as older, as the
/// NSIS package's own check does.
pub fn standing(installed: Option<&str>, ours: &str) -> Standing {
    match (installed.and_then(parse), parse(ours)) {
        (Some(i), Some(o)) => match i.cmp(&o) {
            Ordering::Less => Standing::Older,
            Ordering::Equal => Standing::Same,
            Ordering::Greater => Standing::Newer,
        },
        _ => Standing::Older,
    }
}

/// Whether a program of version `text` is surely older than this one: an unreadable
/// version is not.
pub fn older(text: &str) -> bool {
    parse(text.trim()).is_some_and(|v| Some(v) < parse(OURS))
}

/// The installed version as it may be shown: only when it reads as a version.
pub fn shown(installed: Option<&str>) -> Option<String> {
    let text = installed?.trim();
    parse(text).map(|_| text.to_owned())
}

/// Windows before 10 by its name, from the `CurrentVersion` its registry keeps
/// (Windows 10 and 11 keep "6.3" there too, so this is asked only when they do not
/// answer as 10).
pub fn old_windows_name(current_version: &str) -> Option<&'static str> {
    match current_version.trim() {
        "6.3" => Some("8.1"),
        "6.2" => Some("8"),
        "6.1" => Some("7"),
        "6.0" => Some("Vista"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_version_is_a_version() {
        assert!(parse(OURS).is_some(), "{OURS}");
    }

    #[test]
    fn only_a_readable_lower_version_is_older() {
        assert!(older("1.2.9"));
        for text in [OURS, "999.0.0", "", "latest"] {
            assert!(!older(text), "{text}");
        }
    }

    #[test]
    fn versions_order_as_semver_says() {
        let order = [
            "0.1.0",
            "0.1.1",
            "0.2.0-alpha",
            "0.2.0-alpha.1",
            "0.2.0-alpha.beta",
            "0.2.0-beta",
            "0.2.0-beta.2",
            "0.2.0-beta.11",
            "0.2.0-rc.1",
            "0.2.0",
            "0.10.0",
            "1.0.0",
        ];
        for pair in order.windows(2) {
            let (a, b) = (parse(pair[0]).unwrap(), parse(pair[1]).unwrap());
            assert!(a < b, "{} < {}", pair[0], pair[1]);
        }
        assert_eq!(parse("1.2.3+build.5"), parse("1.2.3"));
        assert!(parse("1.0.0-alpha-1").unwrap() < parse("1.0.0-alpha-2").unwrap());
    }

    #[test]
    fn junk_is_not_a_version() {
        for junk in [
            "",
            " ",
            "1",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1..3",
            "01234567890.0.0",
            "1.2.3-",
            "1.2.3-a..b",
            "1.2.3 beta",
            "1.2.3\u{202e}",
            "1.2.3-ы",
            "1.2.3/../..",
            "1.2.3-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert_eq!(parse(junk), None, "{junk:?}");
            assert_eq!(shown(Some(junk)), None, "{junk:?}");
        }
    }

    #[test]
    fn the_installed_launcher_is_older_the_same_or_newer() {
        assert_eq!(standing(Some("0.1.0"), "0.2.0"), Standing::Older);
        assert_eq!(standing(Some("0.2.0"), "0.2.0"), Standing::Same);
        assert_eq!(standing(Some(" 0.2.0 "), "0.2.0"), Standing::Same);
        assert_eq!(standing(Some("0.3.0"), "0.2.0"), Standing::Newer);
        assert_eq!(standing(Some("0.2.0-rc.1"), "0.2.0"), Standing::Older);
        // Unknown or unreadable: updated, as before.
        assert_eq!(standing(None, "0.2.0"), Standing::Older);
        assert_eq!(standing(Some("junk"), "0.2.0"), Standing::Older);
        assert_eq!(shown(Some(" 0.1.0 ")).as_deref(), Some("0.1.0"));
    }

    #[test]
    fn old_windows_by_name() {
        assert_eq!(old_windows_name("6.3"), Some("8.1"));
        assert_eq!(old_windows_name("6.1"), Some("7"));
        assert_eq!(old_windows_name("10.0"), None);
        assert_eq!(old_windows_name("6.3\u{0}junk"), None);
    }
}
