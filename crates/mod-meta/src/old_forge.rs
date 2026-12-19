//! What a mod for Forge before 1.13 needs, from its `@Mod` annotation: such
//! mods write their needs in code (`dependencies = "required-after:base"`),
//! and `mcmod.info` only names them.

use std::io::{Read, Seek};

/// The annotation's types: Forge 1.8 to 1.12, and 1.7.10.
const MOD_TYPES: [&[u8]; 2] = [
    b"Lnet/minecraftforge/fml/common/Mod;",
    b"Lcpw/mods/fml/common/Mod;",
];
/// Classes looked at in one jar, the largest one read, and the bytes read in all.
const MAX_CLASSES: usize = 50_000;
const MAX_CLASS: u64 = 1024 * 1024;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
/// Annotations, elements and needs read from one class.
const MAX_ITEMS: usize = 256;

/// The mods a jar's classes say they are, each with the mods it needs: IDs
/// as written, versions left out.
pub(crate) fn needs<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut total = 0u64;
    for index in 0..zip.len().min(MAX_CLASSES) {
        let Ok(entry) = zip.by_index(index) else {
            continue;
        };
        if !entry.is_file()
            || !entry.name().is_ok_and(|n| n.ends_with(".class"))
            || entry.size() > MAX_CLASS
        {
            continue;
        }
        // What a class really unpacks to counts, never what its header says.
        let left = MAX_TOTAL.saturating_sub(total);
        if left == 0 {
            break;
        }
        let mut class = Vec::with_capacity(entry.size().min(left) as usize);
        let read = entry.take(MAX_CLASS.min(left)).read_to_end(&mut class);
        total += class.len() as u64;
        if read.is_err() {
            continue;
        }
        if !MOD_TYPES.iter().any(|t| contains(&class, t)) {
            continue;
        }
        if let Some((id, deps)) = annotation(&class) {
            out.push((id, parse(&deps)));
        }
    }
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The mods `dependencies` makes required on both sides: `required-after:`,
/// `required-before:` and `required:`.
pub(crate) fn parse(deps: &str) -> Vec<String> {
    deps.split(';')
        .filter_map(|part| {
            let (kind, rest) = part.trim().split_once(':')?;
            let required = matches!(
                kind.trim(),
                "required-after" | "required-before" | "required"
            );
            let id = rest.split('@').next()?.trim();
            (required && !id.is_empty() && id != "*").then(|| id.to_owned())
        })
        .take(MAX_ITEMS)
        .collect()
}

/// A class file read just far enough for its annotations.
struct Class<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Class<'_> {
    fn u8(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from(self.u8()?) << 8 | u16::from(self.u8()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from(self.u16()?) << 16 | u32::from(self.u16()?))
    }
    /// A count of annotations or elements, refused past [`MAX_ITEMS`].
    fn count(&mut self) -> Option<usize> {
        let n = usize::from(self.u16()?);
        (n <= MAX_ITEMS).then_some(n)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        let end = self.at.checked_add(n)?;
        (end <= self.bytes.len()).then(|| self.at = end)
    }
}

/// The `modid` and `dependencies` of the class's `@Mod`, when it has one.
fn annotation(bytes: &[u8]) -> Option<(String, String)> {
    let mut c = Class { bytes, at: 0 };
    (c.u32()? == 0xCAFE_BABE).then_some(())?;
    c.skip(4)?;
    let count = usize::from(c.u16()?);
    // UTF-8 constants by index; others left empty.
    let mut utf8: Vec<Option<&[u8]>> = vec![None; count.max(1)];
    let mut i = 1;
    while i < count {
        let tag = c.u8()?;
        match tag {
            1 => {
                let len = usize::from(c.u16()?);
                let start = c.at;
                c.skip(len)?;
                utf8[i] = Some(&bytes[start..c.at]);
            }
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => c.skip(4)?,
            5 | 6 => {
                c.skip(8)?;
                i += 1;
            }
            7 | 8 | 16 | 19 | 20 => c.skip(2)?,
            15 => c.skip(3)?,
            _ => return None,
        }
        i += 1;
    }
    let text = |index: u16| -> Option<&[u8]> { utf8.get(usize::from(index)).copied().flatten() };
    c.skip(6)?;
    let interfaces = usize::from(c.u16()?);
    c.skip(interfaces.checked_mul(2)?)?;
    for _ in 0..2 {
        // Fields, then methods: skipped with their attributes.
        for _ in 0..c.u16()? {
            c.skip(6)?;
            for _ in 0..c.u16()? {
                c.skip(2)?;
                let len = c.u32()? as usize;
                c.skip(len)?;
            }
        }
    }
    for _ in 0..c.u16()? {
        let name = c.u16()?;
        let len = c.u32()? as usize;
        let end = c.at.checked_add(len)?;
        if text(name) != Some(b"RuntimeVisibleAnnotations".as_slice()) {
            c.skip(len)?;
            continue;
        }
        for _ in 0..c.count()? {
            let kind = text(c.u16()?);
            let ours = kind.is_some_and(|k| MOD_TYPES.contains(&k));
            let (mut id, mut deps) = (None, None);
            for _ in 0..c.count()? {
                let element = text(c.u16()?);
                if c.bytes.get(c.at) == Some(&b's') {
                    c.skip(1)?;
                    let value = text(c.u16()?).map(|v| String::from_utf8_lossy(v).into_owned());
                    match element {
                        Some(b"modid") => id = value,
                        Some(b"dependencies") => deps = value,
                        _ => {}
                    }
                } else {
                    skip_value(&mut c, 0)?;
                }
            }
            if ours {
                return Some((id?, deps.unwrap_or_default()));
            }
        }
        c.at = end;
    }
    None
}

/// Past one element value of an annotation.
fn skip_value(c: &mut Class<'_>, depth: usize) -> Option<()> {
    if depth > 8 {
        return None;
    }
    match c.u8()? {
        b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b's' | b'c' => c.skip(2),
        b'e' => c.skip(4),
        b'@' => {
            c.skip(2)?;
            for _ in 0..c.count()? {
                c.skip(2)?;
                skip_value(c, depth + 1)?;
            }
            Some(())
        }
        b'[' => {
            for _ in 0..c.count()? {
                skip_value(c, depth + 1)?;
            }
            Some(())
        }
        _ => None,
    }
}
