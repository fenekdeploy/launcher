//! Whether the launcher the uninstaller was opened for still works: what keeps it from
//! starting is mended instead of removed. Decided from files alone, so it is tested on every
//! system; Windows' own word on the program's signature comes in from `win::mend`.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// What keeps the launcher from opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// `launcher.exe` is not there: an antivirus or the player took it.
    Missing,
    /// It is empty, cut short or changed: an update cut off, a failing disk.
    Damaged,
    /// Windows lost WebView2, which draws the launcher's window.
    Webview,
    /// It would open, but no shortcut leads to it.
    Shortcut,
}

impl Trouble {
    /// The word the statistics count.
    pub fn word(self) -> &'static str {
        match self {
            Trouble::Missing => "missing",
            Trouble::Damaged => "damaged",
            Trouble::Webview => "webview",
            Trouble::Shortcut => "shortcut",
        }
    }
}

/// The program as its file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Missing,
    Damaged,
    Whole,
    /// It is there but could not be read: nothing is said of it.
    Unknown,
}

/// The most sections a Windows program has.
const MAX_SECTIONS: u16 = 96;

/// How `path` looks as a Windows program: whole when every part its header names is
/// inside the file.
pub fn program(path: &Path) -> Program {
    let meta = match std::fs::metadata(path) {
        Ok(m) if m.is_file() => m,
        Ok(_) => return Program::Unknown,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Program::Missing,
        Err(_) => return Program::Unknown,
    };
    let Ok(mut file) = File::open(path) else {
        return Program::Unknown;
    };
    match needs_bytes(&mut file) {
        Ok(Some(end)) if end <= meta.len() => Program::Whole,
        Ok(_) => Program::Damaged,
        // The header itself is cut.
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Program::Damaged,
        Err(_) => Program::Unknown,
    }
}

/// Where the last part a program's header names ends; `None` for a file that is no
/// Windows program.
fn needs_bytes(file: &mut (impl Read + Seek)) -> io::Result<Option<u64>> {
    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }
    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(u64::from(u32_at(&dos, 60))))?;
    let mut head = [0u8; 24];
    file.read_exact(&mut head)?;
    let sections = u16_at(&head, 6);
    if &head[..4] != b"PE\0\0" || sections == 0 || sections > MAX_SECTIONS {
        return Ok(None);
    }
    let mut optional = vec![0u8; usize::from(u16_at(&head, 20))];
    file.read_exact(&mut optional)?;
    let mut end = 0u64;
    for _ in 0..sections {
        let mut section = [0u8; 40];
        file.read_exact(&mut section)?;
        let part = u64::from(u32_at(&section, 20)) + u64::from(u32_at(&section, 16));
        end = end.max(part);
    }
    // The signature lies after the sections; its place is the fifth data directory. The
    // package's own uninstaller is a 32-bit program, whose directories start sooner.
    let directories = match optional.get(..2) {
        Some([0x0b, 0x01]) => Some(96),
        Some([0x0b, 0x02]) => Some(112),
        _ => None,
    };
    if let Some(at) = directories.map(|start| start + 4 * 8)
        && optional.len() >= at + 8
    {
        let part = u64::from(u32_at(&optional, at)) + u64::from(u32_at(&optional, at + 4));
        end = end.max(part);
    }
    Ok(Some(end))
}

/// What is wrong, most in the way first. `changed`: Windows says the program's
/// signature does not fit its bytes. `shortcut`: whether one leads to the launcher, or
/// `None` where none was ever made (a portable or a moved copy).
pub fn trouble(
    program: Program,
    changed: bool,
    webview: bool,
    shortcut: Option<bool>,
) -> Option<Trouble> {
    match program {
        Program::Missing => Some(Trouble::Missing),
        Program::Damaged => Some(Trouble::Damaged),
        Program::Whole | Program::Unknown if changed => Some(Trouble::Damaged),
        _ if !webview => Some(Trouble::Webview),
        _ if shortcut == Some(false) => Some(Trouble::Shortcut),
        _ => None,
    }
}

