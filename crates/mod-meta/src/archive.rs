//! Opening a jar or zip only when its directory reads one way: the end
//! record, the directory it points at and the entries the zip reader lists
//! must agree, as other readers (Java's among them) may read the file by
//! another of these.

use std::io::{Read, Seek, SeekFrom};

/// An end-of-directory record found in an archive's tail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    /// The entries and directory bytes it states (from its ZIP64 record when
    /// a locator stands before it; `u64::MAX` when that record is unreadable or states
    /// other numbers than this one).
    pub count: u64,
    pub size: u64,
    /// Its comment reaches the file's last byte.
    pub last: bool,
    /// Where its directory ends in the file: right before the record, or
    /// before its ZIP64 record when that record lies right before the
    /// locator. `None` when it can't be told.
    pub directory_end: Option<u64>,
}

/// Every end record in the tail the zip reader looks through (a record, the
/// longest comment, a ZIP64 record's locator and more), in file order; the
/// file is left at its start.
pub fn ends<R: Read + Seek>(file: &mut R) -> std::io::Result<Vec<End>> {
    const TAIL: u64 = 22 + 65_536 + 36 + 20;
    let len = file.seek(SeekFrom::End(0))?;
    let start = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start))?;
    let mut tail = Vec::new();
    file.take(TAIL).read_to_end(&mut tail)?;
    file.seek(SeekFrom::Start(0))?;
    let mut out = Vec::new();
    for at in (0..tail.len().saturating_sub(3)).filter(|&i| &tail[i..i + 4] == b"PK\x05\x06") {
        let end = &tail[at..];
        if end.len() < 22 {
            continue;
        }
        let u16_at = |i: usize| u64::from(u16::from_le_bytes([end[i], end[i + 1]]));
        let u32_at = |i: usize| {
            u64::from(u32::from_le_bytes([
                end[i],
                end[i + 1],
                end[i + 2],
                end[i + 3],
            ]))
        };
        let (mut count, mut size) = (u16_at(10), u32_at(12));
        let comment = u16_at(20);
        let record_at = start + at as u64;
        let last = at as u64 + 22 + comment == tail.len() as u64;
        let mut directory_end = Some(record_at);
        // ZIP64: the real numbers are in the record the locator before it
        // names, read whenever there is a locator, since the zip reader
        // follows it then. The locator is read from the file, as the reader
        // does, even before the tail.
        let mut locator = [0u8; 20];
        let located = record_at >= 20 && {
            file.seek(SeekFrom::Start(record_at - 20))?;
            let read = file.read_exact(&mut locator);
            file.seek(SeekFrom::Start(0))?;
            read.is_ok() && &locator[..4] == b"PK\x06\x07"
        };
        if located {
            let mut place = [0u8; 8];
            place.copy_from_slice(&locator[8..16]);
            let record = u64::from_le_bytes(place);
            let mut zip64 = [0u8; 56];
            file.seek(SeekFrom::Start(record))?;
            let read = file.read_exact(&mut zip64);
            file.seek(SeekFrom::Start(0))?;
            // Only the plain record ending at the locator: the reader passes
            // over any other and looks on, so its numbers say nothing.
            let plain = zip64[4..12] == 44u64.to_le_bytes()
                && record.checked_add(56) == Some(record_at - 20);
            if read.is_err() || &zip64[..4] != b"PK\x06\x06" || !plain {
                (count, size) = (u64::MAX, u64::MAX);
                directory_end = None;
            } else {
                let u64_at = |i: usize| {
                    let mut v = [0u8; 8];
                    v.copy_from_slice(&zip64[i..i + 8]);
                    u64::from_le_bytes(v)
                };
                // Each short field says "see ZIP64" or the same number as the record:
                // where one says another, readers differ on which of the two to follow.
                let agrees =
                    |small: u64, full: u64, saturated: u64| small == saturated || small == full;
                let (all, bytes, offset) = (u64_at(32), u64_at(40), u64_at(48));
                if agrees(count, all, 0xFFFF)
                    && agrees(size, bytes, 0xFFFF_FFFF)
                    && agrees(u32_at(16), offset, 0xFFFF_FFFF)
                {
                    (count, size) = (all, bytes);
                    directory_end = Some(record);
                } else {
                    (count, size) = (u64::MAX, u64::MAX);
                    directory_end = None;
                }
            }
        } else if count == 0xFFFF || size == 0xFFFF_FFFF {
            // "See ZIP64" with no locator: what the reader then loads is not known.
            (count, size) = (u64::MAX, u64::MAX);
            directory_end = None;
        }
        out.push(End {
            count,
            size,
            last,
            directory_end,
        });
    }
    Ok(out)
}

