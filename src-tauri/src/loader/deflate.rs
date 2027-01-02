//! Packs bytes the way Java does: zlib's deflate at its usual level (6), byte for byte.
//!
//! The launcher's own compressor makes other, equally right bytes. The installers of
//! Forge declare the hash of the packed jar and an installation records it, so the jar
//! [`super::binpatch`] builds has to be the one Java would have written: then either way
//! of building it satisfies the same record.
//!
//! This follows zlib's `deflate_slow` and `trees.c` with a 32 KB window, a memory level
//! of 8 and the default strategy.

const WINDOW: usize = 1 << 15;
const WINDOW_MASK: usize = WINDOW - 1;
const HASHES: usize = 1 << 15;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const MIN_LOOKAHEAD: usize = MAX_MATCH + MIN_MATCH + 1;
const MAX_DISTANCE: usize = WINDOW - MIN_LOOKAHEAD;
/// Level 6: how hard zlib looks for a longer repeat.
const GOOD_LENGTH: usize = 8;
const MAX_LAZY: usize = 16;
const NICE_LENGTH: usize = 128;
const MAX_CHAIN: usize = 128;
/// A repeat of three bytes farther back than this costs more than the bytes.
const TOO_FAR: usize = 4096;
/// Symbols in one block.
const BLOCK_SYMBOLS: usize = (1 << 14) - 1;

const LITERALS: usize = 256;
const LENGTH_CODES: usize = 29;
const L_CODES: usize = LITERALS + 1 + LENGTH_CODES;
const D_CODES: usize = 30;
const BL_CODES: usize = 19;
const HEAP_SIZE: usize = 2 * L_CODES + 1;
const MAX_BITS: usize = 15;
const END_BLOCK: usize = 256;
const LENGTH_EXTRA: [u8; LENGTH_CODES] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_EXTRA: [u8; D_CODES] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const BL_EXTRA: [u8; BL_CODES] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 7];
const BL_ORDER: [usize; BL_CODES] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// One code of a Huffman tree: how often it comes, or its bits once the tree is built.
#[derive(Clone, Copy, Default)]
struct Code {
    /// Frequency, then the code.
    value: u16,
    /// Parent node, then the length in bits.
    len: u16,
}

/// The codes both sides know without a tree in the stream.
struct Fixed {
    literals: Vec<Code>,
    distances: Vec<Code>,
    /// A repeat's length less three to its code.
    length_code: [u8; 256],
    length_base: [usize; LENGTH_CODES],
    distance_base: [usize; D_CODES],
}

impl Fixed {
    fn new() -> Self {
        let mut length_code = [0_u8; 256];
        let mut length_base = [0; LENGTH_CODES];
        let mut length = 0;
        for code in 0..LENGTH_CODES - 1 {
            length_base[code] = length;
            for _ in 0..1 << LENGTH_EXTRA[code] {
                length_code[length] = code as u8;
                length += 1;
            }
        }
        // The longest repeat has a code of its own.
        length_code[255] = (LENGTH_CODES - 1) as u8;
        let mut distance_base = [0; D_CODES];
        let mut distance = 0;
        for code in 0..D_CODES {
            distance_base[code] = distance;
            distance += 1 << DISTANCE_EXTRA[code];
        }
        let mut literals = vec![Code::default(); L_CODES + 2];
        let mut counts = [0_u16; MAX_BITS + 1];
        for (n, code) in literals.iter_mut().enumerate() {
            code.len = match n {
                0..=143 => 8,
                144..=255 => 9,
                256..=279 => 7,
                _ => 8,
            };
            counts[usize::from(code.len)] += 1;
        }
        assign_codes(&mut literals, L_CODES + 1, &counts);
        let distances = (0..D_CODES)
            .map(|n| Code {
                value: reversed(n as u16, 5),
                len: 5,
            })
            .collect();
        Self {
            literals,
            distances,
            length_code,
            length_base,
            distance_base,
        }
    }