/// Shortcut files looked at in one folder, and the largest one read.
const MAX_SHORTCUTS: usize = 500;
const MAX_SHORTCUT: u64 = 64 * 1024;

/// The shortcuts in `folder` with their bytes.
fn shortcuts(folder: &Path) -> impl Iterator<Item = (PathBuf, Vec<u8>)> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .take(MAX_SHORTCUTS)
        .filter_map(|p| {
            let mut bytes = Vec::new();
            let file = File::open(&p).ok()?;
            file.take(MAX_SHORTCUT).read_to_end(&mut bytes).ok()?;
            Some((p, bytes))
        })
}

/// Whether a shortcut in `folder` leads to `exe`, whatever the player named it.
pub fn leads_here(folder: &Path, exe: &str) -> bool {
    shortcuts(folder).any(|(_, bytes)| names(&bytes, exe))
}

/// The shortcuts in `folder` that lead to `exe` for certain, to be removed with it: its
/// whole path is in them. One that only ends the same may be another program's.
pub fn leading_here(folder: &Path, exe: &str) -> Vec<PathBuf> {
    shortcuts(folder)
        .filter(|(_, bytes)| holds(bytes, exe))
        .map(|(path, _)| path)
        .collect()
}

/// Whether a shortcut's bytes name `exe`: its path is written in them as text, one or
/// two bytes a letter. In one byte, letters beyond ASCII depend on the computer's code
/// page, so only the path after the last of them is looked for.
fn names(shortcut: &[u8], exe: &str) -> bool {
    holds(
        shortcut,
        exe.rsplit(|c: char| !c.is_ascii()).next().unwrap_or(exe),
    )
}

