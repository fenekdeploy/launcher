//! A short link's code in an APK, where its signature does not reach.
//!
//!
//! An APK signed with signature scheme v2 or v3 keeps its signatures in the "APK
//! Signing Block", between the files and the ZIP's central directory. The signatures
//! cover the files, the central directory and its end record, but not the block's own
//! other entries, so an entry added there keeps every signature valid. The site's
//! download host adds the code of the short link a visit came by
//! ([`marked`]), and the launcher on the phone reads it back from its own installed
//! file ([`read_file`]). Everything else in the file stays byte for byte.
//!
//! Only what both sides need: no ZIP64 (an APK under 4 GiB has none), a v2 or v3
//! signature required, and everything bounded.

use std::io::{Read, Seek, SeekFrom};

/// The ID of the entry with a short link's code (ours; Android's own IDs are listed in
/// apksigner's sources, and an ID it does not know is left alone).
pub const LINK: u32 = 0x464e_4b31;

/// How far from the end the end record can start: its 22 bytes and the longest comment.
pub const END_REACH: u64 = 22 + 0xffff;
/// The longest signing block read or written.
pub const MAX_BLOCK: u64 = 16 * 1024 * 1024;
/// The longest central directory read (an APK with tens of thousands of files).
pub const MAX_DIRECTORY: u64 = 64 * 1024 * 1024;
/// The longest value an entry of ours holds.
pub const MAX_VALUE: usize = 64;

const END_SIGNATURE: u32 = 0x0605_4b50;
const END_LEN: usize = 22;
const MAGIC: &[u8; 16] = b"APK Sig Block 42";
/// Signature schemes v2, v3 and v3.1.
const SIGNATURES: [u32; 3] = [0x7109_871a, 0xf053_68c0, 0x1b93_ad61];
/// apksigner's padding, which puts the central directory on a 4 KiB boundary.
const PADDING: u32 = 0x4272_6577;
const PAGE: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// No ZIP end record, or one that does not fit the file.
    NoEnd,
    /// A ZIP64 archive.
    Zip64,
    /// No signing block before the central directory, or one that does not fit.
    NoBlock,
    /// A signing block without a v2 or v3 signature.
    NotSigned,
    /// Bigger than the bounds above, or a value that is not one.
    TooBig,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// Where the central directory starts and where the end record does, from the file's
/// last bytes: `end` holds the bytes from `start` to the file's end.
pub fn directory(end: &[u8], start: u64) -> Result<(u64, u64), Error> {
    if end.len() < END_LEN {
        return Err(Error::NoEnd);
    }
    let last = end.len() - END_LEN;
    let reach = last.saturating_sub(0xffff);
    for at in (reach..=last).rev() {
        if u32_at(end, at) != Some(END_SIGNATURE) {
            continue;
        }
        let comment = usize::from(u16_at(end, at + 20).ok_or(Error::NoEnd)?);
        if at + END_LEN + comment != end.len() {
            continue;
        }
        let size = u32_at(end, at + 12).ok_or(Error::NoEnd)?;
        let offset = u32_at(end, at + 16).ok_or(Error::NoEnd)?;
        if size == u32::MAX || offset == u32::MAX {
            return Err(Error::Zip64);
        }
        let record = start + at as u64;
        if u64::from(offset) + u64::from(size) != record {
            return Err(Error::NoEnd);
        }
        if u64::from(size) > MAX_DIRECTORY {
            return Err(Error::TooBig);
        }
        return Ok((u64::from(offset), record));
    }
    Err(Error::NoEnd)
}

/// Where the signing block starts, from the 24 bytes just before the central directory
/// (`directory` is where it starts).
pub fn block_start(footer: &[u8], directory: u64) -> Result<u64, Error> {
    if footer.len() != 24 || &footer[8..] != MAGIC {
        return Err(Error::NoBlock);
    }
    let size = u64_at(footer, 0).ok_or(Error::NoBlock)?;
    if size > MAX_BLOCK {
        return Err(Error::TooBig);
    }
    if size < 32 {
        return Err(Error::NoBlock);
    }
    directory.checked_sub(size + 8).ok_or(Error::NoBlock)
}

/// A signing block's entries: ID and value.
type Entries<'a> = Vec<(u32, &'a [u8])>;

