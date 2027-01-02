//! Reads the old `.lzma` format ("LZMA alone"): how Forge and NeoForge pack the
//! changes they make to the game ([`super::binpatch`]).
//!
//! One pass from memory to memory, bounded by the caller's limit. Any input that is
//! not a whole, sound stream gives `None`.

/// The range decoder's starting guess: both bits equally likely.
const EVEN: u16 = 1 << 10;
/// The code stops matching the format's own end mark at this distance.
const END_MARK: u32 = u32::MAX;

struct Range<'a> {
    input: &'a [u8],
    at: usize,
    range: u32,
    code: u32,
}

impl Range<'_> {
    fn next_byte(&mut self) -> Option<u8> {
        let byte = *self.input.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn normalize(&mut self) -> Option<()> {
        if self.range < 1 << 24 {
            self.range <<= 8;
            self.code = (self.code << 8) | u32::from(self.next_byte()?);
        }
        Some(())
    }

    fn bit(&mut self, chance: &mut u16) -> Option<usize> {
        self.normalize()?;
        let bound = (self.range >> 11) * u32::from(*chance);
        if self.code < bound {
            self.range = bound;
            *chance += (2048 - *chance) >> 5;
            Some(0)
        } else {
            self.range -= bound;
            self.code -= bound;
            *chance -= *chance >> 5;
            Some(1)
        }
    }

    /// Bits that are equally likely, highest first.
    fn plain(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        for _ in 0..count {
            self.normalize()?;
            self.range >>= 1;
            let one = self.code >= self.range;
            if one {
                self.code -= self.range;
            }
            value = (value << 1) | u32::from(one);
        }
        Some(value)
    }

    /// A number of `bits` bits, highest first; `chances` holds `1 << bits`.
    fn tree(&mut self, chances: &mut [u16], bits: u32) -> Option<usize> {
        let mut node = 1;
        for _ in 0..bits {
            node = (node << 1) | self.bit(chances.get_mut(node)?)?;
        }
        Some(node - (1 << bits))
    }

    /// The same, lowest bit first.
    fn reverse_tree(&mut self, chances: &mut [u16], bits: u32) -> Option<u32> {
        let mut node = 1;
        let mut value = 0;
        for place in 0..bits {
            let bit = self.bit(chances.get_mut(node)?)?;
            node = (node << 1) | bit;
            value |= u32::try_from(bit).ok()? << place;
        }
        Some(value)
    }
}

/// How long a repeat is.
struct Lengths {
    short: u16,
    middle: u16,
    low: [[u16; 8]; 16],
    mid: [[u16; 8]; 16],
    high: [u16; 256],
}

impl Lengths {
    fn new() -> Self {
        Self {
            short: EVEN,
            middle: EVEN,
            low: [[EVEN; 8]; 16],
            mid: [[EVEN; 8]; 16],
            high: [EVEN; 256],
        }
    }

    fn read(&mut self, range: &mut Range<'_>, place: usize) -> Option<usize> {
        Some(if range.bit(&mut self.short)? == 0 {
            2 + range.tree(&mut self.low[place], 3)?
        } else if range.bit(&mut self.middle)? == 0 {
            10 + range.tree(&mut self.mid[place], 3)?
        } else {
            18 + range.tree(&mut self.high, 8)?
        })
    }
}

