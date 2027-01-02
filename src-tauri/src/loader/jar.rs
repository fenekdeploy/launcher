//! Reads the game's jar and writes one as Java's `ZipOutputStream` does, for the
//! installers' steps that the launcher does itself.

use std::collections::HashSet;
use std::io::Read as _;
use std::path::Path;

use super::deflate::Deflater;

pub(super) const MAX_ENTRY: usize = 64 * 1024 * 1024;
/// The jar holds its counts in 16 bits and its places in 32.
const MAX_ENTRIES: usize = u16::MAX as usize - 1;
const MAX_JAR: usize = 1024 * 1024 * 1024;

pub(super) type Made<T> = Result<T, &'static str>;

pub(super) const GAME: &str = "the game file can't be read";
const WRITE: &str = "the changed game can't be written";
const TOO_BIG: &str = "the changed game is too large";

/// A path inside a jar as the loaders write it.
pub(super) fn sound_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && name
            .bytes()
            .all(|b| (0x20..0x7f).contains(&b) && b != b'\\')
        && !name.split('/').any(|part| part == "..")
}

/// The entries as they lie in the file, or as the list at its end names them.
pub(super) fn order<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    listed: bool,
) -> Option<Vec<usize>> {
    let mut places = (0..archive.len())
        .map(|i| Some((archive.by_index_raw(i).ok()?.header_start(), i)))
        .collect::<Option<Vec<_>>>()?;
    if !listed {
        places.sort_unstable();
    }
    Some(places.into_iter().map(|(_, index)| index).collect())
}

pub(super) fn read(entry: &mut impl std::io::Read) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    entry
        .take(MAX_ENTRY as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_ENTRY).then_some(bytes)
}

pub(super) fn is_signature(name: &str) -> bool {
    name.strip_prefix("META-INF/").is_some_and(|rest| {
        [".SF", ".RSA", ".DSA", ".EC"]
            .iter()
            .any(|end| rest.ends_with(end))
    })
}

/// The manifest without the hashes of its signature, as Java writes it again. `None` when
/// a section holds more than a hash: that is left to the loader's own tool.
pub(super) fn without_signatures(manifest: Vec<u8>) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(&manifest).ok()?;
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match line.strip_prefix(' ') {
            Some(more) => lines.last_mut()?.push_str(more),
            None => lines.push(line.to_owned()),
        }
    }
    let mut sections = lines.split(String::is_empty);
    let main = sections.next()?;
    let mut signed = false;
    for section in sections.filter(|s| !s.is_empty()) {
        for line in &section[1..] {
            let (key, _) = line.split_once(':')?;
            if !key.to_ascii_lowercase().ends_with("-digest") {
                return None;
            }
            signed = true;
        }
    }
    if !signed {
        return Some(manifest);
    }
    let mut out = String::new();
    // The version comes first; a line that Java would fold is not one it writes for a game.
    if !main.first()?.starts_with("Manifest-Version: ") {
        return None;
    }
    for line in main {
        if line.len() > 70 {
            return None;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    Some(out.into_bytes())
}

/// A zip entry's time, in the two 16-bit fields the format keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DosTime {
    time: u16,
    date: u16,
    /// A time before 1980, which only an added field can hold (seconds since 1970).
    before: Option<i32>,
}

impl DosTime {
    /// The time both loaders give the files they write: 1989-11-26 00:00 UTC.
    pub(super) const FORGE: Self = Self {
        time: 0,
        date: 0x137a,
        before: None,
    };
    /// The time one version of Forge's tool gives its files: eight hours later.
    pub(super) const FORGE_1_0_6: Self = Self {
        time: 8 << 11,
        ..Self::FORGE
    };
    /// The time Forge's oldest tool gives its files: the start of 1970.
    pub(super) const EPOCH: Self = Self {
        time: 0,
        date: 0x0021,
        before: Some(0),
    };
    /// The folders' time: some hours after 1970 began.
    pub(super) const FOLDER: Self = Self {
        time: 0,
        date: 0x0021,
        before: Some(0x386d_4380 / 1000),
    };