    /// The code of a distance less one.
    fn distance_code(&self, distance: usize) -> usize {
        self.distance_base.partition_point(|base| *base <= distance) - 1
    }
}

fn reversed(code: u16, len: u16) -> u16 {
    code.reverse_bits() >> (16 - len)
}

fn assign_codes(tree: &mut [Code], max_code: usize, counts: &[u16; MAX_BITS + 1]) {
    let mut next = [0_u16; MAX_BITS + 1];
    let mut code = 0_u16;
    for bits in 1..=MAX_BITS {
        code = code.wrapping_add(counts[bits - 1]) << 1;
        next[bits] = code;
    }
    for node in &mut tree[..=max_code] {
        if node.len != 0 {
            let len = usize::from(node.len);
            node.value = reversed(next[len], node.len);
            next[len] = next[len].wrapping_add(1);
        }
    }
}

struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: usize, len: usize) {
        self.held |= (value as u64) << self.count;
        self.count += len as u32;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    fn code(&mut self, code: Code) {
        self.put(usize::from(code.value), usize::from(code.len));
    }

    fn whole_byte(&mut self) {
        if self.count > 0 {
            self.out.push(self.held as u8);
        }
        self.held = 0;
        self.count = 0;
    }
}

/// Which tree is being built, and the block's size with it.
struct Built {
    max_code: usize,
    size: usize,
    fixed_size: usize,
}

/// Builds the best tree for the counted codes (`build_tree`).
fn build_tree(
    tree: &mut [Code],
    elements: usize,
    extra: &[u8],
    extra_base: usize,
    max_length: usize,
    fixed: Option<&[Code]>,
) -> Built {
    let mut heap = [0_usize; HEAP_SIZE];
    let mut depth = [0_u8; HEAP_SIZE];
    let mut heap_len = 0;
    let mut heap_max = HEAP_SIZE;
    let mut max_code = 0;
    let mut any = false;
    let (mut size, mut fixed_size) = (0_isize, 0_isize);
    for (n, code) in tree[..elements].iter_mut().enumerate() {
        if code.value != 0 {
            heap_len += 1;
            heap[heap_len] = n;
            max_code = n;
            any = true;
        } else {
            code.len = 0;
        }
    }
    // The format wants at least two codes, even when they are never used.
    while heap_len < 2 {
        let node = if any && max_code >= 2 {
            0
        } else if any {
            max_code += 1;
            max_code
        } else {
            any = true;
            max_code = 0;
            0
        };
        heap_len += 1;
        heap[heap_len] = node;
        tree[node].value = 1;
        size -= 1;
        if let Some(fixed) = fixed {
            fixed_size -= fixed[node].len as isize;
        }
    }

    let smaller = |tree: &[Code], depth: &[u8], n: usize, m: usize| {
        tree[n].value < tree[m].value || (tree[n].value == tree[m].value && depth[n] <= depth[m])
    };
    let sift = |heap: &mut [usize], len: usize, tree: &[Code], depth: &[u8], mut k: usize| {
        let v = heap[k];
        let mut j = k << 1;
        while j <= len {
            if j < len && smaller(tree, depth, heap[j + 1], heap[j]) {
                j += 1;
            }
            if smaller(tree, depth, v, heap[j]) {
                break;
            }
            heap[k] = heap[j];
            k = j;
            j <<= 1;
        }
        heap[k] = v;
    };
    for n in (1..=heap_len / 2).rev() {
        sift(&mut heap, heap_len, tree, &depth, n);
    }
    let mut node = elements;
    loop {
        let n = heap[1];
        heap[1] = heap[heap_len];
        heap_len -= 1;
        sift(&mut heap, heap_len, tree, &depth, 1);
        let m = heap[1];
        heap_max -= 1;
        heap[heap_max] = n;
        heap_max -= 1;
        heap[heap_max] = m;
        tree[node].value = tree[n].value.wrapping_add(tree[m].value);
        depth[node] = depth[n].max(depth[m]) + 1;
        tree[n].len = node as u16;
        tree[m].len = node as u16;
        heap[1] = node;
        node += 1;
        sift(&mut heap, heap_len, tree, &depth, 1);
        if heap_len < 2 {
            break;
        }
    }
    heap_max -= 1;
    heap[heap_max] = heap[1];

    // The lengths (`gen_bitlen`).
    let mut counts = [0_u16; MAX_BITS + 1];
    let mut overflow = 0_isize;
    tree[heap[heap_max]].len = 0;
    for &n in &heap[heap_max + 1..] {
        let mut bits = usize::from(tree[usize::from(tree[n].len)].len) + 1;
        if bits > max_length {
            bits = max_length;
            overflow += 1;
        }
        tree[n].len = bits as u16;
        if n > max_code || n >= elements {
            continue;
        }
        counts[bits] += 1;
        let more = if n >= extra_base {
            usize::from(extra[n - extra_base])
        } else {
            0
        };
        let count = tree[n].value as isize;
        size += count * (bits + more) as isize;
        if let Some(fixed) = fixed {
            fixed_size += count * (usize::from(fixed[n].len) + more) as isize;
        }
    }
    if overflow > 0 {
        while overflow > 0 {
            let mut bits = max_length - 1;
            while counts[bits] == 0 {
                bits -= 1;
            }
            counts[bits] -= 1;
            counts[bits + 1] += 2;
            counts[max_length] -= 1;
            overflow -= 2;
        }
        let mut h = HEAP_SIZE;
        for bits in (1..=max_length).rev() {
            let mut n = counts[bits];
            while n != 0 {
                h -= 1;
                let m = heap[h];
                if m > max_code {
                    continue;
                }
                if usize::from(tree[m].len) != bits {
                    size += (bits as isize - tree[m].len as isize) * tree[m].value as isize;
                    tree[m].len = bits as u16;
                }
                n -= 1;
            }
        }
    }
    assign_codes(tree, max_code, &counts);
    Built {
        max_code,
        size: size.max(0) as usize,
        fixed_size: fixed_size.max(0) as usize,
    }
}

