//! Whether Java can take a folder's path, and where the data goes when it can't.
//!
//! On Windows, Java's own program reads its arguments and finds itself through the
//! system's ANSI code page (JDK-8124977, still open): a letter that code page lacks
//! arrives as `?` (newer Java) or as a look-alike letter (Java 8, best fit), so a game
//! whose files sit under such a name does not start, and Java before 17 cannot load a
//! library from there either (JDK-8195129). The usual case is a user folder: code
//! page 1258 has no single letter "ổ", code page 1251 has no "é". A `!` breaks the `jar:` addresses Java builds from file paths, and Java's class
//! path separator (`;` on Windows, `:` elsewhere) cuts a path in two.
//!
//! Which letters survive depends on the code page, the Java version and the call that
//! opens the file, so the default folder doesn't rely on it: on Windows, unless its path
//! is all ASCII, the data goes to [`java_place`], a folder of plain letters under
//! ProgramData ([`default_place`]). The installer and the launcher both ask here, so the
//! player never has to move anything by hand. The code page is asked ([`ansi_holds`])
//! only about a folder already in use or picked by the player.

use std::path::{Path, PathBuf};

/// Why Java can't take a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavaPathProblem {
    /// A letter the system's code page doesn't have (Windows).
    Letters,
    /// A character Java reads as a separator: `!`, or the class path separator.
    Mark(char),
}

/// Java's class path separator on this system.
const SEPARATOR: char = if cfg!(windows) { ';' } else { ':' };

/// Why Java can't take `text` as a path, with `holds` saying whether the system's code
/// page has every character of a text.
pub fn java_text_problem(text: &str, holds: impl Fn(&str) -> bool) -> Option<JavaPathProblem> {
    // A drive's colon (`C:`) is no separator.
    let bytes = text.as_bytes();
    let rest = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        &text[2..]
    } else {
        text
    };
    if let Some(mark) = rest.chars().find(|c| *c == '!' || *c == SEPARATOR) {
        return Some(JavaPathProblem::Mark(mark));
    }
    (!text.is_ascii() && !holds(text)).then_some(JavaPathProblem::Letters)
}

/// Why Java on this computer can't take `path`; a path that isn't Unicode text can't
/// be passed at all.
pub fn java_path_problem(path: &Path) -> Option<JavaPathProblem> {
    match path.to_str() {
        Some(text) => java_text_problem(text, ansi_holds),
        None => Some(JavaPathProblem::Letters),
    }
}

/// A folder the launcher wrote: settings plus its instances or compatibility list.
pub fn holds_launcher_data(path: &Path) -> bool {
    path.join("settings.json").is_file()
        && (path.join("instances").is_dir() || path.join("compatibility.json").is_file())
}

/// Where the default data goes on Windows instead of `per_user`: [`java_place`], unless
/// `per_user` is all ASCII without a separator, or already holds the launcher's data
/// under a path Java here can take, so a player whose games start keeps their folder.
/// `None` keeps `per_user`.
pub fn default_place(program_data: &Path, per_user: &Path) -> Option<PathBuf> {
    let ascii = per_user.to_str().is_some_and(str::is_ascii);
    let stays = java_path_problem(per_user).is_none() && (ascii || holds_launcher_data(per_user));
    if stays {
        None
    } else {
        java_place(program_data, per_user)
    }
}

/// The data folder for a player whose default one doesn't suit Java ([`default_place`]):
/// `<ProgramData>\FenekData-<16 hex digits>`, named after the default folder so
/// every account of the computer gets its own. `None` when ProgramData's own path
/// isn't fit either.
///
/// The folder sits right in ProgramData, whose own entries only their owner and
/// administrators may rename or remove; another account may make it first, so the
/// launcher checks that its owner is the player before using it and then closes it to
/// everyone else.
fn java_place(program_data: &Path, default: &Path) -> Option<PathBuf> {
    if !program_data.is_absolute() || java_path_problem(program_data).is_some() {
        return None;
    }
    Some(program_data.join(format!("FenekData-{:016x}", place_key(default))))
}