/// Where the directory starts and how many entries it holds, when the file
/// can be read one way only: the last end record in the file is the one whose comment reaches the
/// file's end, no other record does, the headers of its directory fill
/// its stated size exactly, as many as it states, and none of them shows its
/// entry under another name here than in Java ([`misnamed`]) or gives its numbers in
/// two ZIP64 fields, of which readers take different ones. `None` otherwise. The file is left at its start.
pub fn listed<R: Read + Seek>(file: &mut R, ends: &[End]) -> std::io::Result<Option<(u64, u64)>> {
    let [.., end] = ends else {
        return Ok(None);
    };
    if !end.last || ends.iter().filter(|e| e.last).count() != 1 {
        return Ok(None);
    }
    let Some(stop) = end.directory_end else {
        return Ok(None);
    };
    let Some(begin) = stop.checked_sub(end.size) else {
        return Ok(None);
    };
    // A header is at least 46 bytes, so no more can fit.
    if end.count > end.size / 46 {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(begin))?;
    let mut reader = std::io::BufReader::new(&mut *file).take(end.size);
    let mut found = 0u64;
    let mut at = 0u64;
    let mut header = [0u8; 46];
    let (mut name, mut extra) = (Vec::new(), Vec::new());
    let whole = loop {
        if at == end.size {
            break true;
        }
        if reader.read_exact(&mut header).is_err() || &header[..4] != b"PK\x01\x02" {
            break false;
        }
        let u16_at = |i: usize| u64::from(u16::from_le_bytes([header[i], header[i + 1]]));
        let (named, fields, comment) = (u16_at(28), u16_at(30), u16_at(32));
        name.clear();
        extra.clear();
        if (&mut reader).take(named).read_to_end(&mut name)? as u64 != named
            || (&mut reader).take(fields).read_to_end(&mut extra)? as u64 != fields
            || std::io::copy(&mut (&mut reader).take(comment), &mut std::io::sink())? != comment
            || misnamed(&header, &name, &extra)
            || wide_fields(&extra).nth(1).is_some()
        {
            break false;
        }
        at += 46 + named + fields + comment;
        found += 1;
        if found > end.count {
            break false;
        }
    };
    drop(reader);
    file.seek(SeekFrom::Start(0))?;
    Ok((whole && found == end.count).then_some((begin, found)))
}

/// The name the zip reader lists an entry under, from its header in the
/// directory: a Unicode Path field ("up") gives it one that Java passes
/// over. The reader itself is asked, on an archive of this entry alone, as
/// fields can be laid out to mislead. `None` when it takes no such header.
fn shown_name(header: &[u8; 46], name: &[u8], extra: &[u8]) -> Option<Vec<u8>> {
    // No field gives a name without these two bytes.
    if !extra.windows(2).any(|two| two == b"up") {
        return Some(name.to_vec());
    }
    let mut header = *header;
    // No comment, on the first disk; its place, unless a field states it.
    header[32..36].fill(0);
    if header[42..46] != [0xFF; 4] {
        header[42..46].fill(0);
    }
    let zip = alone(&header, name, extra, &[])?;
    zip.file_names_raw().next().map(<[u8]>::to_vec)
}

