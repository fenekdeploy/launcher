//! Files out of the launcher's NSIS update package, without running it: a launcher copy
//! that is not the installed one (moved by hand, or portable on another computer) is
//! updated in its own folder, so nothing of the installed one changes (`win::updating`).
//!
//! Only what Tauri's package is read: NSIS 3 with Unicode strings, its data compressed
//! as one solid LZMA stream. The header comes first in that stream, then the files
//! one after another, each behind its length. A file is found by the header's
//! "extract file" entries, whose name must be one asked for, written as it is. Anything
//! else (another layout, a size past the bounds) is refused, and the caller updates no
//! copy then. The package itself is the one the launcher checked against its update key.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// NSIS's first header: flags, then this signature and magic.
const SIGNATURE: [u8; 16] = *b"\xef\xbe\xad\xdeNullsoftInst";
/// NSIS looks for its first header at every 512 bytes of the program.
const ALIGN: u64 = 512;
/// The first header is searched for this far into the program (Tauri's stub is ~50 KB).
const MAX_STUB: u64 = 4 * 1024 * 1024;
/// The first header's flag for a package with no checksum at its end.
const NO_CRC: u32 = 4;
/// The opcode of "extract file" in NSIS 3's script.
const EW_EXTRACTFILE: i32 = 20;
/// Bounds: the script's header, one file, and the whole stream.
const MAX_HEADER: u32 = 8 * 1024 * 1024;
const MAX_FILE: u32 = 512 * 1024 * 1024;
const MAX_STREAM: u64 = 1024 * 1024 * 1024;
/// The LZMA dictionary may use at most this much memory.
const MAX_DICT: usize = 64 * 1024 * 1024;

/// Why files could not be taken out.
#[derive(Debug)]
pub enum Unpack {
    /// Not a package of the layout read here.
    Layout(&'static str),
    /// A file asked for is not in it.
    Missing(String),
    Io(io::Error),
}

impl std::fmt::Display for Unpack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Layout(what) => write!(f, "layout {what}"),
            Self::Missing(name) => write!(f, "missing {name}"),
            Self::Io(e) => write!(f, "io {}", e.kind()),
        }
    }
}

impl From<io::Error> for Unpack {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Where the compressed stream is in the package: its first byte and its end.
fn stream_bounds(package: &mut (impl Read + Seek)) -> Result<(u64, u64), Unpack> {
    let size = package.seek(SeekFrom::End(0))?;
    let mut at = 0u64;
    while at < size.min(MAX_STUB) {
        package.seek(SeekFrom::Start(at))?;
        let mut first = [0u8; 28];
        if package.read_exact(&mut first).is_ok() && first[4..20] == SIGNATURE {
            let word =
                |i: usize| u32::from_le_bytes([first[i], first[i + 1], first[i + 2], first[i + 3]]);
            let (flags, length) = (word(0), u64::from(word(24)));
            let crc = if flags & NO_CRC == 0 { 4 } else { 0 };
            let end = at
                .checked_add(length)
                .and_then(|e| e.checked_sub(crc))
                .filter(|&e| e <= size && e > at + 28 + 5)
                .ok_or(Unpack::Layout("length"))?;
            return Ok((at + 28, end));
        }
        at += ALIGN;
    }
    Err(Unpack::Layout("no first header"))
}

/// The header's "extract file" entries whose name is one of `names`, as written:
/// their place in the data after the header, and the name.
fn entries(header: &[u8], names: &[&str]) -> Result<BTreeMap<u64, String>, Unpack> {
    let word = |at: usize| -> Option<u32> {
        header
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    // flags, then (offset, count) of pages, sections, entries, strings, …
    let (entries_at, count) = (word(4 + 8 * 2), word(8 + 8 * 2));
    let strings_at = word(4 + 8 * 3);
    let (Some(entries_at), Some(count), Some(strings_at)) = (entries_at, count, strings_at) else {
        return Err(Unpack::Layout("header"));
    };
    let string = |offset: i32| -> Option<String> {
        let start =
            (strings_at as usize).checked_add(usize::try_from(offset).ok()?.checked_mul(2)?)?;
        let mut units = Vec::new();
        for pair in header.get(start..)?.as_chunks::<2>().0 {
            let unit = u16::from_le_bytes(*pair);
            if unit == 0 {
                return String::from_utf16(&units).ok();
            }
            // NSIS's codes for variables and language strings: not a plain name.
            if unit < 0x20 || units.len() > 260 {
                return None;
            }
            units.push(unit);
        }
        None
    };
    let mut found = BTreeMap::new();
    for k in 0..count as usize {
        let at = (entries_at as usize)
            .checked_add(k * 28)
            .ok_or(Unpack::Layout("entries"))?;
        let Some(raw) = header.get(at..at + 28) else {
            return Err(Unpack::Layout("entries"));
        };
        let p = |i: usize| {
            i32::from_le_bytes([raw[4 * i], raw[4 * i + 1], raw[4 * i + 2], raw[4 * i + 3]])
        };
        if p(0) != EW_EXTRACTFILE {
            continue;
        }
        let Some(name) = string(p(2)) else { continue };
        if names.contains(&name.as_str()) {
            let offset = u64::try_from(p(3)).map_err(|_| Unpack::Layout("offset"))?;
            // A name written twice must be the same file: two places are refused.
            if found.iter().any(|(o, n)| n == &name && *o != offset) {
                return Err(Unpack::Layout("twice"));
            }
            found.insert(offset, name);
        }
    }
    Ok(found)
}

/// The decompressed stream as it comes: the header, then the files.
struct Sink<'a> {
    names: &'a [&'a str],
    dir: &'a Path,
    total: u64,
    /// The header's length, then the header, while it is read.
    head: Vec<u8>,
    header_len: Option<usize>,
    wanted: BTreeMap<u64, String>,
    /// Where the next file's length is in the data after the header.
    next: u64,
    /// The next file's length, while its four bytes come.
    len: Vec<u8>,
    /// The file being written, its name and the bytes it still takes.
    writing: Option<(fs::File, String, u64)>,
    /// Bytes of a file not asked for, still to pass over.
    skip: u64,
    written: Vec<(String, PathBuf)>,
    /// A name asked for that the header does not extract.
    missing: Option<String>,
}