/// Walks a tree's lengths as runs: `(code, extra value, extra bits)` for each.
fn length_runs(tree: &[Code], max_code: usize, mut each: impl FnMut(usize, usize, usize)) {
    let mut previous = None;
    let mut next = Some(tree[0].len);
    let mut count = 0;
    let (mut most, mut least) = if tree[0].len == 0 { (138, 3) } else { (7, 4) };
    for n in 0..=max_code {
        let current = next.unwrap_or(0);
        next = (n < max_code).then(|| tree[n + 1].len);
        count += 1;
        if count < most && next == Some(current) {
            continue;
        }
        let len = usize::from(current);
        if count < least {
            for _ in 0..count {
                each(len, 0, 0);
            }
        } else if len != 0 {
            if previous != Some(current) {
                each(len, 0, 0);
                count -= 1;
            }
            each(16, count - 3, 2);
        } else if count <= 10 {
            each(17, count - 3, 3);
        } else {
            each(18, count - 11, 7);
        }
        count = 0;
        previous = Some(current);
        (most, least) = if next == Some(0) {
            (138, 3)
        } else if next == Some(current) {
            (6, 3)
        } else {
            (7, 4)
        };
    }
}

/// Packs jar entries; its tables are kept from one to the next.
pub struct Deflater {
    fixed: Fixed,
    head: Vec<u32>,
    prev: Vec<u32>,
    /// A distance (0 for a byte as it is) and the byte, or a length less three.
    symbols: Vec<(u16, u8)>,
    literals: [Code; HEAP_SIZE],
    distances: [Code; 2 * D_CODES + 1],
}