/// The entries of a signing block that is the start of `tail`, and the block's length.
fn entries(tail: &[u8]) -> Result<(Entries<'_>, usize), Error> {
    let size = u64_at(tail, 0).ok_or(Error::NoBlock)?;
    if size > MAX_BLOCK {
        return Err(Error::TooBig);
    }
    let total = usize::try_from(size + 8).map_err(|_| Error::TooBig)?;
    if size < 32 || tail.len() < total {
        return Err(Error::NoBlock);
    }
    if u64_at(tail, total - 24) != Some(size) || &tail[total - 16..total] != MAGIC {
        return Err(Error::NoBlock);
    }
    let mut out = Vec::new();
    let mut at = 8;
    while at < total - 24 {
        let len = u64_at(tail, at).ok_or(Error::NoBlock)?;
        let len = usize::try_from(len).map_err(|_| Error::NoBlock)?;
        let value_end = (at + 8).checked_add(len).ok_or(Error::NoBlock)?;
        if len < 4 || value_end > total - 24 {
            return Err(Error::NoBlock);
        }
        let id = u32_at(tail, at + 8).ok_or(Error::NoBlock)?;
        out.push((id, &tail[at + 12..value_end]));
        at = value_end;
    }
    if !out.iter().any(|(id, _)| SIGNATURES.contains(id)) {
        return Err(Error::NotSigned);
    }
    Ok((out, total))
}

/// The value of entry `id` in the signing block at the start of `tail` (the file's
/// bytes from the block to its end).
pub fn read(tail: &[u8], id: u32) -> Result<Option<&[u8]>, Error> {
    let (entries, _) = entries(tail)?;
    Ok(entries
        .into_iter()
        .find(|(each, _)| *each == id)
        .map(|(_, value)| value))
}

/// The file's new end with entry `id` holding `value`: `tail` is the file from its
/// signing block, which starts at `start`, to its end. The bytes before `start` stay as
/// they are; the answer takes the place of `tail`. An entry `id` already there is
/// replaced, and apksigner's padding still puts the central directory on a 4 KiB
/// boundary.
pub fn marked(tail: &[u8], start: u64, id: u32, value: &[u8]) -> Result<Vec<u8>, Error> {
    if value.len() > MAX_VALUE || id == PADDING || SIGNATURES.contains(&id) {
        return Err(Error::TooBig);
    }
    let (entries, total) = entries(tail)?;
    let (directory, end) = directory(tail, start)?;
    if directory != start + total as u64 {
        return Err(Error::NoBlock);
    }
    let padded = entries.iter().any(|(each, _)| *each == PADDING);
    let mut body = Vec::new();
    for (each, value) in entries
        .iter()
        .filter(|(each, _)| *each != id && *each != PADDING)
    {
        entry(&mut body, *each, value);
    }
    entry(&mut body, id, value);
    let mut new_total = 8 + body.len() as u64 + 24;
    if padded {
        let fill = (PAGE - (start + new_total + 12) % PAGE) % PAGE;
        let fill = vec![0; usize::try_from(fill).map_err(|_| Error::TooBig)?];
        entry(&mut body, PADDING, &fill);
        new_total = 8 + body.len() as u64 + 24;
    }
    if new_total - 8 > MAX_BLOCK {
        return Err(Error::TooBig);
    }
    let new_directory = u32::try_from(start + new_total).map_err(|_| Error::Zip64)?;
    let size = (new_total - 8).to_le_bytes();
    let rest = &tail[total..];
    let mut out = Vec::with_capacity(usize::try_from(new_total).unwrap_or(0) + rest.len());
    out.extend_from_slice(&size);
    out.extend_from_slice(&body);
    out.extend_from_slice(&size);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(rest);
    // The end record names where the central directory now starts.
    let record = usize::try_from(end - start).map_err(|_| Error::TooBig)? - total;
    let at = out.len() - rest.len() + record + 16;
    out[at..at + 4].copy_from_slice(&new_directory.to_le_bytes());
    Ok(out)
}

/// One entry of a signing block: its length, ID and value.
fn entry(body: &mut Vec<u8>, id: u32, value: &[u8]) {
    body.extend_from_slice(&(value.len() as u64 + 4).to_le_bytes());
    body.extend_from_slice(&id.to_le_bytes());
    body.extend_from_slice(value);
}

/// The value of entry `id` in an APK on disk, such as the launcher's own installed
/// file; `None` when there is none or the file is not an APK this reads.
pub fn read_file(path: &std::path::Path, id: u32) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(END_REACH);
    let end = read_at(&mut file, start, len - start)?;
    let (directory, _) = directory(&end, start).ok()?;
    let footer = read_at(&mut file, directory.checked_sub(24)?, 24)?;
    let block = block_start(&footer, directory).ok()?;
    let tail = read_at(&mut file, block, directory - block)?;
    read(&tail, id).ok()?.map(<[u8]>::to_vec)
}

fn read_at(file: &mut std::fs::File, at: u64, len: u64) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut out = Vec::new();
    file.take(len).read_to_end(&mut out).ok()?;
    (out.len() as u64 == len).then_some(out)
}

#[cfg(test)]
mod tests;
