//! The launcher's own fonts in the installer: Public Sans for Latin
//! (and its extended letters), Golos Text for the next alphabet (and its extended letters),
//! a Noto Sans family for right-to-left letters, the same variable WOFF2 files the launcher loads from
//! `@fontsource-variable` (copied into `crates/setup/fonts`, with their SIL Open Font
//! License). DirectWrite unpacks them on Windows 10 1709 and later; before
//! that the window keeps the system's Segoe UI.

/// Public Sans's Latin part; the window's main font.
pub const LATIN: &[u8] = include_bytes!("../fonts/public-sans-latin-wght-normal.woff2");
pub const LATIN_EXT: &[u8] = include_bytes!("../fonts/public-sans-latin-ext-wght-normal.woff2");
pub const CYRILLIC: &[u8] = include_bytes!("../fonts/golos-text-cyrillic-wght-normal.woff2");
pub const CYRILLIC_EXT: &[u8] =
    include_bytes!("../fonts/golos-text-cyrillic-ext-wght-normal.woff2");
pub const ARABIC: &[u8] = include_bytes!("../fonts/noto-sans-arabic-arabic-wght-normal.woff2");

/// The family names inside the files. A variable font's named instances can give
/// DirectWrite other names too ("Public Sans Thin"), so the window asks the loaded
/// file for its name and uses this one only when it cannot.
pub const PUBLIC_SANS: &str = "Public Sans";
pub const GOLOS: &str = "Golos Text";
pub const NOTO_ARABIC: &str = "Noto Sans Arabic";

/// The letters each part covers, as the launcher's stylesheets give them
/// (`unicode-range` in `@fontsource-variable/*/wght.css`).
pub const CYRILLIC_RANGES: &[(u32, u32)] = &[
    (0x0301, 0x0301),
    (0x0400, 0x045f),
    (0x0490, 0x0491),
    (0x04b0, 0x04b1),
    (0x2116, 0x2116),
];
/// Public Sans's other Latin letters (marks and extended letters).
pub const LATIN_EXT_RANGES: &[(u32, u32)] = &[
    (0x0100, 0x02ba),
    (0x02bd, 0x02c5),
    (0x02c7, 0x02cc),
    (0x02ce, 0x02d7),
    (0x02dd, 0x02ff),
    (0x1d00, 0x1dbf),
    (0x1e00, 0x1e9f),
    (0x1ef2, 0x1eff),
    (0x2020, 0x2020),
    (0x20a0, 0x20ab),
    (0x20ad, 0x20c0),
    (0x2113, 0x2113),
    (0x2c60, 0x2c7f),
    (0xa720, 0xa7ff),
];
/// Golos Text's other letters (its extended alphabet).
pub const CYRILLIC_EXT_RANGES: &[(u32, u32)] = &[
    (0x0460, 0x052f),
    (0x1c80, 0x1c8a),
    (0x20b4, 0x20b4),
    (0x2de0, 0x2dff),
    (0xa640, 0xa69f),
    (0xfe2e, 0xfe2f),
];
pub const ARABIC_RANGES: &[(u32, u32)] = &[
    (0x0600, 0x06ff),
    (0x0750, 0x077f),
    (0x0870, 0x088e),
    (0x0890, 0x0891),
    (0x0897, 0x08e1),
    (0x08e3, 0x08ff),
    (0xfb50, 0xfdff),
    (0xfe70, 0xfe74),
    (0xfe76, 0xfefc),
];

/// Public Sans's Latin part (ASCII, Latin-1 and a few more).
const LATIN_RANGES: &[(u32, u32)] = &[
    (0x0000, 0x00ff),
    (0x0131, 0x0131),
    (0x0152, 0x0153),
    (0x02bb, 0x02bc),
    (0x02c6, 0x02c6),
    (0x02da, 0x02da),
    (0x02dc, 0x02dc),
    (0x0304, 0x0304),
    (0x0308, 0x0308),
    (0x0329, 0x0329),
];

/// Whether our fonts draw every letter of `text`; a language with a letter they lack is
/// drawn in Windows' own font, so that no word mixes two fonts. Signs and punctuation
/// may come from Windows' fonts either way.
pub fn covers(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).all(|c| {
        let c = u32::from(c);
        [
            LATIN_RANGES,
            LATIN_EXT_RANGES,
            CYRILLIC_RANGES,
            CYRILLIC_EXT_RANGES,
            ARABIC_RANGES,
        ]
        .iter()
        .any(|ranges| ranges.iter().any(|&(a, b)| (a..=b).contains(&c)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_fonts_are_woff2() {
        for f in [LATIN, LATIN_EXT, CYRILLIC, CYRILLIC_EXT, ARABIC] {
            assert_eq!(&f[..4], b"wOF2");
            assert_eq!(
                u32::from_be_bytes([f[8], f[9], f[10], f[11]]) as usize,
                f.len()
            );
        }
    }

    /// The copies are the launcher's own files: after the launcher's fonts are updated,
    /// copy them again (this test says which).
    #[test]
    fn the_fonts_match_the_launchers() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../node_modules/@fontsource-variable");
        for (ours, theirs) in [
            (
                LATIN,
                "public-sans/files/public-sans-latin-wght-normal.woff2",
            ),
            (
                LATIN_EXT,
                "public-sans/files/public-sans-latin-ext-wght-normal.woff2",
            ),
            (
                CYRILLIC_EXT,
                "golos-text/files/golos-text-cyrillic-ext-wght-normal.woff2",
            ),
            (
                CYRILLIC,
                "golos-text/files/golos-text-cyrillic-wght-normal.woff2",
            ),
            (
                ARABIC,
                "noto-sans-arabic/files/noto-sans-arabic-arabic-wght-normal.woff2",
            ),
        ] {
            // Only where the launcher's packages are installed.
            if let Ok(theirs_bytes) = std::fs::read(root.join(theirs)) {
                assert!(
                    ours == theirs_bytes.as_slice(),
                    "copy {theirs} into crates/setup/fonts"
                );
            }
        }
    }

    #[test]
    fn the_ranges_are_ordered_and_apart() {
        for ranges in [
            LATIN_EXT_RANGES,
            CYRILLIC_RANGES,
            CYRILLIC_EXT_RANGES,
            ARABIC_RANGES,
        ] {
            for r in ranges {
                assert!(r.0 <= r.1);
            }
            for pair in ranges.windows(2) {
                assert!(pair[0].1 < pair[1].0);
            }
        }
        // Every letter of a language drawn in our fonts is in them.
        for lang in crate::ui::text::langs().iter() {
            let w = lang.words();
            let own = [w.install, w.settings, w.caption, w.language]
                .iter()
                .all(|t| covers(t));
            assert!(own || !lang.own_font(), "{}", lang.tag());
        }
        for (tag, own) in [
            ("en", true),
            ("ru", true),
            ("ar", true),
            ("kk", true),
            ("pl", true),
        ] {
            assert_eq!(
                crate::ui::text::Lang::from_tag(tag).map(|l| l.own_font()),
                Some(own),
                "{tag}"
            );
        }
        for tag in ["vi", "el", "ja", "hi"] {
            if let Some(l) = crate::ui::text::Lang::from_tag(tag) {
                assert!(!l.own_font(), "{tag}");
            }
        }
    }
}