/// FNV-1a over the default folder's path, lowercase and with `\` and `/` alike, so the
/// installer's spelling and the launcher's give one name.
fn place_key(default: &Path) -> u64 {
    let text = default.to_string_lossy().to_lowercase().replace('/', "\\");
    text.trim_end_matches('\\')
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

/// Whether the system's ANSI code page has every character of `text`, without
/// look-alikes (Windows); elsewhere Java reads paths as they are.
pub fn ansi_holds(text: &str) -> bool {
    #[cfg(windows)]
    {
        windows_ansi::holds(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        true
    }
}

#[cfg(windows)]
mod windows_ansi {
    use windows::Win32::Globalization::{
        GetACP, IsDBCSLeadByteEx, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar,
        WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
    };
    use windows::core::{BOOL, PCSTR};

    /// UTF-8 as the system code page ("Beta: Use Unicode UTF-8").
    const UTF8: u32 = 65001;

    pub(super) fn holds(text: &str) -> bool {
        // SAFETY: no arguments, reads the system's setting.
        #[allow(unsafe_code)]
        let page = unsafe { GetACP() };
        page == UTF8 || comes_back(page, text)
    }

    /// Whether `text` written in `page` and read back a character at a time, as Java
    /// reads its arguments, is the very same text. Asking Windows only whether a
    /// character had no place isn't enough: code page 1258 has no "ổ" but takes it as
    /// "ô" and a separate mark, which Java reads as two characters, so the path names a
    /// folder that doesn't exist.
    ///
    /// The folder's own name may hold that letter as "ô" and the mark already. Then each
    /// character has its place in the page, but Windows may join the two when a program
    /// opens the file by its bytes, as Java does for its agent's jar. So a separate mark
    /// (U+0300 to U+036F) never fits.
    pub(super) fn comes_back(page: u32, text: &str) -> bool {
        if text.chars().any(|c| matches!(c, '\u{300}'..='\u{36F}')) {
            return false;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return true;
        }
        let mut lossy = BOOL::default();
        // No code page here takes more than two bytes for one UTF-16 unit, or two for a
        // letter it splits.
        let mut bytes = vec![0u8; wide.len() * 4];
        // SAFETY: `wide`, `bytes` and `lossy` outlive the call, which writes at most
        // `bytes.len()` bytes.
        #[allow(unsafe_code)]
        let written = unsafe {
            WideCharToMultiByte(
                page,
                WC_NO_BEST_FIT_CHARS,
                &wide,
                Some(&mut bytes),
                PCSTR::null(),
                Some(&mut lossy),
            )
        };
        let Ok(written) = usize::try_from(written) else {
            return false;
        };
        if written == 0 || lossy.as_bool() {
            return false;
        }
        let bytes = &bytes[..written];
        let mut back = Vec::with_capacity(wide.len());
        let mut at = 0;
        while at < bytes.len() {
            // SAFETY: two plain values.
            #[allow(unsafe_code)]
            let lead = unsafe { IsDBCSLeadByteEx(page, bytes[at]) }.is_ok();
            let len = if lead && at + 1 < bytes.len() { 2 } else { 1 };
            let mut one = [0u16; 4];
            // SAFETY: both slices outlive the call, which writes at most `one.len()` units.
            #[allow(unsafe_code)]
            let units = unsafe {
                MultiByteToWideChar(
                    page,
                    MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
                    &bytes[at..at + len],
                    Some(&mut one),
                )
            };
            let Some(units) = usize::try_from(units).ok().and_then(|n| one.get(..n)) else {
                return false;
            };
            back.extend_from_slice(units);
            at += len;
        }
        back == wide
    }

    #[cfg(test)]
    mod tests {
        use super::comes_back;

        #[test]
        fn a_letter_split_or_missing_does_not_come_back() {
            assert!(!comes_back(1258, r"C:\Users\cổ"));
            assert!(!comes_back(1258, "C:\\Users\\c\u{F4}\u{309}"));
            assert!(comes_back(1258, r"C:\Users\cô"));
            assert!(comes_back(1251, "C:\\Users\\\u{418}\u{432}\u{430}\u{43D}"));
            assert!(!comes_back(1251, r"C:\Users\Jürgen"));
            assert!(comes_back(1252, r"C:\Users\Jürgen"));
            assert!(comes_back(932, "C:\\Users\\\u{30C6}\u{30B9}\u{30C8}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_and_missing_letters_are_found() {
        let cp1258 = |t: &str| !t.contains('ổ');
        assert_eq!(java_text_problem(r"\Users\Alex\AppData", cp1258), None);
        assert_eq!(
            java_text_problem(r"\Users\cổ\AppData", cp1258),
            Some(JavaPathProblem::Letters)
        );
        assert_eq!(java_text_problem(r"\Users\cô\AppData", cp1258), None);
        assert_eq!(
            java_text_problem(r"\Users\Cool!Kid", cp1258),
            Some(JavaPathProblem::Mark('!'))
        );
        assert_eq!(
            java_text_problem(&format!("/home/a{SEPARATOR}b"), cp1258),
            Some(JavaPathProblem::Mark(SEPARATOR))
        );
        assert_eq!(java_text_problem(r"D:\Games", cp1258), None);
        // Plain letters never ask the code page.
        assert_eq!(java_text_problem("/home/alex", |_| false), None);
    }

    #[test]
    fn only_a_plain_or_used_default_folder_stays() {
        let data = if cfg!(windows) {
            PathBuf::from(r"C:\ProgramData")
        } else {
            PathBuf::from("/var/lib")
        };
        let dir = crate::tests::tempfile_dir();
        assert_eq!(default_place(&data, &dir.join("Alex")), None);
        assert!(default_place(&data, &dir.join("Cool!Kid")).is_some());
        // Both spellings of one letter, whatever the code page.
        for name in ["c\u{1ED5}", "c\u{F4}\u{309}", "J\u{FC}rgen"] {
            assert!(default_place(&data, &dir.join(name)).is_some());
        }
        // One in use stays only while Java can take it.
        for name in ["J\u{FC}rgen", "Cool!Kid"] {
            let used = dir.join(name);
            assert!(std::fs::create_dir_all(used.join("instances")).is_ok());
            assert!(std::fs::write(used.join("settings.json"), "{}").is_ok());
            assert_eq!(
                default_place(&data, &used).is_none(),
                java_path_problem(&used).is_none()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_place_is_one_per_default_folder_and_spelling_does_not_matter() {
        let data = if cfg!(windows) {
            PathBuf::from(r"C:\ProgramData")
        } else {
            PathBuf::from("/var/lib")
        };
        let one = java_place(&data, Path::new(r"C:\Users\cổ\AppData\Local\FenekData"));
        let same = java_place(&data, Path::new(r"c:/users/CỔ/appdata/local/fenekdata/"));
        let other = java_place(&data, Path::new(r"C:\Users\Ana\AppData\Local\FenekData"));
        assert_eq!(one, same);
        assert_ne!(one, other);
        let Some(one) = one else {
            panic!("no place under {}", data.display());
        };
        assert_eq!(one.parent(), Some(data.as_path()));
        let name = one.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        assert!(name.starts_with("FenekData-") && name.len() == "FenekData-".len() + 16);
        assert!(name.is_ascii());
        assert_eq!(java_place(Path::new("relative"), Path::new("x")), None);
        assert_eq!(java_place(&data.join("a!b"), Path::new("x")), None);
    }
}
