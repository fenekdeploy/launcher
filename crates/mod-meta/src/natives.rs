//! The native libraries a mod's jar carries and the computers they are for
//! (stage 7): the same rule in the mods catalog, which reads every jar it keeps, and in
//! the launcher, which reads the jars in an installation's mods folder.
//!
//! A mod with native code ships one library per system and processor (`.dll` for
//! Windows, `.dylib` or `.jnilib` for macOS, `.so` for Linux and Android). A phone
//! loads only libraries built for ARM. When a jar carries native libraries and none
//! of them is for ARM, the mod will not start on a phone: it is for computers only.
//!
//! Only an entry's name and its first [`HEAD`] bytes are read, never the library
//! itself, and the bytes decide, not the name: a file named `.so` that is no ELF
//! library counts for nothing. Jars inside the jar are read the same way, within the
//! bounds [`crate::read`] keeps. Jars come from anywhere, so everything here takes
//! junk.

use std::collections::BTreeSet;
use std::io::{Cursor, Read, Seek, SeekFrom};

/// The bytes of a library's start that [`platform_of`] reads.
pub const HEAD: usize = 20;

/// The largest jar read at all: a larger one is left unread before its index is parsed.
const MAX_JAR: u64 = 1024 * 1024 * 1024;
/// Entries of one archive looked at; past it the rest is left out.
const MAX_ENTRIES: usize = 100_000;
/// Libraries whose start is read, in one jar and the jars inside it.
const MAX_LIBRARIES: usize = 4096;
/// Jars inside: the largest read, how many, all their bytes, how deep.
const MAX_NESTED_SIZE: u64 = 32 * 1024 * 1024;
const MAX_NESTED: usize = 256;
const MAX_NESTED_TOTAL: u64 = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 3;
/// The longest entry name looked at.
const MAX_NAME: usize = 512;

/// Whom a native library is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Platform {
    Windows,
    Macos,
    /// Linux on a computer's processor (x86, x86-64 and every other but ARM).
    Linux,
    /// Built for ARM (an ELF library for 32- or 64-bit ARM): what a phone loads.
    Arm,
}

impl Platform {
    /// Its fixed word, as the catalog stores it and the launcher's interface reads it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::Arm => "arm",
        }
    }

    /// The platform of a word [`Self::as_str`] gave; any other word is none.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "windows" => Some(Self::Windows),
            "macos" => Some(Self::Macos),
            "linux" => Some(Self::Linux),
            "arm" => Some(Self::Arm),
            _ => None,
        }
    }
}

/// Whether an entry is named like a native library, so its [`HEAD`] is worth reading:
/// `.dll`, `.dylib`, `.jnilib`, `.so` or a versioned `.so.1`. The name may be a path.
pub fn is_library_name(name: &str) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if file.len() > 255 {
        return false;
    }
    let lower = file.to_ascii_lowercase();
    if [".dll", ".dylib", ".jnilib", ".so"]
        .iter()
        .any(|end| lower.ends_with(end) && lower.len() > end.len())
    {
        return true;
    }
    // libfoo.so.1, libfoo.so.1.2.3
    match lower.find(".so.") {
        Some(at) if at > 0 => lower[at + 4..].split('.').all(|part| {
            !part.is_empty() && part.len() <= 6 && part.bytes().all(|b| b.is_ascii_digit())
        }),
        _ => false,
    }
}

/// Whom a library is for, by its first bytes: a Windows PE (`MZ`), a Mach-O (thin in
/// either byte order, or universal), or an ELF by its machine. None: no library header
/// this knows, or too few bytes.
pub fn platform_of(head: &[u8]) -> Option<Platform> {
    if head.starts_with(b"MZ") {
        return Some(Platform::Windows);
    }
    let magic = head.get(..4)?;
    // 32- and 64-bit Mach-O in both byte orders.
    if matches!(
        magic,
        [0xFE, 0xED, 0xFA, 0xCE]
            | [0xFE, 0xED, 0xFA, 0xCF]
            | [0xCE, 0xFA, 0xED, 0xFE]
            | [0xCF, 0xFA, 0xED, 0xFE]
    ) {
        return Some(Platform::Macos);
    }
    // A universal Mach-O starts like a Java class: told apart by the count of its
    // parts where a class has its version (45 and up).
    if magic == [0xCA, 0xFE, 0xBA, 0xBE] {
        let parts = head.get(4..8)?;
        let parts = u32::from_be_bytes([parts[0], parts[1], parts[2], parts[3]]);
        return (1..=8).contains(&parts).then_some(Platform::Macos);
    }
    if magic == [0x7F, b'E', b'L', b'F'] && head.len() >= HEAD {
        let machine = match head[5] {
            1 => u16::from_le_bytes([head[18], head[19]]),
            2 => u16::from_be_bytes([head[18], head[19]]),
            _ => return None,
        };
        // EM_ARM (40) and EM_AARCH64 (183).
        return Some(if matches!(machine, 40 | 183) {
            Platform::Arm
        } else {
            Platform::Linux
        });
    }
    None
}