/// Stops the decompression once every file is out: an error of this word only.
const ALL_OUT: &str = "all files are out";

impl Sink<'_> {
    fn take(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let Some(header_len) = self.header_len else {
                let n = (4 - self.head.len()).min(bytes.len());
                self.head.extend_from_slice(&bytes[..n]);
                bytes = &bytes[n..];
                if self.head.len() == 4 {
                    let len = u32::from_le_bytes([
                        self.head[0],
                        self.head[1],
                        self.head[2],
                        self.head[3],
                    ]);
                    // The high bit marks a separately compressed header: not this layout.
                    if len & 0x8000_0000 != 0 || !(64..=MAX_HEADER).contains(&len) {
                        return Err(io::Error::other("header length"));
                    }
                    self.header_len = Some(len as usize);
                    self.head.clear();
                }
                continue;
            };
            if self.head.len() < header_len {
                let n = (header_len - self.head.len()).min(bytes.len());
                self.head.extend_from_slice(&bytes[..n]);
                bytes = &bytes[n..];
                if self.head.len() == header_len {
                    self.wanted =
                        entries(&self.head, self.names).map_err(|_| io::Error::other("header"))?;
                    let wanted = &self.wanted;
                    if let Some(name) = self
                        .names
                        .iter()
                        .find(|name| !wanted.values().any(|n| n == *name))
                    {
                        self.missing = Some((*name).to_owned());
                        return Err(io::Error::other("missing"));
                    }
                }
                continue;
            }
            if let Some((file, _, left)) = &mut self.writing {
                let n = (*left).min(bytes.len() as u64) as usize;
                file.write_all(&bytes[..n])?;
                *left -= n as u64;
                bytes = &bytes[n..];
                if *left == 0
                    && let Some((file, name, _)) = self.writing.take()
                {
                    file.sync_all()?;
                    let path = self.dir.join(&name);
                    self.written.push((name, path));
                    if self.written.len() == self.names.len() {
                        return Err(io::Error::other(ALL_OUT));
                    }
                }
                continue;
            }
            if self.skip > 0 {
                let n = self.skip.min(bytes.len() as u64) as usize;
                self.skip -= n as u64;
                bytes = &bytes[n..];
                continue;
            }
            // A file's length, four bytes at `next`.
            let n = (4 - self.len.len()).min(bytes.len());
            self.len.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.len.len() < 4 {
                continue;
            }
            let len = u32::from_le_bytes([self.len[0], self.len[1], self.len[2], self.len[3]]);
            self.len.clear();
            // The high bit marks a file compressed on its own: not this layout.
            if len & 0x8000_0000 != 0 || len > MAX_FILE {
                return Err(io::Error::other("file length"));
            }
            let start = self.next;
            self.next = start + 4 + u64::from(len);
            match self.wanted.remove(&start) {
                Some(name) => {
                    // A new file of ours, never one already there.
                    let file = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(self.dir.join(&name))?;
                    if len == 0 {
                        return Err(io::Error::other("empty file"));
                    }
                    self.writing = Some((file, name, u64::from(len)));
                }
                None => self.skip = u64::from(len),
            }
        }
        Ok(())
    }
}