impl Default for Deflater {
    fn default() -> Self {
        Self {
            fixed: Fixed::new(),
            head: vec![0; HASHES],
            prev: vec![0; WINDOW],
            symbols: Vec::with_capacity(BLOCK_SYMBOLS),
            literals: [Code::default(); HEAP_SIZE],
            distances: [Code::default(); 2 * D_CODES + 1],
        }
    }
}

impl Deflater {
    /// `data` as one raw deflate stream.
    pub fn pack(&mut self, data: &[u8]) -> Vec<u8> {
        // Positions are kept as zlib's window has them: they start again 32 KB lower each
        // time the window slides (`base`), and position 0 is never a repeat's start.
        self.head.fill(0);
        self.prev.fill(0);
        self.start_block();
        let mut bits = Bits {
            out: Vec::with_capacity(data.len() / 2 + 64),
            held: 0,
            count: 0,
        };
        let mut base = 0;
        let mut at = 0;
        let mut block_start = 0;
        let mut length = MIN_MATCH - 1;
        let mut start = 0;
        let mut waiting = false;
        loop {
            // What the window holds: 64 KB, less what slid out.
            let mut end = data.len().min(base + 2 * WINDOW);
            if end - at < MIN_LOOKAHEAD {
                if at - base >= WINDOW + MAX_DISTANCE {
                    base += WINDOW;
                    // `start` moves with the window, below zero when it slid out.
                    for place in self.head.iter_mut().chain(self.prev.iter_mut()) {
                        *place = place.saturating_sub(WINDOW as u32);
                    }
                }
                end = data.len().min(base + 2 * WINDOW);
                if at == end {
                    break;
                }
            }
            let ahead = end - at;
            let mut candidate = 0;
            if ahead >= MIN_MATCH {
                candidate = self.insert(data, at, base);
            }
            let (before, before_start) = (length, start);
            length = MIN_MATCH - 1;
            if candidate != 0 && before < MAX_LAZY && at - base - candidate <= MAX_DISTANCE {
                (length, start) = self.longest(&data[..end], at, base, candidate, before, start);
                if length == MIN_MATCH && at - start > TOO_FAR {
                    length = MIN_MATCH - 1;
                }
            }
            if before >= MIN_MATCH && length <= before {
                let last_insert = at + ahead - MIN_MATCH;
                let full = self.count(at - 1 - before_start, before - MIN_MATCH);
                for _ in 0..before - 2 {
                    at += 1;
                    if at <= last_insert {
                        self.insert(data, at, base);
                    }
                }
                at += 1;
                waiting = false;
                length = MIN_MATCH - 1;
                if full {
                    self.end_block(&mut bits, data, block_start, at, base, false);
                    block_start = at;
                }
            } else {
                if waiting && self.count(0, usize::from(data[at - 1])) {
                    self.end_block(&mut bits, data, block_start, at, base, false);
                    block_start = at;
                }
                waiting = true;
                at += 1;
            }
        }
        if waiting {
            self.count(0, usize::from(data[at - 1]));
        }
        self.end_block(&mut bits, data, block_start, at, base, true);
        bits.whole_byte();
        bits.out
    }

    /// Remembers the three bytes at `at` and gives where they were last, in the window.
    fn insert(&mut self, data: &[u8], at: usize, base: usize) -> usize {
        let hash = ((usize::from(data[at]) << 10)
            ^ (usize::from(data[at + 1]) << 5)
            ^ usize::from(data[at + 2]))
            & (HASHES - 1);
        let place = at - base;
        let last = self.head[hash];
        self.prev[place & WINDOW_MASK] = last;
        self.head[hash] = place as u32;
        last as usize
    }