/// Whether `text` is in a shortcut's bytes, one or two bytes a letter.
fn holds(shortcut: &[u8], text: &str) -> bool {
    let lower = |b: &[u8]| b.to_ascii_lowercase();
    let shortcut = lower(shortcut);
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [lower(text.as_bytes()), lower(&wide)]
        .iter()
        .any(|name| !name.is_empty() && shortcut.windows(name.len()).any(|w| w == name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A small 64-bit program: a header, one section of `body` bytes at 0x200, and a
    /// signature of `cert` bytes after it.
    fn exe(body: u32, cert: u32) -> Vec<u8> {
        built(0x20b, 144, body, cert)
    }

    /// The same of the kind `magic`, with the signature's place `signed` bytes into its
    /// optional header.
    fn built(magic: u16, signed: usize, body: u32, cert: u32) -> Vec<u8> {
        let mut b = vec![0u8; 0x200];
        b[..2].copy_from_slice(b"MZ");
        b[60] = 0x80;
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x86] = 1;
        b[0x94] = 240;
        let optional = 0x98;
        b[optional..optional + 2].copy_from_slice(&magic.to_le_bytes());
        let at = optional + signed;
        if cert > 0 {
            b[at..at + 4].copy_from_slice(&(0x200 + body).to_le_bytes());
            b[at + 4..at + 8].copy_from_slice(&cert.to_le_bytes());
        }
        let section = optional + 240;
        b[section + 16..section + 20].copy_from_slice(&body.to_le_bytes());
        b[section + 20..section + 24].copy_from_slice(&0x200u32.to_le_bytes());
        b.resize(0x200 + (body + cert) as usize, 7);
        b
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fenek-health-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_program_cut_anywhere_is_damaged() {
        let dir = folder("cut");
        let path = dir.join("launcher.exe");
        assert_eq!(program(&path), Program::Missing);
        assert_eq!(program(&dir), Program::Unknown);
        let whole = exe(3000, 500);
        fs::write(&path, &whole).unwrap();
        assert_eq!(program(&path), Program::Whole);
        // Longer than its header says is fine: the linker may leave more.
        fs::write(&path, [whole.as_slice(), &[0; 9]].concat()).unwrap();
        assert_eq!(program(&path), Program::Whole);
        for cut in [0, 1, 63, 64, 0x90, 0x1ff, 0x200, 2000, 3512, 4011] {
            fs::write(&path, &whole[..cut]).unwrap();
            assert_eq!(program(&path), Program::Damaged, "{cut}");
        }
        // A failing disk leaves the right length and nothing inside.
        fs::write(&path, vec![0; whole.len()]).unwrap();
        assert_eq!(program(&path), Program::Damaged);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_32_bit_program_cut_in_its_signature_is_damaged() {
        let dir = folder("cut32");
        let path = dir.join("uninstall.exe");
        let whole = built(0x10b, 128, 3000, 500);
        fs::write(&path, &whole).unwrap();
        assert_eq!(program(&path), Program::Whole);
        for cut in [2000, 3512, 4011] {
            fs::write(&path, &whole[..cut]).unwrap();
            assert_eq!(program(&path), Program::Damaged, "{cut}");
        }
        // One without a signature ends with its section.
        fs::write(&path, built(0x10b, 128, 3000, 0)).unwrap();
        assert_eq!(program(&path), Program::Whole);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn junk_headers_are_read_within_the_file() {
        let dir = folder("junk");
        let path = dir.join("launcher.exe");
        let mut far = exe(10, 0);
        far[60..64].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut many = exe(10, 0);
        many[0x86..0x88].copy_from_slice(&u16::MAX.to_le_bytes());
        let mut huge = exe(10, 0);
        huge[0x94..0x96].copy_from_slice(&u16::MAX.to_le_bytes());
        for bytes in [far, many, huge] {
            fs::write(&path, bytes).unwrap();
            assert_eq!(program(&path), Program::Damaged);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_worst_trouble_is_told_first() {
        use Program::{Damaged, Missing, Unknown, Whole};
        assert_eq!(
            trouble(Missing, false, false, Some(false)),
            Some(Trouble::Missing)
        );
        assert_eq!(trouble(Damaged, false, false, None), Some(Trouble::Damaged));
        assert_eq!(trouble(Whole, true, true, None), Some(Trouble::Damaged));
        assert_eq!(
            trouble(Whole, false, false, Some(false)),
            Some(Trouble::Webview)
        );
        assert_eq!(
            trouble(Whole, false, true, Some(false)),
            Some(Trouble::Shortcut)
        );
        assert_eq!(trouble(Whole, false, true, Some(true)), None);
        assert_eq!(trouble(Whole, false, true, None), None);
        assert_eq!(trouble(Unknown, false, true, Some(true)), None);
    }

    #[test]
    fn a_renamed_shortcut_still_leads_to_the_launcher() {
        let dir = folder("lnk");
        let exe = r"C:\Users\Alex\AppData\Local\Fenek Launcher\launcher.exe";
        assert!(!leads_here(&dir, exe));
        assert!(!leads_here(&dir.join("gone"), exe));
        let wide = |t: &str| -> Vec<u8> { t.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        fs::write(dir.join("Other.lnk"), wide(r"C:\Other\launcher.exe")).unwrap();
        fs::write(dir.join("notes.txt"), wide(exe)).unwrap();
        assert!(!leads_here(&dir, exe));
        let link = dir.join("Minecraft.LNK");
        fs::write(
            &link,
            [b"L\0\0\0".as_slice(), &wide(&exe.to_uppercase())].concat(),
        )
        .unwrap();
        assert!(leads_here(&dir, exe));
        fs::write(&link, [b"L\0\0\0", exe.as_bytes()].concat()).unwrap();
        assert!(leads_here(&dir, exe));
        assert_eq!(leading_here(&dir, exe), std::slice::from_ref(&link));
        // A user name of another alphabet, in a code page's single bytes.
        let named = "C:\\Users\\\u{410}\u{43b}\\AppData\\Local\\Fenek Launcher\\launcher.exe";
        let ansi = [
            b"C:\\Users\\\xc0\xeb".as_slice(),
            br"\AppData\Local\Fenek Launcher\launcher.exe",
        ];
        fs::write(&link, ansi.concat()).unwrap();
        assert!(leads_here(&dir, named));
        // That is enough to say one is there, not to remove it.
        assert!(leading_here(&dir, named).is_empty());
        fs::write(&link, wide(named)).unwrap();
        assert_eq!(leading_here(&dir, named), [link]);
        fs::remove_dir_all(dir).unwrap();
    }
}