/// Whether the zip reader would list an entry under a name that leads
/// Java to another one. A name that is no UTF-8 (older packers write it in the
/// system's own letters and the real one in the field) leads Java nowhere.
fn misnamed(header: &[u8; 46], name: &[u8], extra: &[u8]) -> bool {
    shown_name(header, name, extra)
        .is_none_or(|shown| shown != name && std::str::from_utf8(name).is_ok())
}

/// The zip reader's view of an archive that holds one entry alone: its header
/// in the directory, name, fields and packed bytes.
fn alone(
    header: &[u8; 46],
    name: &[u8],
    extra: &[u8],
    packed: &[u8],
) -> Option<zip::ZipArchive<std::io::Cursor<Vec<u8>>>> {
    let mut one = b"PK\x03\x04".to_vec();
    one.extend(&header[6..30]);
    one.extend([0u8; 2]);
    one.extend(name);
    one.extend(packed);
    let begin = u32::try_from(one.len()).ok()?;
    one.extend(header);
    one.extend(name);
    one.extend(extra);
    let size = u32::try_from(one.len()).ok()? - begin;
    one.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    one.extend(size.to_le_bytes());
    one.extend(begin.to_le_bytes());
    one.extend([0u8; 2]);
    zip::ZipArchive::new(std::io::Cursor::new(one)).ok()
}

/// Opens an archive whose end records were read: refused unless [`listed`]
/// finds one reading and the zip reader took that directory and lists
/// exactly its entries. Two entries under one name show as one, so a name
/// may repeat only where [`repeats`] finds that it makes no difference.
pub fn open_read<R: Read + Seek>(mut file: R, ends: &[End]) -> std::io::Result<zip::ZipArchive<R>> {
    let bad = |why: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_owned());
    let Some((begin, count)) = listed(&mut file, ends)? else {
        return Err(bad("archive directory does not match its end record"));
    };
    let read = |file: R| {
        zip::ZipArchive::new(file)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    };
    let mut zip = read(file)?;
    let mut spare = 0;
    if zip.has_duplicate_names() {
        let (base, size) = (zip.offset(), ends.last().map_or(0, |end| end.size));
        let mut file = zip.into_inner();
        spare = repeats(&mut file, base, begin, size)?
            .ok_or_else(|| bad("archive holds other files under one name"))?;
        file.seek(SeekFrom::Start(0))?;
        zip = read(file)?;
    }
    if zip.central_directory_start() != begin || zip.len() as u64 + spare != count {
        return Err(bad("archive lists other entries than its directory holds"));
    }
    Ok(zip)
}

/// The most bytes [`repeats`] reads of one entry, and of all of them.
const MAX_REPEAT: u64 = 32 << 20;
const MAX_REPEATS: u64 = 256 << 20;
/// What finding and reading an entry costs at the least, however few bytes it has.
const LEAST_REPEAT: u64 = 4 << 10;
/// The largest of the lists in [`LISTS`].
const MAX_LIST: u64 = 4 << 20;
/// The most bytes of such lists unpacked in one archive.
const MAX_LISTS: u64 = 32 << 20;
/// Lists that old Forge build tools add a second time, not always the same:
/// notes for Forge about the jar's own classes, never code or a mod's
/// description.
const LISTS: [&[u8]; 2] = [
    b"META-INF/fml_cache_annotation.json",
    b"META-INF/fml_cache_class_versions.json",
];

/// A file header of the directory, as far as reading its entry goes.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Row {
    flags: u16,
    method: u16,
    crc: u32,
    packed: u32,
    size: u32,
}

