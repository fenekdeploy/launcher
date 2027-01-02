//! The creator's code in the installer's own file name
//! stage 3b): the site's download page names the file
//! `<stem>.r-<code>.exe` when a creator's link led there, and the installer
//! leaves the code for the launcher, which tells the creator program of the
//! install and of the first game. A browser may add ` (1)` before the
//! extension on a second download.
//!
//! A short link's visit names it the same way with
//! `.s-<code>` before the creator's: `<stem>.s-tt2.r-<code>.exe`. The launcher
//! sends that code with a newcomer's steps. A friend's invite names it with
//! `.i-<code>`: the launcher asks the player about it at its first start. The game look's mark (`look.rs`) goes among
//! them the same way.

/// The letters of a creator's code (`services/earn`'s `CODE_LETTERS`).
const LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
/// A code's length.
const LENGTH: usize = 7;
/// An invite's code's length.
const INVITE_LENGTH: usize = 8;
/// Longer names are not the site's.
const MAX_NAME: usize = 255;

/// The site's marks after a file's own name, `r-` (a creator), `s-` (a short link), `i-` (a
/// friend's invite) and `g-` (the game look, `look.rs`).
const MARKS: [&str; 4] = ["r-", "s-", "i-", "g-"];

/// The word after `mark` among the marks the name ends with, the last one when
/// there are more.
pub(crate) fn marked<'a>(name: &'a str, mark: &str) -> Option<&'a str> {
    if name.len() > MAX_NAME {
        return None;
    }
    let (stem, _extension) = name.rsplit_once('.')?;
    let parts: Vec<&str> = without_copy_mark(stem).split('.').collect();
    // The first part is the file's own name, never a mark.
    for part in parts.iter().skip(1).rev() {
        if let Some(word) = part.strip_prefix(mark) {
            return Some(word);
        }
        if !MARKS.iter().any(|m| part.starts_with(m)) {
            return None;
        }
    }
    None
}

/// The creator's code in a file name, or `None` when there is none or it is not one.
pub fn from_name(name: &str) -> Option<String> {
    let code = marked(name, "r-")?;
    (code.len() == LENGTH && code.bytes().all(|b| LETTERS.contains(&b))).then(|| code.to_owned())
}

/// A short link's code in a file name: a network's prefix (one to three letters,
/// shared/social.json `short`) and up to three digits.
pub fn link_from_name(name: &str) -> Option<String> {
    let code = marked(name, "s-")?;
    let letters = code.bytes().take_while(u8::is_ascii_lowercase).count();
    let digits = &code[letters..];
    ((1..=3).contains(&letters) && digits.len() <= 3 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| code.to_owned())
}

/// The code of a friend's invite in a file name (`services/friends` invites.rs): eight of
/// the same letters.
pub fn invite_from_name(name: &str) -> Option<String> {
    let code = marked(name, "i-")?;
    (code.len() == INVITE_LENGTH && code.bytes().all(|b| LETTERS.contains(&b)))
        .then(|| code.to_owned())
}

/// `name (3)` is `name`: the browser's mark of a second download.
fn without_copy_mark(stem: &str) -> &str {
    if let Some(inner) = stem.strip_suffix(')')
        && let Some((before, number)) = inner.rsplit_once(" (")
        && (1..=3).contains(&number.len())
        && number.bytes().all(|b| b.is_ascii_digit())
    {
        return before;
    }
    stem
}

/// This program's own file name.
pub(crate) fn own_name() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.file_name()?.to_string_lossy().into_owned())
}

/// The creator's code in this program's own file name.
pub fn of_this_program() -> Option<String> {
    from_name(&own_name()?)
}

/// The short link's code in this program's own file name.
pub fn link_of_this_program() -> Option<String> {
    link_from_name(&own_name()?)
}

/// The invite's code in this program's own file name.
pub fn invite_of_this_program() -> Option<String> {
    invite_from_name(&own_name()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_code_the_site_puts_in_the_name() {
        for (name, code) in [
            ("Launcher_0.2.0_x64-setup.r-abc2345.exe", "abc2345"),
            ("Launcher_0.2.0_x64-setup.r-abc2345 (1).exe", "abc2345"),
            ("Launcher_0.2.0_x64-setup.r-abc2345 (12).EXE", "abc2345"),
            ("a.r-old2345.r-new2345.exe", "new2345"),
            ("Launcher.r-zzzzzzz.AppImage", "zzzzzzz"),
        ] {
            assert_eq!(from_name(name).as_deref(), Some(code), "{name}");
        }
        for name in [
            "Launcher_0.2.0_x64-setup.exe",
            "Launcher_0.2.0_x64-setup.r-abc234.exe",
            "Launcher_0.2.0_x64-setup.r-abc23456.exe",
            "Launcher_0.2.0_x64-setup.r-ABC2345.exe",
            "Launcher_0.2.0_x64-setup.r-abc2l45.exe",
            "Launcher_0.2.0_x64-setup.r-abc1345.exe",
            "Launcher_0.2.0_x64-setup.r-abc2345 (1234).exe",
            "Launcher_0.2.0_x64-setup.r-abc2345 (x).exe",
            "Launcher_0.2.0_x64-setup.r-abc2345(1).exe",
            "setup.r-abc2345",
            ".r-abc2345.exe/..",
            "r-abc2345.exe",
            "",
        ] {
            assert_eq!(from_name(name), None, "{name}");
        }
        let long = format!("{}.r-abc2345.exe", "a".repeat(300));
        assert_eq!(from_name(&long), None);
    }

    #[test]
    fn reads_a_friends_invite_among_the_marks() {
        let all = "Launcher_0.2.0_x64.s-tt2.i-k7qm3xrp.r-abc2345.g-1_21_4 (1).exe";
        assert_eq!(invite_from_name(all).as_deref(), Some("k7qm3xrp"));
        assert_eq!(link_from_name(all).as_deref(), Some("tt2"));
        assert_eq!(from_name(all).as_deref(), Some("abc2345"));
        for name in [
            "Launcher_0.2.0_x64.exe",
            "Launcher.i-k7qm3xr.exe",
            "Launcher.i-k7qm3xrpp.exe",
            "Launcher.i-k7qm3xr0.exe",
            "Launcher.i-K7QM3XRP.exe",
            "i-k7qm3xrp.exe",
        ] {
            assert_eq!(invite_from_name(name), None, "{name}");
        }
    }

    #[test]
    fn reads_a_short_link_beside_the_creator() {
        let both = "Launcher_0.2.0_x64-setup.s-tt2.r-abc2345 (1).exe";
        assert_eq!(link_from_name(both).as_deref(), Some("tt2"));
        assert_eq!(from_name(both).as_deref(), Some("abc2345"));
        for (name, code) in [
            ("Launcher_0.2.0_x64-setup.s-tt.exe", "tt"),
            ("Launcher.s-yt999.AppImage", "yt999"),
            ("Launcher.s-x1.exe", "x1"),
        ] {
            assert_eq!(link_from_name(name).as_deref(), Some(code), "{name}");
            assert_eq!(from_name(name), None, "{name}");
        }
        for name in [
            "Launcher_0.2.0_x64-setup.exe",
            "Launcher.s-tt1234.exe",
            "Launcher.s-TT2.exe",
            "Launcher.s-abcd1.exe",
            "Launcher.s-1.exe",
            "Launcher.s-.exe",
            "Launcher.s-tt2.x.exe",
            "s-tt2.exe",
            "Launcher.s-tt2-x.exe",
        ] {
            assert_eq!(link_from_name(name), None, "{name}");
        }
    }
}