/// The unpacked bytes, or `None` for a damaged stream or one over `limit` bytes.
pub fn unpack(input: &[u8], limit: usize) -> Option<Vec<u8>> {
    let header = input.get(..13)?;
    let settings = usize::from(header[0]);
    if settings >= 9 * 5 * 5 {
        return None;
    }
    let (lc, lp, pb) = (settings % 9, settings / 9 % 5, settings / 45);
    let declared = u64::from_le_bytes(header[5..13].try_into().ok()?);
    let size = if declared == u64::MAX {
        None
    } else {
        Some(usize::try_from(declared).ok().filter(|s| *s <= limit)?)
    };
    let mut range = Range {
        input,
        at: 14,
        range: u32::MAX,
        code: 0,
    };
    if *input.get(13)? != 0 {
        return None;
    }
    for _ in 0..4 {
        range.code = (range.code << 8) | u32::from(range.next_byte()?);
    }

    let mut out: Vec<u8> = Vec::with_capacity(size.unwrap_or(0));
    let mut literals = vec![[EVEN; 0x300]; 1 << (lc + lp)];
    let mut is_match = [[EVEN; 16]; 12];
    let mut is_rep = [EVEN; 12];
    let mut rep_first = [EVEN; 12];
    let mut rep_long = [[EVEN; 16]; 12];
    let mut rep_second = [EVEN; 12];
    let mut rep_third = [EVEN; 12];
    let mut slots = [[EVEN; 64]; 4];
    let mut near = [[EVEN; 32]; 14];
    let mut align = [EVEN; 16];
    let mut lengths = Lengths::new();
    let mut rep_lengths = Lengths::new();
    // The last four distances, less one.
    let mut last = [0_u32; 4];
    let mut state = 0_usize;

    while size != Some(out.len()) {
        let place = out.len() & ((1 << pb) - 1);
        if range.bit(&mut is_match[state][place])? == 0 {
            let before = out.last().copied().map_or(0, usize::from);
            let context = ((out.len() & ((1 << lp) - 1)) << lc) + (before >> (8 - lc));
            let chances = literals.get_mut(context)?;
            let mut node = 1;
            if state >= 7 {
                // After a repeat, the byte that would have followed it is a hint.
                let mut hint = usize::from(*out.get(back(&out, last[0])?)?);
                while node < 0x100 {
                    let expected = (hint >> 7) & 1;
                    hint <<= 1;
                    let bit = range.bit(&mut chances[((1 + expected) << 8) + node])?;
                    node = (node << 1) | bit;
                    if bit != expected {
                        break;
                    }
                }
            }
            while node < 0x100 {
                node = (node << 1) | range.bit(&mut chances[node])?;
            }
            if out.len() >= limit {
                return None;
            }
            out.push(u8::try_from(node & 0xff).ok()?);
            state = match state {
                0..=3 => 0,
                4..=9 => state - 3,
                _ => state - 6,
            };
            continue;
        }
        let length = if range.bit(&mut is_rep[state])? == 0 {
            let length = lengths.read(&mut range, place)?;
            let slot = range.tree(&mut slots[(length - 2).min(3)], 6)?;
            let distance = if slot < 4 {
                u32::try_from(slot).ok()?
            } else {
                let bits = u32::try_from(slot / 2 - 1).ok()?;
                let high = u32::try_from(2 | (slot & 1)).ok()? << bits;
                if slot < 14 {
                    high + range.reverse_tree(&mut near[slot], bits)?
                } else {
                    (high.wrapping_add(range.plain(bits - 4)? << 4))
                        .wrapping_add(range.reverse_tree(&mut align, 4)?)
                }
            };
            if distance == END_MARK {
                // Only a stream that does not say its size may end this way.
                return size.is_none().then_some(out);
            }
            last = [distance, last[0], last[1], last[2]];
            state = if state < 7 { 7 } else { 10 };
            length
        } else if range.bit(&mut rep_first[state])? == 0 {
            if range.bit(&mut rep_long[state][place])? == 0 {
                state = if state < 7 { 9 } else { 11 };
                1
            } else {
                state = if state < 7 { 8 } else { 11 };
                rep_lengths.read(&mut range, place)?
            }
        } else {
            if range.bit(&mut rep_second[state])? == 0 {
                last.swap(0, 1);
            } else if range.bit(&mut rep_third[state])? == 0 {
                last = [last[2], last[0], last[1], last[3]];
            } else {
                last = [last[3], last[0], last[1], last[2]];
            }
            state = if state < 7 { 8 } else { 11 };
            rep_lengths.read(&mut range, place)?
        };
        let from = back(&out, last[0])?;
        if out.len() + length > size.unwrap_or(limit) {
            return None;
        }
        for i in from..from + length {
            out.push(out[i]);
        }
    }
    Some(out)
}

/// Where `distance` (less one) bytes back is, if there are that many.
fn back(out: &[u8], distance: u32) -> Option<usize> {
    out.len()
        .checked_sub(usize::try_from(distance).ok()?)?
        .checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `.lzma` file of "ab" times 40 and then "Fenek".
    fn sample() -> (Vec<u8>, Vec<u8>) {
        let mut plain = b"ab".repeat(40);
        plain.extend_from_slice(b"Fenek");
        (hex::decode(SAMPLE).unwrap(), plain)
    }
    const SAMPLE: &str = "5d00008000ffffffffffffffff003098a8f0123194e34f053eadfffffbc32000";

    #[test]
    fn unpacks_what_the_tool_packed() {
        let (packed, plain) = sample();
        assert_eq!(unpack(&packed, 1024), Some(plain));
    }

    #[test]
    fn junk_and_cut_streams_are_refused() {
        let (packed, plain) = sample();
        assert_eq!(unpack(&packed, plain.len() - 1), None);
        for end in 0..packed.len() - 8 {
            assert_eq!(unpack(&packed[..end], 1024), None, "{end}");
        }
        // Every byte turned over: never a panic, never more than the limit.
        for at in 0..packed.len() {
            for bit in 0..8 {
                let mut broken = packed.clone();
                broken[at] ^= 1 << bit;
                assert!(unpack(&broken, 1024).is_none_or(|out| out.len() <= 1024));
            }
        }
        assert_eq!(unpack(&[0xff; 64], 1024), None);
        assert_eq!(unpack(&[], 1024), None);
    }
}