/// How many entries repeat the name of an earlier one, when it makes no
/// difference which of them a reader takes: build tools add the same folder,
/// license or class twice. Each repeat holds the same bytes, packed the same
/// way, or is one of [`LISTS`] and JSON in every copy. `None` otherwise.
fn repeats<R: Read + Seek>(
    file: &mut R,
    base: u64,
    begin: u64,
    size: u64,
) -> std::io::Result<Option<u64>> {
    use std::collections::HashMap;
    use std::collections::hash_map::Entry;

    file.seek(SeekFrom::Start(begin))?;
    let mut reader = std::io::BufReader::new(&mut *file).take(size);
    let mut first: HashMap<Vec<u8>, (Row, u32)> = HashMap::new();
    let mut pairs = Vec::new();
    let mut at = 0u64;
    let mut header = [0u8; 46];
    while at < size {
        reader.read_exact(&mut header)?;
        let u16_at = |i: usize| u16::from_le_bytes([header[i], header[i + 1]]);
        let u32_at =
            |i: usize| u32::from_le_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]);
        let mut name = vec![0u8; usize::from(u16_at(28))];
        reader.read_exact(&mut name)?;
        let mut extra = vec![0u8; usize::from(u16_at(30))];
        reader.read_exact(&mut extra)?;
        // Under another name for the zip reader, the count of names would say
        // nothing.
        if shown_name(&header, &name, &extra).as_ref() != Some(&name) {
            return Ok(None);
        }
        let comment = u64::from(u16_at(32));
        std::io::copy(&mut (&mut reader).take(comment), &mut std::io::sink())?;
        at += 46 + (name.len() + extra.len()) as u64 + comment;
        let row = Row {
            flags: u16_at(8),
            method: u16_at(10),
            crc: u32_at(16),
            packed: u32_at(20),
            size: u32_at(24),
        };
        let offset = u32_at(42);
        match first.entry(name) {
            Entry::Vacant(place) => {
                place.insert((row, offset));
            }
            Entry::Occupied(place) => {
                let list = LISTS.contains(&place.key().as_slice());
                pairs.push((list, *place.get(), (row, offset)));
            }
        }
    }
    drop(reader);
    let mut left = MAX_REPEATS;
    let mut lists_left = MAX_LISTS;
    // Entries already found to be JSON, by header and place: a name repeated many
    // times is each time held against its first entry.
    let mut json = std::collections::HashSet::new();
    for (list, a, b) in &pairs {
        // Its size or place is only in a ZIP64 field.
        if [a, b]
            .iter()
            .any(|(row, offset)| [row.packed, row.size, *offset].contains(&u32::MAX))
        {
            return Ok(None);
        }
        if a == b {
            continue;
        }
        if a.0 != b.0 && !list {
            return Ok(None);
        }
        let mut copies = Vec::new();
        for (row, offset) in [a, b] {
            let packed = u64::from(row.packed);
            let cost = packed.max(LEAST_REPEAT);
            if packed > MAX_REPEAT || cost > left {
                return Ok(None);
            }
            left -= cost;
            let Some(bytes) = packed_bytes(file, base, *offset, row.packed)? else {
                return Ok(None);
            };
            copies.push((row, bytes));
        }
        if a.0 == b.0 && copies[0].1 == copies[1].1 {
            continue;
        }
        if !list {
            return Ok(None);
        }
        for (entry, (row, bytes)) in [a, b].into_iter().zip(&copies) {
            if json.contains(entry) {
                continue;
            }
            let size = u64::from(row.size);
            if size > lists_left || !is_json(row, bytes) {
                return Ok(None);
            }
            lists_left -= size;
            json.insert(*entry);
        }
    }
    Ok(Some(pairs.len() as u64))
}

/// An entry's bytes as they lie in the file; `None` where its header is not
/// one.
fn packed_bytes<R: Read + Seek>(
    file: &mut R,
    base: u64,
    offset: u32,
    packed: u32,
) -> std::io::Result<Option<Vec<u8>>> {
    file.seek(SeekFrom::Start(base + u64::from(offset)))?;
    let mut local = [0u8; 30];
    if file.read_exact(&mut local).is_err() || &local[..4] != b"PK\x03\x04" {
        return Ok(None);
    }
    let skip = i64::from(u16::from_le_bytes([local[26], local[27]]))
        + i64::from(u16::from_le_bytes([local[28], local[29]]));
    file.seek(SeekFrom::Current(skip))?;
    let mut bytes = Vec::new();
    file.take(u64::from(packed)).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 == u64::from(packed)).then_some(bytes))
}