/// The platforms of the native libraries found in a jar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Natives(BTreeSet<Platform>);

impl Natives {
    /// Notes an entry: its name and its first bytes (as many as there are, up to
    /// [`HEAD`]). An entry not named like a library, or whose bytes are no library,
    /// adds nothing.
    pub fn entry(&mut self, name: &str, head: &[u8]) {
        if is_library_name(name)
            && let Some(platform) = platform_of(head)
        {
            self.0.insert(platform);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has(&self, platform: Platform) -> bool {
        self.0.contains(&platform)
    }

    /// Native libraries, and none for a phone: the mod will not start there.
    pub fn computers_only(&self) -> bool {
        !self.0.is_empty() && !self.0.contains(&Platform::Arm)
    }

    /// The platforms found, as their words, in a fixed order.
    pub fn words(&self) -> Vec<&'static str> {
        self.0.iter().map(|p| p.as_str()).collect()
    }

    /// The platforms of the words a store kept; unknown words are left out.
    pub fn from_words<'a>(words: impl IntoIterator<Item = &'a str>) -> Self {
        Self(words.into_iter().filter_map(Platform::parse).collect())
    }
}

/// The native libraries in a jar and the jars inside it. One that is no archive, or
/// is larger than [`MAX_JAR`], carries none.
pub fn natives<R: Read + Seek>(mut jar: R) -> Natives {
    let mut found = Natives::default();
    match jar.seek(SeekFrom::End(0)) {
        Ok(size) if size <= MAX_JAR => {}
        _ => return found,
    }
    if jar.rewind().is_err() {
        return found;
    }
    let mut budget = Budget {
        libraries: MAX_LIBRARIES,
        jars: MAX_NESTED,
        bytes: MAX_NESTED_TOTAL,
    };
    if let Ok(mut zip) = zip::ZipArchive::new(jar) {
        walk(&mut zip, 0, &mut budget, &mut found);
    }
    found
}

pub fn natives_bytes(jar: &[u8]) -> Natives {
    natives(Cursor::new(jar))
}

struct Budget {
    libraries: usize,
    jars: usize,
    bytes: u64,
}

fn walk<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    depth: usize,
    budget: &mut Budget,
    found: &mut Natives,
) {
    for i in 0..zip.len().min(MAX_ENTRIES) {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Some(name) = entry
            .name()
            .ok()
            .map(|n| n.to_string())
            .filter(|n| n.len() <= MAX_NAME)
        else {
            continue;
        };
        if is_library_name(&name) {
            if budget.libraries == 0 {
                continue;
            }
            budget.libraries -= 1;
            let mut head = Vec::with_capacity(HEAD);
            if (&mut entry)
                .take(HEAD as u64)
                .read_to_end(&mut head)
                .is_ok()
            {
                found.entry(&name, &head);
            }
        } else if name.to_ascii_lowercase().ends_with(".jar") && depth + 1 < MAX_DEPTH {
            let size = entry.size();
            if budget.jars == 0 || size > MAX_NESTED_SIZE || size > budget.bytes {
                continue;
            }
            budget.jars -= 1;
            let mut bytes = Vec::new();
            match (&mut entry).take(size + 1).read_to_end(&mut bytes) {
                Ok(n) if n as u64 <= size => {}
                _ => continue,
            }
            budget.bytes -= bytes.len() as u64;
            drop(entry);
            if let Ok(mut inner) = zip::ZipArchive::new(Cursor::new(bytes)) {
                walk(&mut inner, depth + 1, budget, found);
            }
        }
    }
}