    /// The same moment as [`Self::FORGE`] on this computer's clock: NeoForge's newer tool
    /// writes the files it adds this way.
    pub(super) fn of_new_files() -> Option<Self> {
        use chrono::{Datelike as _, Timelike as _};
        let local = chrono::DateTime::from_timestamp(628_041_600, 0)?.with_timezone(&chrono::Local);
        let date =
            ((local.year() - 1980) as u16) << 9 | (local.month() as u16) << 5 | local.day() as u16;
        let time = (local.hour() as u16) << 11
            | (local.minute() as u16) << 5
            | (local.second() as u16) >> 1;
        Some(Self {
            time,
            date,
            before: None,
        })
    }

    pub(super) fn of<R: std::io::Read>(entry: &zip::read::ZipFile<'_, R>) -> Made<Self> {
        let at = entry.last_modified().ok_or(GAME)?;
        Ok(Self {
            time: at.timepart(),
            date: at.datepart(),
            before: None,
        })
    }
}

/// A file packed for a jar.
pub(super) struct Packed {
    crc: u32,
    size: u32,
    pub(super) bytes: Vec<u8>,
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

/// A jar as Java's `ZipOutputStream` writes one.
pub(super) struct Jar {
    out: Vec<u8>,
    list: Vec<u8>,
    count: usize,
    store: bool,
    deflater: Deflater,
}

impl Jar {
    pub(super) fn new(store: bool) -> Self {
        Self {
            out: Vec::with_capacity(32 * 1024 * 1024),
            list: Vec::new(),
            count: 0,
            store,
            deflater: Deflater::default(),
        }
    }

    pub(super) fn add(&mut self, name: &str, data: &[u8], time: DosTime) -> Made<()> {
        if self.store {
            self.add_stored(name, data, time)
        } else {
            let packed = self.packed(data);
            self.add_packed(name, &packed, time)
        }
    }

    pub(super) fn add_stored(&mut self, name: &str, data: &[u8], time: DosTime) -> Made<()> {
        self.entry(name, [crc(data), data.len() as u32], data, false, time)
    }

    /// Whether so many more entries and bytes fit.
    pub(super) fn room(&self, entries: usize, bytes: usize) -> Made<()> {
        if self.count + entries > MAX_ENTRIES || self.out.len() + bytes > MAX_JAR {
            return Err(TOO_BIG);
        }
        Ok(())
    }

    /// Packs a file that is added later.
    pub(super) fn packed(&mut self, data: &[u8]) -> Packed {
        Packed {
            crc: crc(data),
            size: data.len() as u32,
            bytes: self.deflater.pack(data),
        }
    }

    pub(super) fn add_packed(&mut self, name: &str, file: &Packed, time: DosTime) -> Made<()> {
        self.entry(name, [file.crc, file.size], &file.bytes, true, time)
    }

    /// The renaming tool writes every folder on the way to a file before its first file.
    pub(super) fn add_folders(&mut self, name: &str, folders: &mut HashSet<String>) -> Made<()> {
        for (slash, _) in name.match_indices('/') {
            let folder = &name[..=slash];
            if !folders.contains(folder) {
                self.add(folder, &[], DosTime::FOLDER)?;
                folders.insert(folder.to_owned());
            }
        }
        Ok(())
    }

    /// NeoForge's newer tool writes the folder a file is in before its first file.
    pub(super) fn add_folder(&mut self, name: &str, folders: &mut HashSet<String>) -> Made<()> {
        if let Some(slash) = name.rfind('/') {
            let folder = &name[..=slash];
            if !folders.contains(folder) {
                self.add(folder, &[], DosTime::FOLDER)?;
                folders.insert(folder.to_owned());
            }
        }
        Ok(())
    }