/// Whether an entry's bytes unpack to JSON: read by the zip reader from an
/// archive that holds this entry alone.
fn is_json(row: &Row, packed: &[u8]) -> bool {
    if u64::from(row.size) > MAX_LIST {
        return false;
    }
    let mut header = [0u8; 46];
    header[..4].copy_from_slice(b"PK\x01\x02");
    header[4] = 20;
    header[6] = 20;
    // Its sizes stand in the header here, never after the data.
    header[8..10].copy_from_slice(&(row.flags & !8).to_le_bytes());
    header[10..12].copy_from_slice(&row.method.to_le_bytes());
    for (at, n) in [(16, row.crc), (20, row.packed), (24, row.size)] {
        header[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    header[28] = 1;
    let Some(mut zip) = alone(&header, b"a", &[], packed) else {
        return false;
    };
    let Ok(entry) = zip.by_index(0) else {
        return false;
    };
    let mut text = Vec::new();
    entry.take(MAX_LIST + 1).read_to_end(&mut text).is_ok()
        && text.len() as u64 == u64::from(row.size)
        && serde_json::from_slice::<serde::de::IgnoredAny>(&text).is_ok()
}

/// Opens an archive for a check of what is in it: the way [`open_read`] does, and
/// refused too unless it reads [`in_order`].
pub fn open_checked<R: Read + Seek>(mut file: R) -> std::io::Result<zip::ZipArchive<R>> {
    let other = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "archive holds other entries than its directory lists",
        )
    };
    let ends = ends(&mut file)?;
    if !in_order(&mut file, &ends)? {
        return Err(other());
    }
    let from_first = starts_with(&mut file, ENTRY)?;
    let zip = open_read(file, &ends)?;
    // Its entries lie further on than their stated places: another archive stands
    // before it, and a reader that goes from the first byte reads that one.
    if from_first && zip.offset() != 0 {
        return Err(other());
    }
    Ok(zip)
}

/// Opens an archive the way [`open_read`] does.
pub fn open<R: Read + Seek>(mut file: R) -> std::io::Result<zip::ZipArchive<R>> {
    let ends = ends(&mut file)?;
    open_read(file, &ends)
}

/// Quilt keeps its own packed folders under these first bytes and reads a mod
/// that begins with them that way, whatever archive follows.
const QUILT_OWN: &[u8] = b"quiltmczip";
/// The first bytes of an entry's own header.
const ENTRY: &[u8] = b"PK\x03\x04";

/// Whether the file begins with `bytes`; it is left at its start.
fn starts_with<R: Read + Seek>(file: &mut R, bytes: &[u8]) -> std::io::Result<bool> {
    file.seek(SeekFrom::Start(0))?;
    let mut first = Vec::new();
    (&mut *file)
        .take(bytes.len() as u64)
        .read_to_end(&mut first)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(first == bytes)
}

/// Whether a reader that goes through the archive from its first byte, as Quilt
/// does with every mod, finds only what the directory lists: each entry under the
/// same name and packed the same way, and no other entry between or after them.
/// Reads the whole file, so it is for the checks, not for every open; an
/// archive [`open_read`] takes. The file is left at its start.
fn in_order<R: Read + Seek>(file: &mut R, ends: &[End]) -> std::io::Result<bool> {
    let answer = goes_in_order(file, ends);
    file.seek(SeekFrom::Start(0))?;
    answer
}

/// Where the data of the entries begins, by what tells where the next one is.
#[derive(Default)]
struct Starts {
    /// Every entry's header.
    headers: std::collections::HashSet<u64>,
    /// The data of entries whose sizes stand after it.
    open: std::collections::HashSet<u64>,
    /// The places right after the data of the others.
    after: std::collections::HashSet<u64>,
}