    /// The longest repeat of what is at `at` (`longest_match`): its length and where it
    /// starts, or the length and start given when nothing is longer.
    fn longest(
        &self,
        data: &[u8],
        at: usize,
        base: usize,
        mut candidate: usize,
        before: usize,
        mut start: usize,
    ) -> (usize, usize) {
        let ahead = data.len() - at;
        let place = at - base;
        let limit = place.saturating_sub(MAX_DISTANCE);
        let mut chain = if before >= GOOD_LENGTH {
            MAX_CHAIN >> 2
        } else {
            MAX_CHAIN
        };
        let nice = NICE_LENGTH.min(ahead);
        let scan = &data[at..(at + MAX_MATCH).min(data.len())];
        let mut best = before;
        loop {
            let from = base + candidate;
            // The byte that would make it longer is looked at first.
            if data.get(from + best) == scan.get(best) || best >= scan.len() {
                let found = scan
                    .iter()
                    .zip(&data[from..])
                    .take_while(|(a, b)| a == b)
                    .count();
                if found > best {
                    start = from;
                    best = found;
                    if found >= nice {
                        break;
                    }
                }
            }
            candidate = self.prev[candidate & WINDOW_MASK] as usize;
            chain -= 1;
            if candidate <= limit || chain == 0 {
                break;
            }
        }
        (best.min(ahead), start)
    }

    fn start_block(&mut self) {
        self.symbols.clear();
        self.literals.fill(Code::default());
        self.distances.fill(Code::default());
        self.literals[END_BLOCK].value = 1;
    }

    /// Adds a symbol to the block; true once the block is full.
    fn count(&mut self, distance: usize, value: usize) -> bool {
        self.symbols.push((distance as u16, value as u8));
        if distance == 0 {
            self.literals[value].value += 1;
        } else {
            let length = usize::from(self.fixed.length_code[value]);
            self.literals[length + LITERALS + 1].value += 1;
            self.distances[self.fixed.distance_code(distance - 1)].value += 1;
        }
        self.symbols.len() == BLOCK_SYMBOLS
    }

    /// Writes the block in the shortest of the three ways (`_tr_flush_block`).
    fn end_block(
        &mut self,
        bits: &mut Bits,
        data: &[u8],
        from: usize,
        to: usize,
        base: usize,
        last: bool,
    ) {
        let last = usize::from(last);
        let literals = build_tree(
            &mut self.literals,
            L_CODES,
            &LENGTH_EXTRA,
            LITERALS + 1,
            MAX_BITS,
            Some(&self.fixed.literals),
        );
        let distances = build_tree(
            &mut self.distances,
            D_CODES,
            &DISTANCE_EXTRA,
            0,
            MAX_BITS,
            Some(&self.fixed.distances),
        );
        let mut lengths = [Code::default(); 2 * BL_CODES + 1];
        length_runs(&self.literals, literals.max_code, |code, _, _| {
            lengths[code].value += 1;
        });
        length_runs(&self.distances, distances.max_code, |code, _, _| {
            lengths[code].value += 1;
        });
        let of_lengths = build_tree(&mut lengths, BL_CODES, &BL_EXTRA, 0, 7, None);
        let mut shown = BL_CODES - 1;
        while shown >= 3 && lengths[BL_ORDER[shown]].len == 0 {
            shown -= 1;
        }
        let own = literals.size + distances.size + of_lengths.size + 3 * (shown + 1) + 5 + 5 + 4;
        let fixed = (literals.fixed_size + distances.fixed_size + 10) >> 3;
        let shortest = ((own + 10) >> 3).min(fixed);
        if to - from + 4 <= shortest && from >= base {
            bits.put(last, 3);
            bits.whole_byte();
            let size = (to - from) as u16;
            bits.out.extend_from_slice(&size.to_le_bytes());
            bits.out.extend_from_slice(&(!size).to_le_bytes());
            bits.out.extend_from_slice(&data[from..to]);
        } else if fixed == shortest {
            bits.put((1 << 1) + last, 3);
            self.write(bits, &self.fixed.literals, &self.fixed.distances);
        } else {
            bits.put((2 << 1) + last, 3);
            bits.put(literals.max_code - 256, 5);
            bits.put(distances.max_code, 5);
            bits.put(shown - 3, 4);
            for code in &BL_ORDER[..=shown] {
                bits.put(usize::from(lengths[*code].len), 3);
            }
            for (tree, max_code) in [
                (&self.literals[..], literals.max_code),
                (&self.distances[..], distances.max_code),
            ] {
                length_runs(tree, max_code, |code, value, extra| {
                    bits.code(lengths[code]);
                    bits.put(value, extra);
                });
            }
            self.write(bits, &self.literals, &self.distances);
        }
        self.start_block();
    }