    pub(super) fn add_with_folder(
        &mut self,
        name: &str,
        data: &[u8],
        time: DosTime,
        folders: &mut HashSet<String>,
    ) -> Made<()> {
        self.add_folder(name, folders)?;
        self.add(name, data, time)
    }

    fn entry(
        &mut self,
        name: &str,
        [crc, size]: [u32; 2],
        packed: &[u8],
        deflated: bool,
        time: DosTime,
    ) -> Made<()> {
        let place = self.out.len();
        if name.len() > usize::from(u16::MAX) {
            return Err(TOO_BIG);
        }
        self.room(1, packed.len() + name.len() + 256)?;
        let sizes = [crc, packed.len() as u32, size];
        // Names are UTF-8; a packed entry's sizes follow it.
        let (version, flags, method) = if deflated {
            (20_u16, 0x0808_u16, 8_u16)
        } else {
            (10, 0x0800, 0)
        };
        let mut extra = Vec::new();
        if let Some(seconds) = time.before {
            extra.extend_from_slice(b"UT\x05\x00\x01");
            extra.extend_from_slice(&seconds.to_le_bytes());
        }
        let mut head = Vec::with_capacity(26);
        for field in [version, flags, method, time.time, time.date] {
            head.extend_from_slice(&field.to_le_bytes());
        }
        let lengths = [name.len() as u16, extra.len() as u16];

        self.out.extend_from_slice(b"PK\x03\x04");
        self.out.extend_from_slice(&head);
        for size in sizes {
            let size = if deflated { 0 } else { size };
            self.out.extend_from_slice(&size.to_le_bytes());
        }
        for length in lengths {
            self.out.extend_from_slice(&length.to_le_bytes());
        }
        self.out.extend_from_slice(name.as_bytes());
        self.out.extend_from_slice(&extra);
        self.out.extend_from_slice(packed);
        if deflated {
            self.out.extend_from_slice(b"PK\x07\x08");
            for size in sizes {
                self.out.extend_from_slice(&size.to_le_bytes());
            }
        }

        self.list.extend_from_slice(b"PK\x01\x02");
        self.list.extend_from_slice(&version.to_le_bytes());
        self.list.extend_from_slice(&head);
        for size in sizes {
            self.list.extend_from_slice(&size.to_le_bytes());
        }
        for length in lengths {
            self.list.extend_from_slice(&length.to_le_bytes());
        }
        // No comment, the first disk, no attributes.
        self.list.extend_from_slice(&[0; 10]);
        self.list.extend_from_slice(&(place as u32).to_le_bytes());
        self.list.extend_from_slice(name.as_bytes());
        self.list.extend_from_slice(&extra);
        self.count += 1;
        Ok(())
    }

    pub(super) fn finish(mut self) -> Made<Vec<u8>> {
        let place = self.out.len();
        if place + self.list.len() > MAX_JAR {
            return Err(TOO_BIG);
        }
        self.out.extend_from_slice(&self.list);
        self.out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        for _ in 0..2 {
            self.out
                .extend_from_slice(&(self.count as u16).to_le_bytes());
        }
        self.out
            .extend_from_slice(&(self.list.len() as u32).to_le_bytes());
        self.out.extend_from_slice(&(place as u32).to_le_bytes());
        self.out.extend_from_slice(&[0; 2]);
        Ok(self.out)
    }
}

/// Puts the jar in place at once, never half written.
pub(super) fn put(output: &Path, jar: &[u8]) -> Made<()> {
    // Another installation with this loader has the file already, and a game may run on it.
    let there = std::fs::metadata(output).is_ok_and(|m| m.len() == jar.len() as u64);
    if there && std::fs::read(output).is_ok_and(|bytes| bytes == jar) {
        return Ok(());
    }
    let folder = output.parent().ok_or(WRITE)?;
    std::fs::create_dir_all(folder).map_err(|_| WRITE)?;
    crate::storage::atomic::write(output, jar).map_err(|_| WRITE)
}
