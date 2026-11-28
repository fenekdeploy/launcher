//! Names of other launchers' builds, folders and worlds in any script
//! every script, right to left or with joined letters,
//! comes over and show as they are.
//!
//! - A name keeps any letters, digits, marks, signs and spaces. Control
//!   characters and the invisible marks that change the direction of text
//!   (with which a name can be made to read as another) are taken out.
//! - Names are kept and compared in one Unicode form (NFC): macOS keeps file
//!   names decomposed, and without it "Already here" and a repeated build
//!   would go wrong.
//! - A long name is cut at a whole letter (grapheme), never inside a
//!   syllable or an emoji.

use icu_normalizer::ComposingNormalizerBorrowed;
use unicode_segmentation::UnicodeSegmentation;

/// The longest installation name, in characters (as `validate_display_name`).
pub(super) const MAX_NAME_CHARS: usize = 64;
/// Characters of a name read at most before it is cleaned.
const MAX_RAW_CHARS: usize = 1024;

/// The invisible marks that change the direction of text: the left-to-right
/// and right-to-left marks, the right-to-left letter mark, and the embeddings,
/// overrides and isolates.
pub fn is_direction_mark(c: char) -> bool {
    matches!(
        c,
        '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// The text in Unicode's composed form (NFC).
pub fn nfc(text: &str) -> String {
    ComposingNormalizerBorrowed::new_nfc()
        .normalize(text)
        .into_owned()
}

/// At most `max` characters of `text`, cut after a whole grapheme.
pub fn cut(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for grapheme in text.graphemes(true) {
        let more = grapheme.chars().count();
        if count + more > max {
            break;
        }
        out.push_str(grapheme);
        count += more;
    }
    out
}

/// The name for an installation: what is left of `raw` without control
/// characters and direction marks, its spaces folded, in NFC, at most
/// [`MAX_NAME_CHARS`] characters.
pub fn clean_name(raw: &str) -> String {
    // Bounded before NFC, which can make a text longer.
    let kept: String = raw
        .chars()
        .take(MAX_RAW_CHARS)
        .filter(|c| !c.is_control() && !is_direction_mark(*c))
        .collect();
    let folded = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&nfc(&folded), MAX_NAME_CHARS)
}

/// A folder name of another launcher's build that may be read as one: one
/// part of a path, without control characters, not hidden and not `..`.
/// Any script is fine; the name shown is [`clean_name`]'s.
pub fn folder_id(id: &str) -> bool {
    (1..=255).contains(&id.len())
        && !id.starts_with('.')
        && !id.contains(['/', '\\', '\0'])
        && !id.chars().any(char::is_control)
        && !id.trim().is_empty()
}

/// Two names as the same: in NFC, case and surrounding spaces aside.
pub fn same_name(a: &str, b: &str) -> bool {
    nfc(a.trim()).to_lowercase() == nfc(b.trim()).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_every_script_come_over_as_they_are() {
        for name in [
            "1.20.1-Fabric 整合包",
            "Моя сборка",
            "ม็อดแพ็กของฉัน",
            "حزمة التعديلات",
            "חבילת מודים",
            "मेरा मॉडपैक",
            "マイパック",
            "모드팩",
            "Gói mod của tôi",
            "Pack 🎮✨",
        ] {
            assert_eq!(clean_name(name), name);
            assert!(folder_id(name), "{name}");
        }
    }

    #[test]
    fn direction_marks_and_control_characters_are_taken_out() {
        // A right-to-left override makes "gpj.exe" read as "exe.jpg".
        assert_eq!(clean_name("pack\u{202E}gpj.exe"), "packgpj.exe");
        assert_eq!(clean_name("\u{2067}حزمة\u{2069} \u{200F}1"), "حزمة 1");
        assert_eq!(clean_name("a\u{0}b\u{7}\tc\n d"), "abc d");
        assert_eq!(clean_name("\u{202D}\u{2066}"), "");
    }

    #[test]
    fn names_are_kept_in_one_form() {
        // A short i with its breve decomposed, as macOS keeps file names.
        let decomposed = "Мои\u{0306} мир";
        assert_eq!(clean_name(decomposed), "Мой мир");
        assert!(same_name(decomposed, " мой МИР "));
        assert!(same_name("Cafe\u{301}", "Café"));
        assert!(!same_name("Café", "Cafe"));
    }

    #[test]
    fn long_names_are_cut_at_whole_letters() {
        // A syllable here is a consonant with marks above and below it.
        let thai = "กิ่".repeat(40);
        let cut = clean_name(&thai);
        assert!(cut.chars().count() <= MAX_NAME_CHARS);
        assert_eq!(cut.chars().count() % 3, 0);
        assert!(cut.starts_with("กิ่"));
        let devanagari = "क्षि".repeat(30);
        assert_eq!(clean_name(&devanagari).chars().count() % 4, 0);
        let family = "👨\u{200D}👩\u{200D}👧".repeat(20);
        assert_eq!(clean_name(&family).chars().count() % 5, 0);
        assert_eq!(clean_name(&"я".repeat(100)).chars().count(), 64);
        assert_eq!(
            clean_name(&"\u{fdfa}".repeat(1_000_000)).chars().count(),
            64
        );
    }

    #[test]
    fn folder_ids_refuse_paths_and_hidden_names() {
        for bad in [
            "",
            ".",
            "..",
            ".hidden",
            "a/b",
            "a\\b",
            "a\0b",
            "a\u{1}",
            " ",
            &"x".repeat(256),
        ] {
            assert!(!folder_id(bad), "{bad:?}");
        }
        assert!(folder_id("1.20.1 整合包"));
        assert!(folder_id("v..2"));
    }
}