fn goes_in_order<R: Read + Seek>(file: &mut R, ends: &[End]) -> std::io::Result<bool> {
    let Some((begin, _)) = listed(file, ends)? else {
        return Ok(false);
    };
    let size = ends.last().map_or(0, |end| end.size);
    if starts_with(file, QUILT_OWN)? {
        return Ok(false);
    }
    // Only such a file is read from its first byte.
    if !starts_with(file, ENTRY)? {
        return Ok(true);
    }
    let Some(starts) = starts(file, begin, size)? else {
        return Ok(false);
    };
    if !starts.headers.contains(&0) {
        return Ok(false);
    }
    unlisted(file, &starts).map(|found| !found)
}

/// The entries of the directory at `begin`; `None` when one says other things of
/// itself in its own header, its place cannot be told, or its header lies over the one
/// before.
fn starts<R: Read + Seek>(file: &mut R, begin: u64, size: u64) -> std::io::Result<Option<Starts>> {
    file.seek(SeekFrom::Start(begin))?;
    let mut reader = std::io::BufReader::new(&mut *file).take(size);
    let mut entries = Vec::new();
    let mut header = [0u8; 46];
    let mut at = 0u64;
    while at < size {
        reader.read_exact(&mut header)?;
        let u16_at = |i: usize| u16::from_le_bytes([header[i], header[i + 1]]);
        let mut name = vec![0u8; usize::from(u16_at(28))];
        reader.read_exact(&mut name)?;
        let mut extra = vec![0u8; usize::from(u16_at(30))];
        reader.read_exact(&mut extra)?;
        let comment = u64::from(u16_at(32));
        std::io::copy(&mut (&mut reader).take(comment), &mut std::io::sink())?;
        at += 46 + (name.len() + extra.len()) as u64 + comment;
        let Some([full, _, place]) =
            wide([&header[24..28], &header[20..24], &header[42..46]], &extra)
        else {
            return Ok(None);
        };
        entries.push((place, u16_at(10), full, name));
    }
    drop(reader);
    entries.sort_by_key(|entry| entry.0);
    let mut starts = Starts::default();
    let mut reader = std::io::BufReader::new(&mut *file);
    let mut free = 0;
    for (place, method, full, name) in entries {
        reader.seek(SeekFrom::Start(place))?;
        let mut local = [0u8; 30];
        // Data that no reader finds: reading the entry says so.
        if reader.read_exact(&mut local).is_err() || &local[..4] != b"PK\x03\x04" {
            continue;
        }
        let u16_at = |i: usize| u16::from_le_bytes([local[i], local[i + 1]]);
        let mut own = vec![0u8; usize::from(u16_at(26))];
        let mut extra = vec![0u8; usize::from(u16_at(28))];
        if reader.read_exact(&mut own).is_err() || reader.read_exact(&mut extra).is_err() {
            continue;
        }
        if own != name || u16_at(8) != method {
            return Ok(None);
        }
        // Each would else be read again and again, 64 KB of fields at a time.
        if place < free {
            return Ok(None);
        }
        starts.headers.insert(place);
        let data = place + 30 + (own.len() + extra.len()) as u64;
        free = data;
        if u16_at(6) & 8 != 0 {
            starts.open.insert(data);
            continue;
        }
        let Some([own_full, own_packed]) = own_sizes(&local, &extra) else {
            return Ok(None);
        };
        // Data as it is ends where its own header says.
        if method == 0 && own_full != 0 && own_full != full {
            return Ok(None);
        }
        starts.after.extend(
            [own_full, own_packed]
                .iter()
                .filter_map(|n| data.checked_add(*n)),
        );
    }
    Ok(Some(starts))
}

/// The ZIP64 fields among the fields of a header.
fn wide_fields(mut extra: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        while let [a, b, c, d, rest @ ..] = extra {
            let length = usize::from(u16::from_le_bytes([*c, *d]));
            let (field, after) = rest.split_at_checked(length)?;
            extra = after;
            if [*a, *b] == [1, 0] {
                return Some(field);
            }
        }
        None
    })
}