impl Write for Sink<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.total += bytes.len() as u64;
        if self.total > MAX_STREAM {
            return Err(io::Error::other("stream too large"));
        }
        self.take(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Takes `names` out of `package` into `dir`, an empty folder of the caller's: every one
/// of them, each a Windows program, or an error. Files written before an error stay in
/// `dir` for the caller to remove with it.
pub fn extract(
    package: &Path,
    names: &[&str],
    dir: &Path,
) -> Result<Vec<(String, PathBuf)>, Unpack> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut file = fs::File::open(package)?;
    let (start, end) = stream_bounds(&mut file)?;
    file.seek(SeekFrom::Start(start))?;
    let mut input = io::BufReader::new(file.take(end - start));
    let mut sink = Sink {
        names,
        dir,
        total: 0,
        head: Vec::new(),
        header_len: None,
        wanted: BTreeMap::new(),
        next: 0,
        len: Vec::new(),
        writing: None,
        skip: 0,
        written: Vec::new(),
        missing: None,
    };
    let options = lzma_rs::decompress::Options {
        unpacked_size: lzma_rs::decompress::UnpackedSize::UseProvided(None),
        memlimit: Some(MAX_DICT),
        allow_incomplete: false,
    };
    match lzma_rs::lzma_decompress_with_options(&mut input, &mut sink, &options) {
        Ok(()) => {}
        Err(lzma_rs::error::Error::IoError(e)) if e.to_string() == ALL_OUT => {}
        Err(lzma_rs::error::Error::IoError(_)) if sink.missing.is_some() => {
            return Err(Unpack::Missing(sink.missing.unwrap_or_default()));
        }
        Err(lzma_rs::error::Error::IoError(e)) => return Err(Unpack::Io(e)),
        Err(_) => return Err(Unpack::Layout("stream")),
    }
    if sink.written.len() != names.len() {
        let name = names
            .iter()
            .find(|n| !sink.written.iter().any(|(w, _)| w == *n))
            .map_or_else(String::new, |n| (*n).to_owned());
        return Err(Unpack::Missing(name));
    }
    for (_, path) in &sink.written {
        let mut mark = [0u8; 2];
        fs::File::open(path)?.read_exact(&mut mark)?;
        if &mark != b"MZ" {
            return Err(Unpack::Layout("not a program"));
        }
    }
    Ok(sink.written)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Unique empty folders for a test's output.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fenek-nsis-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    /// The header of a script that extracts `files` (name, place in the data) and does
    /// one other thing first.
    fn header(files: &[(&str, u32)]) -> Vec<u8> {
        let mut strings = utf16("");
        let mut entries = Vec::new();
        let mut entry = |op: i32, parms: [i32; 6]| {
            entries.extend(op.to_le_bytes());
            for p in parms {
                entries.extend(p.to_le_bytes());
            }
        };
        // Some other opcode, naming a file it does not extract.
        let other = (strings.len() / 2) as i32;
        strings.extend(utf16("launcher.exe"));
        entry(EW_EXTRACTFILE + 1, [0, other, 0, 0, 0, 0]);
        // A name with a variable in it is never a plain name.
        let variable = (strings.len() / 2) as i32;
        strings.extend([3, 0, 1, 0]);
        strings.extend(utf16("launcher.exe"));
        entry(EW_EXTRACTFILE, [0, variable, 999, 0, 0, 0]);
        for (name, at) in files {
            let offset = (strings.len() / 2) as i32;
            strings.extend(utf16(name));
            entry(EW_EXTRACTFILE, [0, offset, *at as i32, 0, 0, 0]);
        }
        let table = 4 + 8 * 8;
        let mut out = vec![0u8; table];
        let mut put = |at: usize, v: u32| out[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(4 + 8 * 2, table as u32);
        put(8 + 8 * 2, (entries.len() / 28) as u32);
        put(4 + 8 * 3, (table + entries.len()) as u32);
        out.extend(entries);
        out.extend(strings);
        out
    }

    /// A package of `files` (name, contents) behind a small program, as Tauri makes it.
    pub(crate) fn package(dir: &Path, files: &[(&str, &[u8])], crc: bool) -> PathBuf {
        let mut data = Vec::new();
        let mut places = Vec::new();
        for (name, body) in files {
            places.push((*name, data.len() as u32));
            data.extend((body.len() as u32).to_le_bytes());
            data.extend(*body);
        }
        let header = header(&places);
        let mut plain = (header.len() as u32).to_le_bytes().to_vec();
        plain.extend(header);
        plain.extend(data);
        let mut stream = Vec::new();
        let options = lzma_rs::compress::Options {
            unpacked_size: lzma_rs::compress::UnpackedSize::SkipWritingToHeader,
        };
        lzma_rs::lzma_compress_with_options(&mut &plain[..], &mut stream, &options).unwrap();
        let mut out = b"MZ".to_vec();
        out.resize(1024, 0);
        let length = (28 + stream.len() + if crc { 4 } else { 0 }) as u32;
        out.extend(if crc { 0u32 } else { NO_CRC }.to_le_bytes());
        out.extend(SIGNATURE);
        out.extend(1000u32.to_le_bytes());
        out.extend(length.to_le_bytes());
        out.extend(stream);
        if crc {
            out.extend([1, 2, 3, 4]);
        }
        let path = dir.join("package.exe");
        fs::write(&path, out).unwrap();
        path
    }

    #[test]
    fn takes_out_the_files_asked_for_and_nothing_else() {
        for crc in [true, false] {
            let dir = folder(&format!("take-{crc}"));
            let out = dir.join("out");
            fs::create_dir(&out).unwrap();
            let launcher = [b"MZ".as_slice(), &[7u8; 70_000]].concat();
            let package = package(
                &dir,
                &[
                    ("readme.txt", b"other"),
                    ("launcher.exe", &launcher),
                    ("webview.exe", b"MZ webview"),
                    ("launcher-uninstall.exe", b"MZ uninstall"),
                    ("last.exe", b"MZ last"),
                ],
                crc,
            );
            let names = ["launcher.exe", "launcher-uninstall.exe"];
            let written = extract(&package, &names, &out).unwrap();
            assert_eq!(written.len(), 2);
            assert_eq!(fs::read(out.join("launcher.exe")).unwrap(), launcher);
            assert_eq!(
                fs::read(out.join("launcher-uninstall.exe")).unwrap(),
                b"MZ uninstall"
            );
            let mut left: Vec<_> = fs::read_dir(&out)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            left.sort();
            assert_eq!(left, ["launcher-uninstall.exe", "launcher.exe"]);
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn refuses_a_missing_file_a_non_program_and_files_already_there() {
        let dir = folder("refuse");
        let package = package(
            &dir,
            &[("launcher.exe", b"MZ new"), ("notes.exe", b"text")],
            true,
        );
        let out = dir.join("a");
        fs::create_dir(&out).unwrap();
        assert!(matches!(
            extract(&package, &["launcher.exe", "launcher-uninstall.exe"], &out),
            Err(Unpack::Missing(name)) if name == "launcher-uninstall.exe"
        ));
        let out = dir.join("b");
        fs::create_dir(&out).unwrap();
        assert!(matches!(
            extract(&package, &["notes.exe"], &out),
            Err(Unpack::Layout("not a program"))
        ));
        let out = dir.join("c");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("launcher.exe"), b"MZ old").unwrap();
        assert!(matches!(
            extract(&package, &["launcher.exe"], &out),
            Err(Unpack::Io(_))
        ));
        assert_eq!(fs::read(out.join("launcher.exe")).unwrap(), b"MZ old");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn refuses_what_is_not_such_a_package() {
        let dir = folder("junk");
        let out = dir.join("out");
        fs::create_dir(&out).unwrap();
        let junk = dir.join("junk.exe");
        fs::write(&junk, [b"MZ".as_slice(), &[0u8; 5000]].concat()).unwrap();
        assert!(matches!(
            extract(&junk, &["launcher.exe"], &out),
            Err(Unpack::Layout("no first header"))
        ));
        // A first header whose length runs past the file.
        let package = package(&dir, &[("launcher.exe", b"MZ new")], true);
        let mut bytes = fs::read(&package).unwrap();
        bytes.truncate(bytes.len() - 10);
        fs::write(&package, &bytes).unwrap();
        assert!(matches!(
            extract(&package, &["launcher.exe"], &out),
            Err(Unpack::Layout("length"))
        ));
        // A broken stream.
        let package = package_with_junk_stream(&dir);
        assert!(extract(&package, &["launcher.exe"], &out).is_err());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    fn package_with_junk_stream(dir: &Path) -> PathBuf {
        let path = package(dir, &[("launcher.exe", b"MZ new")], false);
        let mut bytes = fs::read(&path).unwrap();
        let start = 1024 + 28 + 5;
        for b in &mut bytes[start..] {
            *b ^= 0x5a;
        }
        fs::write(&path, bytes).unwrap();
        path
    }

    /// The real package, when one is at hand: `FENEK_NSIS_PACKAGE=<…-update.exe>`.
    #[test]
    #[ignore]
    fn takes_the_launcher_out_of_a_real_package() {
        let Ok(package) = std::env::var("FENEK_NSIS_PACKAGE") else {
            return;
        };
        let out = folder("real");
        let written = extract(
            Path::new(&package),
            &["launcher.exe", "launcher-uninstall.exe"],
            &out,
        )
        .unwrap();
        for (name, path) in written {
            assert!(fs::metadata(path).unwrap().len() > 1024 * 1024, "{name}");
        }
        let _ = fs::remove_dir_all(out);
    }
}
