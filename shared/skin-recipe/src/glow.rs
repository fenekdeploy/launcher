//! Glow masks: which pixels of a skin or cape glow in the dark, and
//! how much. A mask has one level per pixel of the texture, frames and all
//! (an animation's mask moves with it), from 0 (lit by the world as usual) to
//! 15 (as bright as in full light), the game's own light levels. The game
//! draws a pixel about as bright as the brighter of the world's light there
//! and its level, so in daylight a skin looks the same with or without one.
//!
//! The mask travels inside the texture's own PNG, in a private chunk the
//! game's and every other decoder skip (`fkGl`: ancillary, private, safe to
//! copy). So a skin with a glow is one file with one hash, worn, kept, put in
//! a set or in the catalog like any other, and a mod that does not know the
//! chunk shows the skin as before.
//!
//! The chunk holds a version byte, then runs: a level (0–15) and how many
//! pixels in a row have it (LEB128, at least 1), left to right and top to
//! bottom over the whole strip. Everything about it is checked before use:
//! the CRC, one chunk only, levels, runs that add up exactly to the
//! texture's pixels.

/// The chunk's type: ancillary (`f`), private (`k`), reserved bit clear
/// (`G`), safe to copy (`l`).
pub const CHUNK: [u8; 4] = *b"fkGl";
/// The format of the chunk's data.
pub const VERSION: u8 = 1;
/// The brightest level.
pub const FULL: u8 = 15;
/// A chunk larger than this is refused unread (a mask whose runs need more
/// is not worth its weight).
pub const MAX_BYTES: usize = 512 * 1024;

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// A PNG whose chunks cannot be walked, or whose glow chunk is broken or
/// there twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Broken;

/// A chunk of a PNG: its type, its data and where the whole chunk lies.
type Chunk<'a> = ([u8; 4], &'a [u8], std::ops::Range<usize>);

/// A grey value (0–255, as a painted mask has it) as a level: black 0,
/// white 15.
pub fn level_of(grey: u8) -> u8 {
    ((u16::from(grey) * u16::from(FULL) + 127) / 255) as u8
}

/// A level as the grey a painted mask shows it in.
pub fn grey_of(level: u8) -> u8 {
    (u16::from(level.min(FULL)) * 255 / u16::from(FULL)) as u8
}

/// Whether a mask makes anything glow.
pub fn any(levels: &[u8]) -> bool {
    levels.iter().any(|&l| l > 0)
}

/// The chunk's data for a mask, one level (0–15) per pixel; a level above 15
/// counts as 15.
pub fn encode(levels: &[u8]) -> Vec<u8> {
    let mut out = vec![VERSION];
    let mut i = 0;
    while i < levels.len() {
        let level = levels[i].min(FULL);
        let mut run = 1usize;
        while i + run < levels.len() && levels[i + run].min(FULL) == level {
            run += 1;
        }
        out.push(level);
        let mut n = run as u64;
        loop {
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(byte);
                break;
            }
            out.push(byte | 0x80);
        }
        i += run;
    }
    out
}

/// The mask in a chunk's data for a texture of `pixels` pixels, or `None`
/// when the data is not one: another version, a level above 15, an empty
/// run, a number too long, runs that do not cover the pixels exactly.
pub fn decode(data: &[u8], pixels: usize) -> Option<Vec<u8>> {
    let (&version, mut rest) = data.split_first()?;
    if version != VERSION || data.len() > MAX_BYTES {
        return None;
    }
    let mut out = Vec::with_capacity(pixels);
    while let Some((&level, after)) = rest.split_first() {
        if level > FULL {
            return None;
        }
        rest = after;
        let mut run: u64 = 0;
        let mut shift = 0;
        loop {
            let (&byte, after) = rest.split_first()?;
            rest = after;
            run |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 28 {
                return None;
            }
        }
        let run = usize::try_from(run).ok()?;
        if run == 0 || run > pixels - out.len() {
            return None;
        }
        out.resize(out.len() + run, level);
    }
    (out.len() == pixels).then_some(out)
}

/// The chunks of a PNG after its signature: type and data, each checked
/// against its CRC. `None` if the file is not a whole PNG up to `IEND`.
fn chunks(png: &[u8]) -> Option<Vec<Chunk<'_>>> {
    let mut rest = png.strip_prefix(PNG_SIGNATURE.as_slice())?;
    let mut at = PNG_SIGNATURE.len();
    let mut out = Vec::new();
    loop {
        if rest.len() < 12 {
            return None;
        }
        let len = u32::from_be_bytes(rest[0..4].try_into().ok()?) as usize;
        if len > rest.len() - 12 {
            return None;
        }
        let kind: [u8; 4] = rest[4..8].try_into().ok()?;
        let data = &rest[8..8 + len];
        let crc = u32::from_be_bytes(rest[8 + len..12 + len].try_into().ok()?);
        if crc32(&rest[4..8 + len]) != crc {
            return None;
        }
        out.push((kind, data, at..at + 12 + len));
        at += 12 + len;
        rest = &rest[12 + len..];
        if kind == *b"IEND" {
            return Some(out);
        }
    }
}

/// The glow chunk's data in a PNG: `Ok(None)` when it has none, `Err` when
/// the file is broken or has more than one.
pub fn find(png: &[u8]) -> Result<Option<&[u8]>, Broken> {
    let list = chunks(png).ok_or(Broken)?;
    let mut found = None;
    for (kind, data, _) in list {
        if kind == CHUNK {
            if found.is_some() {
                return Err(Broken);
            }
            found = Some(data);
        }
    }
    Ok(found)
}