fn number(short: &[u8]) -> u64 {
    u64::from(u32::from_le_bytes([short[0], short[1], short[2], short[3]]))
}

/// All ones: the number stands in the ZIP64 field.
const IN_FIELD: u64 = u32::MAX as u64;

/// Numbers of a header in the directory as they are: those not in it stand in the ZIP64
/// field, in this order. `None` when they are not there.
fn wide<const N: usize>(short: [&[u8]; N], extra: &[u8]) -> Option<[u64; N]> {
    let mut numbers = short.map(number);
    if !numbers.contains(&IN_FIELD) {
        return Some(numbers);
    }
    let field = wide_fields(extra).next()?;
    let mut values = field.as_chunks::<8>().0.iter();
    for number in numbers.iter_mut().filter(|n| **n == IN_FIELD) {
        *number = u64::from_le_bytes(*values.next()?);
    }
    Some(numbers)
}

/// The size and packed size in an entry's own header, as Java reads them: when one is not
/// in it, the ZIP64 field gives both. `None` when it does not, or there are two fields.
fn own_sizes(local: &[u8; 30], extra: &[u8]) -> Option<[u64; 2]> {
    let sizes = [number(&local[22..26]), number(&local[18..22])];
    if !sizes.contains(&IN_FIELD) {
        return Some(sizes);
    }
    let mut fields = wide_fields(extra);
    let field = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    let [full, packed, ..] = field.as_chunks::<8>().0 else {
        return None;
    };
    Some([u64::from_le_bytes(*full), u64::from_le_bytes(*packed)])
}

/// The longest record of sizes after an entry's data.
const AFTER_DATA: usize = 24;

/// Whether an entry the directory does not list stands where a reader that goes
/// from entry to entry comes to: right after a listed one's data, or after the record of
/// sizes that ends it.
fn unlisted<R: Read + Seek>(file: &mut R, starts: &Starts) -> std::io::Result<bool> {
    file.seek(SeekFrom::Start(0))?;
    let mut window = vec![0u8; 64 << 10];
    // What the window begins with, and how much of it is read.
    let (mut from, mut held) = (0u64, 0usize);
    loop {
        let read = file.read(&mut window[held..])?;
        if read == 0 {
            return Ok(false);
        }
        held += read;
        let bytes = &window[..held];
        // Each place is looked at with what stands before it.
        let first = if from == 0 { 0 } else { AFTER_DATA };
        for at in first..held.saturating_sub(3) {
            if bytes[at] != b'P' || &bytes[at..at + 4] != b"PK\x03\x04" {
                continue;
            }
            let place = from + at as u64;
            if !starts.headers.contains(&place)
                && (starts.after.contains(&place) || ends_open(&bytes[..at], place, &starts.open))
            {
                return Ok(true);
            }
        }
        let keep = held.min(AFTER_DATA + 3);
        // Nothing is dropped before a window holds more than it keeps.
        if held > keep {
            window.copy_within(held - keep..held, 0);
            from += (held - keep) as u64;
            held = keep;
        }
    }
}

/// Whether `before` ends with a record of sizes, in any of its forms, that says how
/// far back one of the entries `open` begins.
fn ends_open(before: &[u8], place: u64, open: &std::collections::HashSet<u64>) -> bool {
    [(12, 4), (16, 4), (20, 8), (24, 8)]
        .into_iter()
        .any(|(length, width)| {
            // The sizes stand last, the packed one first.
            let Some(at) = before.len().checked_sub(2 * width) else {
                return false;
            };
            let mut packed = [0u8; 8];
            packed[..width].copy_from_slice(&before[at..at + width]);
            place
                .checked_sub(length)
                .and_then(|end| end.checked_sub(u64::from_le_bytes(packed)))
                .is_some_and(|data| open.contains(&data))
        })
}