    fn write(&self, bits: &mut Bits, literals: &[Code], distances: &[Code]) {
        for (distance, value) in &self.symbols {
            let value = usize::from(*value);
            if *distance == 0 {
                bits.code(literals[value]);
                continue;
            }
            let code = usize::from(self.fixed.length_code[value]);
            bits.code(literals[code + LITERALS + 1]);
            let extra = usize::from(LENGTH_EXTRA[code]);
            if extra != 0 {
                bits.put(value - self.fixed.length_base[code], extra);
            }
            let distance = usize::from(*distance) - 1;
            let code = self.fixed.distance_code(distance);
            bits.code(distances[code]);
            let extra = usize::from(DISTANCE_EXTRA[code]);
            if extra != 0 {
                bits.put(distance - self.fixed.distance_base[code], extra);
            }
        }
        bits.code(literals[END_BLOCK]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha1::Digest as _;
    use std::io::Read as _;

    /// Bytes under `spread`, with `repeats` of 100 steps copying what came before.
    fn sample(size: usize, spread: u32, repeats: u32) -> Vec<u8> {
        let mut seed = 12_345_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            seed
        };
        let mut out: Vec<u8> = Vec::new();
        while out.len() < size {
            let value = next() >> 16;
            if out.len() > 300 && value % 100 < repeats {
                let back = 1 + (next() >> 8) as usize % out.len().min(40_000);
                for _ in 0..3 + (next() >> 16) % 300 {
                    out.push(out[out.len() - back]);
                }
            } else {
                out.push((value % spread) as u8);
            }
        }
        out.truncate(size);
        out
    }

    /// The hashes of what zlib 1.3 makes at level 6 of the same bytes: stored, known and
    /// own trees, several blocks and a window that slides.
    #[test]
    fn packs_as_zlib_does() {
        let mut deflater = Deflater::default();
        for (size, spread, repeats, expected) in [
            (0, 1, 0, "688934845f22049cb14668832efa33d45013b6b9"),
            (1, 9, 0, "f51695bfc5a3ebf4f1a212df64e4bc917953871a"),
            (2, 9, 0, "96e6d4d192e31515807e6fb7e379f68eaa5ecb1b"),
            (261, 3, 0, "52b734dd65cecfa0e3829d8c860b3fc463ea3927"),
            (5000, 200, 10, "ff24806fbc3435bb680230938f41781d39d346a2"),
            (70000, 256, 0, "e43cb6dc1b9ebbd1533e2078fa853a8fae6920e0"),
            (200000, 40, 3, "0aae8d1eb9faf679a7d72abfeb9e01704b616ed8"),
            (400000, 256, 30, "2a362c3b74bd9df40834250a7fbe8ab6b511d6e9"),
            (300000, 2, 0, "f4fe51afc4ba582baa39e2d5143515d1b414bd98"),
            (65536, 1, 0, "542422714d7ce22b2a1db1b3bb3f8602ec485bbf"),
            (130000, 7, 60, "3899c018a420a253938db38305e8d00c89a6204d"),
        ] {
            let data = sample(size, spread, repeats);
            let packed = deflater.pack(&data);
            let mut back = Vec::new();
            flate2::read::DeflateDecoder::new(&packed[..])
                .read_to_end(&mut back)
                .unwrap();
            assert!(back == data, "{size} {spread} {repeats}");
            assert_eq!(
                hex::encode(sha1::Sha1::digest(&packed)),
                expected,
                "{size} {spread} {repeats}"
            );
        }
    }
}