/// The mask of a PNG `pixels` pixels large: `Ok(None)` without one, `Err`
/// when the file or its chunk is broken.
pub fn mask_of(png: &[u8], pixels: usize) -> Result<Option<Vec<u8>>, Broken> {
    match find(png)? {
        None => Ok(None),
        Some(data) => decode(data, pixels).map(Some).ok_or(Broken),
    }
}

/// The same PNG with this mask as its glow chunk, just before `IEND`, and no
/// other; with no mask, or one where nothing glows, the PNG without one.
/// `None` if `png` is not a whole PNG.
pub fn attach(png: &[u8], levels: Option<&[u8]>) -> Option<Vec<u8>> {
    let list = chunks(png)?;
    let mut out = Vec::with_capacity(png.len());
    out.extend_from_slice(PNG_SIGNATURE);
    for (kind, _, range) in list {
        if kind == CHUNK {
            continue;
        }
        if kind == *b"IEND"
            && let Some(levels) = levels.filter(|l| any(l))
        {
            let data = encode(levels);
            out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_be_bytes());
            let start = out.len();
            out.extend_from_slice(&CHUNK);
            out.extend_from_slice(&data);
            let crc = crc32(&out[start..]);
            out.extend_from_slice(&crc.to_be_bytes());
        }
        out.extend_from_slice(&png[range]);
    }
    Some(out)
}

/// CRC-32 as PNG uses it (ISO 3309, reflected, 0xEDB88320).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG's skeleton: what `chunks` reads (the image data is not looked at).
    fn png_of(parts: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut out = PNG_SIGNATURE.to_vec();
        for (kind, data) in parts {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let start = out.len();
            out.extend_from_slice(*kind);
            out.extend_from_slice(data);
            let crc = crc32(&out[start..]);
            out.extend_from_slice(&crc.to_be_bytes());
        }
        out
    }

    fn plain() -> Vec<u8> {
        png_of(&[(b"IHDR", &[0; 13]), (b"IDAT", &[1, 2, 3]), (b"IEND", &[])])
    }

    #[test]
    fn crc_is_the_png_one() {
        // IEND's well-known CRC.
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }

    #[test]
    fn levels_from_grey() {
        assert_eq!(level_of(0), 0);
        assert_eq!(level_of(255), 15);
        assert_eq!(level_of(128), 8);
        for l in 0..=FULL {
            assert_eq!(level_of(grey_of(l)), l);
        }
    }

    #[test]
    fn a_mask_goes_there_and_back() {
        let mut levels = vec![0u8; 64 * 64 * 8];
        levels[100..140].fill(15);
        levels[5000] = 7;
        levels[64 * 64 * 8 - 1] = 3;
        let data = encode(&levels);
        assert!(data.len() < 40, "{}", data.len());
        assert_eq!(decode(&data, levels.len()), Some(levels.clone()));
        let png = attach(&plain(), Some(&levels)).unwrap();
        assert_eq!(mask_of(&png, levels.len()), Ok(Some(levels.clone())));
        // Attaching again keeps one chunk.
        let again = attach(&png, Some(&levels)).unwrap();
        assert_eq!(again, png);
        // Without a mask, or with an empty one, the chunk goes.
        assert_eq!(attach(&png, None).unwrap(), plain());
        assert_eq!(attach(&png, Some(&[0; 10])).unwrap(), plain());
        assert_eq!(mask_of(&plain(), 10), Ok(None));
    }

    #[test]
    fn a_long_run_and_levels_above_full() {
        let levels = vec![20u8; 1 << 20];
        let data = encode(&levels);
        assert_eq!(decode(&data, 1 << 20), Some(vec![15u8; 1 << 20]));
    }

    #[test]
    fn junk_is_refused() {
        let pixels = 16;
        for data in [
            vec![],
            vec![2, 0, 16],                                 // another version
            vec![1, 16, 16],                                // a level above 15
            vec![1, 0, 0],                                  // an empty run
            vec![1, 0, 15],                                 // too few pixels
            vec![1, 0, 17],                                 // too many
            vec![1, 0, 8, 0],                               // a run cut short
            vec![1, 0, 0x80],                               // a number cut short
            vec![1, 0, 0x90, 0x80, 0x80, 0x80, 0x80, 0x01], // a number too long
        ] {
            assert_eq!(decode(&data, pixels), None, "{data:?}");
        }
        assert_eq!(decode(&[1, 0, 16], pixels), Some(vec![0; 16]));
        // A huge run for a small picture allocates nothing.
        assert_eq!(decode(&[1, 0, 0xff, 0xff, 0xff, 0xff, 0x0f], pixels), None);
    }

    #[test]
    fn broken_files_and_two_chunks_are_refused() {
        let data = encode(&[15; 4]);
        let two = png_of(&[
            (b"IHDR", &[0; 13]),
            (b"fkGl", &data),
            (b"fkGl", &data),
            (b"IEND", &[]),
        ]);
        assert_eq!(find(&two), Err(Broken));
        let mut bad_crc = attach(&plain(), Some(&[15; 4])).unwrap();
        let n = bad_crc.len();
        bad_crc[n - 14] ^= 1;
        assert_eq!(find(&bad_crc), Err(Broken));
        assert_eq!(find(b"not a png"), Err(Broken));
        let mut cut = plain();
        cut.truncate(cut.len() - 1);
        assert_eq!(find(&cut), Err(Broken));
        assert_eq!(attach(&cut, None), None);
        // A length past the end.
        let mut long = plain();
        long[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(find(&long), Err(Broken));
        // A broken mask in a sound file.
        let wrong = png_of(&[(b"IHDR", &[0; 13]), (b"fkGl", &[1, 0, 3]), (b"IEND", &[])]);
        assert_eq!(mask_of(&wrong, 4), Err(Broken));
    }
}
