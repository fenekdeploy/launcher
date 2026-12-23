//! A save seen from above (the Worlds screen): the top block of each column
//! around the spawn, read from the save's region files and drawn as the
//! game's own maps are, a colour per block and lighter where the ground rises
//! to the north.
//!
//! Everything here comes from files a game, a mod or a download wrote, so it
//! is read with bounds: region files only through their header and the chunks
//! it names, each chunk at most [`CHUNK_BYTES`] packed and [`NBT_BYTES`]
//! unpacked, the NBT at most [`NBT_DEPTH`] deep and [`NBT_NODES`] tags, and
//! only the tags a map needs are kept. A chunk that does not read is left
//! blank; the picture is plain RGBA pixels written again as a PNG.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The blocks on each side of the map, centred on the spawn: 16 chunks.
pub const SIDE: i32 = 256;
/// A chunk as it is stored, at most (the game moves bigger ones out).
const CHUNK_BYTES: usize = 1024 * 1024;
/// A chunk's or `level.dat`'s NBT, unpacked, at most.
const NBT_BYTES: u64 = 4 * 1024 * 1024;
const NBT_DEPTH: usize = 24;
const NBT_NODES: usize = 200_000;
/// A `level.dat` as it is stored, at most.
const LEVEL_BYTES: u64 = 1024 * 1024;
/// The chunks that must read for a map to be worth showing.
const LEAST_CHUNKS: usize = 4;
/// The first data version whose packed arrays keep each value in one long
/// (20w17a, 1.16).
pub(super) const NON_SPANNING: i32 = 2529;
/// The first data version without the `Level` wrapper (21w43a, 1.18).
pub(super) const NO_LEVEL: i32 = 2844;

/// The map of the save in `dir` as a `data:image/png` URL, or none when it
/// has too little of its world around the spawn to show.
pub fn render(dir: &Path) -> Option<String> {
    use base64::Engine as _;
    let (spawn_x, spawn_z) = spawn(dir).unwrap_or((0, 0));
    let (left, top) = (spawn_x - SIDE / 2, spawn_z - SIDE / 2);
    let pixels = draw(dir, left, top, SIDE)?;
    let out = png_of(&pixels, SIDE)?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&out)
    ))
}

/// RGBA pixels of a square `side` pixels wide, as a PNG.
pub(super) fn png_of(pixels: &[u8], side: i32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side as u32, side as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(pixels).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// The RGBA pixels of the `side`² blocks from (`left`, `top`), or none when
/// fewer than [`LEAST_CHUNKS`] chunks read.
pub(super) fn draw(dir: &Path, left: i32, top: i32, side: i32) -> Option<Vec<u8>> {
    let (span, side) = (side, side as usize);
    // The top block of each column: its colour and height, none where no chunk read.
    let mut columns: Vec<Option<Column>> = vec![None; side * side];
    let (first_cx, first_cz) = (left.div_euclid(16), top.div_euclid(16));
    let (last_cx, last_cz) = (
        left.saturating_add(span - 1).div_euclid(16),
        top.saturating_add(span - 1).div_euclid(16),
    );
    let mut read = 0usize;
    // Each region file the map spans is opened once.
    let mut regions: Vec<((i32, i32), Option<Region>)> = Vec::new();
    for cz in first_cz..=last_cz {
        for cx in first_cx..=last_cx {
            let at = (cx.div_euclid(32), cz.div_euclid(32));
            let slot = match regions.iter().position(|(r, _)| *r == at) {
                Some(slot) => slot,
                None => {
                    regions.push((at, Region::open(dir, at.0, at.1)));
                    regions.len() - 1
                }
            };
            let Some(file) = regions[slot].1.as_mut() else {
                continue;
            };
            let Some(chunk) = file.chunk(cx.rem_euclid(32), cz.rem_euclid(32)) else {
                continue;
            };
            let Some(tops) = chunk_tops(&chunk) else {
                continue;
            };
            read += 1;
            for (i, column) in tops.into_iter().enumerate() {
                let (x, z) = (cx * 16 + (i % 16) as i32, cz * 16 + (i / 16) as i32);
                if (left..left + span).contains(&x) && (top..top + span).contains(&z) {
                    columns[(z - top) as usize * side + (x - left) as usize] = column;
                }
            }
        }
    }
    if read < LEAST_CHUNKS {
        return None;
    }
    let mut pixels = vec![0u8; side * side * 4];
    for z in 0..side {
        for x in 0..side {
            let Some(column) = columns[z * side + x] else {
                continue;
            };
            let north = z
                .checked_sub(1)
                .and_then(|n| columns[n * side + x])
                .map_or(column.height, |c| c.height);
            let shade = shade(column, north);
            let [r, g, b] = column.colour;
            let at = (z * side + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[
                (u16::from(r) * shade / 255) as u8,
                (u16::from(g) * shade / 255) as u8,
                (u16::from(b) * shade / 255) as u8,
                255,
            ]);
        }
    }
    Some(pixels)
}

/// How light a column is drawn, as the game's maps do: lighter where it is
/// higher than its northern neighbour, darker where lower; water by its depth.
fn shade(column: Column, north: i32) -> u16 {
    if let Some(depth) = column.depth {
        return match depth {
            0..=2 => 255,
            3..=6 => 220,
            _ => 180,
        };
    }
    match column.height.cmp(&north) {
        std::cmp::Ordering::Greater => 255,
        std::cmp::Ordering::Equal => 220,
        std::cmp::Ordering::Less => 180,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Column {
    colour: [u8; 3],
    height: i32,
    /// For water: how deep it is above the floor, where the chunk says.
    depth: Option<i32>,
}

/// The unpacked `level.dat` of the save in `dir`, bounded; none for a link.
pub(super) fn level(dir: &Path) -> Option<Vec<u8>> {
    packed_file(dir, Path::new("level.dat"))
}

/// `data/minecraft/world_gen_settings.dat`, unpacked: where the seed went from
/// `level.dat` in 26.1. Bounded as `level.dat` is.
pub(super) fn world_gen(dir: &Path) -> Option<Vec<u8>> {
    packed_file(dir, Path::new("data/minecraft/world_gen_settings.dat"))
}

/// A gzipped NBT file of the save in `dir`, unpacked; none for a link on the way, a
/// folder or a file past [`LEVEL_BYTES`].
fn packed_file(dir: &Path, relative: &Path) -> Option<Vec<u8>> {
    let file = super::saves::open_in(dir, relative).ok()??;
    if file.metadata().ok()?.len() > LEVEL_BYTES {
        return None;
    }
    let packed = crate::storage::plain::read_start(file, LEVEL_BYTES).ok()?;
    unpack(1, &packed)
}

/// What the save in `dir` says of the game that last wrote it: `Some(Some(n))`
/// its data version (`Data.DataVersion`, 1.9 and later), `Some(None)` a world
/// older than that, `None` a `level.dat` that cannot be read.
pub fn data_version(dir: &Path) -> Option<Option<i32>> {
    let bytes = level(dir)?;
    let root = nbt::parse(&bytes, &["Data"])?;
    let data = root.get("Data")?;
    Some(data.get("DataVersion").and_then(nbt::Tag::int))
}

/// When the game last saved the world in `dir` and its time of day then:
/// `Data.LastPlayed` (milliseconds since the epoch) and `Data.DayTime`, which
/// newer versions may keep elsewhere. The stop's game test reads it.
pub fn saved_at(dir: &Path) -> Option<(i64, Option<i64>)> {
    let bytes = level(dir)?;
    let root = nbt::parse(&bytes, &["Data"])?;
    let data = root.get("Data")?;
    let nbt::Tag::Number(last) = data.get("LastPlayed")? else {
        return None;
    };
    let time = match data.get("DayTime") {
        Some(nbt::Tag::Number(time)) => Some(*time),
        _ => None,
    };
    Some((*last, time))
}

/// The spawn in `level.dat`: `Data.SpawnX`/`SpawnZ`, or `Data.spawn.pos`
/// since 1.21.9.
pub(super) fn spawn(dir: &Path) -> Option<(i32, i32)> {
    let bytes = level(dir)?;
    let root = nbt::parse(&bytes, &["Data"])?;
    let data = root.get("Data")?;
    // The game's world ends 30 million blocks out: a crafted save's spawn past it is
    // brought to the edge, so sums on it never overflow.
    let edge = |v: i32| v.clamp(-WORLD_EDGE, WORLD_EDGE);
    if let (Some(x), Some(z)) = (
        data.get("SpawnX").and_then(nbt::Tag::int),
        data.get("SpawnZ").and_then(nbt::Tag::int),
    ) {
        return Some((edge(x), edge(z)));
    }
    let pos = data.get("spawn")?.get("pos")?.ints()?;
    Some((edge(*pos.first()?), edge(*pos.get(2)?)))
}

/// How far out the game's world goes, in blocks.
const WORLD_EDGE: i32 = 30_000_000;

/// The overworld's region folder: `dimensions/minecraft/overworld/region`
/// since 26.1, `region` in the save before.
pub(super) fn overworld(dir: &Path) -> std::path::PathBuf {
    let newer = dir
        .join("dimensions")
        .join("minecraft")
        .join("overworld")
        .join("region");
    if fs::symlink_metadata(&newer).is_ok_and(|m| m.is_dir()) {
        newer
    } else {
        dir.join("region")
    }
}

/// A region file (`r.<x>.<z>.mca`): its header of chunk places.
pub(super) struct Region {
    file: fs::File,
    len: u64,
    places: Vec<u8>,
}

impl Region {
    fn open(dir: &Path, x: i32, z: i32) -> Option<Self> {
        let path = overworld(dir).join(format!("r.{x}.{z}.mca"));
        Self::at(dir, path.strip_prefix(dir).ok()?)
    }

    /// The region file at `relative` in the world folder `dir`; none for a link on
    /// the way, a folder or a file too short for its header.
    pub(super) fn at(dir: &Path, relative: &Path) -> Option<Self> {
        let mut file = super::saves::open_in(dir, relative).ok()??;
        let len = file.metadata().ok()?.len();
        if len < 8192 {
            return None;
        }
        let mut places = vec![0; 4096];
        file.read_exact(&mut places).ok()?;
        Some(Self { file, len, places })
    }

    /// The NBT of chunk (`x`, `z`) of the region, unpacked; none when it is
    /// not there, lies outside the file, is too big or does not unpack.
    pub(super) fn chunk(&mut self, x: i32, z: i32) -> Option<Vec<u8>> {
        let at = 4 * (x + z * 32) as usize;
        let place = self.places.get(at..at + 4)?;
        let sector = u64::from(u32::from_be_bytes([0, place[0], place[1], place[2]]));
        let sectors = u64::from(place[3]);
        if sector < 2 || sectors == 0 {
            return None;
        }
        let start = sector * 4096;
        if start + 5 > self.len {
            return None;
        }
        self.file.seek(SeekFrom::Start(start)).ok()?;
        let mut head = [0u8; 5];
        self.file.read_exact(&mut head).ok()?;
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        // The length counts the compression byte; a chunk kept in its own
        // file (`.mcc`, the high bit) is not read.
        if !(2..=CHUNK_BYTES).contains(&length)
            || length as u64 > sectors * 4096
            || start + 4 + length as u64 > self.len
            || head[4] & 0x80 != 0
        {
            return None;
        }
        let mut packed = vec![0; length - 1];
        self.file.read_exact(&mut packed).ok()?;
        unpack(head[4], &packed)
    }
}

/// Bytes packed with gzip (1), zlib (2) or not at all (3), unpacked to at
/// most [`NBT_BYTES`]; other ways (LZ4, a mod's own) are not read.
fn unpack(how: u8, packed: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let read = match how {
        1 => flate2::read::GzDecoder::new(packed)
            .take(NBT_BYTES + 1)
            .read_to_end(&mut out),
        2 => flate2::read::ZlibDecoder::new(packed)
            .take(NBT_BYTES + 1)
            .read_to_end(&mut out),
        3 => {
            out.extend_from_slice(packed);
            Ok(out.len())
        }
        _ => return None,
    };
    (read.is_ok() && out.len() as u64 <= NBT_BYTES).then_some(out)
}

/// The top block of each of a chunk's 256 columns (index `z * 16 + x`), or
/// none when the chunk lacks what a map needs (not fully made yet, say).
fn chunk_tops(bytes: &[u8]) -> Option<Vec<Option<Column>>> {
    let root = nbt::parse(
        bytes,
        &[
            "DataVersion",
            "Level",
            "sections",
            "Heightmaps",
            "yPos",
            "Status",
        ],
    )?;
    let version = root.get("DataVersion").and_then(nbt::Tag::int).unwrap_or(0);
    if version >= NO_LEVEL || root.get("sections").is_some() {
        let min_y = root
            .get("yPos")
            .and_then(nbt::Tag::int)
            .map_or(-64, |s| s.saturating_mul(16));
        return modern_tops(
            &root,
            "sections",
            "block_states",
            "palette",
            "data",
            version,
            min_y,
        );
    }
    let level = root.get("Level")?;
    if level.get("Heightmaps").is_some() {
        return modern_tops(level, "Sections", "", "Palette", "BlockStates", version, 0);
    }
    legacy_tops(level)
}

/// Chunks since 1.13: block names in a palette per section, heights from the
/// `Heightmaps`. `states` names the compound the palette is in (since 1.18),
/// or is empty when it lies in the section itself.
#[allow(clippy::too_many_arguments)]
fn modern_tops(
    chunk: &nbt::Tag,
    sections: &str,
    states: &str,
    palette: &str,
    data: &str,
    version: i32,
    min_y: i32,
) -> Option<Vec<Option<Column>>> {
    let heightmaps = chunk.get("Heightmaps")?;
    let surface = heightmaps
        .get("MOTION_BLOCKING")
        .or_else(|| heightmaps.get("WORLD_SURFACE"))?
        .longs()?;
    let surface = unpack_heights(&surface, version)?;
    let floor = heightmaps
        .get("OCEAN_FLOOR")
        .and_then(nbt::Tag::longs)
        .and_then(|l| unpack_heights(&l, version));
    let mut by_y: Vec<(i32, Vec<[u8; 3]>, Vec<i64>)> = Vec::new();
    for section in chunk.get(sections)?.list()? {
        let Some(y) = section.get("Y").and_then(nbt::Tag::int) else {
            continue;
        };
        let holder = if states.is_empty() {
            section
        } else {
            match section.get(states) {
                Some(holder) => holder,
                None => continue,
            }
        };
        let Some(names) = holder.get(palette).and_then(nbt::Tag::list) else {
            continue;
        };
        let colours: Vec<[u8; 3]> = names
            .iter()
            .map(|entry| {
                entry
                    .get("Name")
                    .and_then(nbt::Tag::text)
                    .map_or(UNKNOWN, colour_of)
            })
            .collect();
        if colours.is_empty() || colours.len() > 4096 {
            continue;
        }
        let longs = holder
            .get(data)
            .and_then(nbt::Tag::longs)
            .unwrap_or_default();
        by_y.push((y, colours, longs));
    }
    let mut tops = Vec::with_capacity(256);
    for i in 0..256 {
        let height = surface[i];
        if height == 0 {
            tops.push(None);
            continue;
        }
        let y = min_y + i32::from(height) - 1;
        let colour = by_y
            .iter()
            .find(|(sy, _, _)| *sy == y.div_euclid(16))
            .and_then(|(_, colours, longs)| {
                let index = (y.rem_euclid(16) as usize * 16 + i / 16) * 16 + i % 16;
                block_at(colours, longs, index, version)
            });
        let Some(colour) = colour else {
            tops.push(None);
            continue;
        };
        let depth = (colour == WATER)
            .then(|| floor.as_ref().map(|f| i32::from(height) - i32::from(f[i])))
            .flatten();
        tops.push(Some(Column {
            colour,
            height: y,
            depth,
        }));
    }
    Some(tops)
}

/// The colour at `index` of a section from its palette and packed indices;
/// a palette of one needs none.
fn block_at(colours: &[[u8; 3]], longs: &[i64], index: usize, version: i32) -> Option<[u8; 3]> {
    if colours.len() == 1 {
        return colours.first().copied();
    }
    let bits = (usize::BITS - (colours.len() - 1).leading_zeros()).max(4) as usize;
    let value = packed(longs, index, bits, version >= NON_SPANNING)?;
    colours.get(value).copied()
}

/// Value `index` of `bits` bits from packed longs, each value in one long
/// (`whole`) or running on into the next.
pub(super) fn packed(longs: &[i64], index: usize, bits: usize, whole: bool) -> Option<usize> {
    if bits == 0 || bits > 32 {
        return None;
    }
    let mask = (1u64 << bits) - 1;
    if whole {
        let per = 64 / bits;
        let word = *longs.get(index / per)? as u64;
        return Some(((word >> ((index % per) * bits)) & mask) as usize);
    }
    let bit = index * bits;
    let (word, offset) = (bit / 64, bit % 64);
    let mut value = (*longs.get(word)? as u64) >> offset;
    if offset + bits > 64 {
        value |= (*longs.get(word + 1)? as u64) << (64 - offset);
    }
    Some((value & mask) as usize)
}

/// A heightmap's 256 heights; their width follows from the number of longs.
pub(super) fn unpack_heights(longs: &[i64], version: i32) -> Option<Vec<u16>> {
    let whole = version >= NON_SPANNING;
    let bits = (1..=16).find(|bits| {
        let needed = if whole {
            256usize.div_ceil(64 / bits)
        } else {
            (256 * bits).div_ceil(64)
        };
        needed == longs.len()
    })?;
    (0..256)
        .map(|i| packed(longs, i, bits, whole).map(|v| v as u16))
        .collect()
}

/// Chunks before 1.13: numeric block ids, heights in `HeightMap`.
fn legacy_tops(level: &nbt::Tag) -> Option<Vec<Option<Column>>> {
    let heights = level.get("HeightMap")?.ints()?;
    if heights.len() != 256 {
        return None;
    }
    let mut by_y: Vec<(i32, &[u8])> = Vec::new();
    for section in level.get("Sections")?.list()? {
        if let (Some(y), Some(blocks)) = (
            section.get("Y").and_then(nbt::Tag::int),
            section.get("Blocks").and_then(nbt::Tag::bytes),
        ) && blocks.len() == 4096
        {
            by_y.push((y, blocks));
        }
    }
    let mut tops = Vec::with_capacity(256);
    for (i, height) in heights.iter().enumerate() {
        // The lowest block in full daylight: the top block is under it; plants
        // and air above the ground are passed down to the first solid block.
        let mut y = height - 1;
        let mut found = None;
        while y >= 0 && found.is_none() {
            let id = by_y
                .iter()
                .find(|(sy, _)| *sy == y.div_euclid(16))
                .map_or(0, |(_, blocks)| {
                    blocks[(y.rem_euclid(16) as usize * 16 + i / 16) * 16 + i % 16]
                });
            found = legacy_colour(id);
            if found.is_none() {
                y -= 1;
            }
            if *height - y > 16 {
                break;
            }
        }
        tops.push(found.map(|colour| Column {
            colour,
            height: y,
            depth: None,
        }));
    }
    Some(tops)
}

const WATER: [u8; 3] = [64, 96, 196];
const UNKNOWN: [u8; 3] = [128, 128, 128];
/// [`UNKNOWN`] as [`shade`] draws it: on high, level and low ground.
#[cfg(dev_tree)]
pub(super) const UNKNOWN_SHADES: [[u8; 3]; 3] = [[128, 128, 128], [110, 110, 110], [90, 90, 90]];

/// A block's colour on the map by its name, roughly as the game's maps
/// colour it.
fn colour_of(name: &str) -> [u8; 3] {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    const EXACT: [(&str, [u8; 3]); 21] = [
        ("grass_block", [104, 160, 64]),
        ("water", WATER),
        ("bubble_column", WATER),
        ("lava", [214, 92, 20]),
        ("sand", [218, 206, 150]),
        ("red_sand", [190, 104, 48]),
        ("gravel", [140, 132, 128]),
        ("clay", [160, 166, 180]),
        ("dirt", [134, 96, 66]),
        ("coarse_dirt", [120, 86, 58]),
        ("rooted_dirt", [134, 96, 66]),
        ("podzol", [110, 80, 40]),
        ("mycelium", [112, 96, 112]),
        ("mud", [70, 62, 60]),
        ("netherrack", [112, 40, 40]),
        ("end_stone", [220, 222, 160]),
        ("obsidian", [24, 20, 36]),
        ("bedrock", [80, 80, 80]),
        ("farmland", [120, 84, 52]),
        ("dirt_path", [148, 122, 70]),
        ("cherry_leaves", [226, 170, 190]),
    ];
    if let Some((_, colour)) = EXACT.iter().find(|(n, _)| *n == name) {
        return *colour;
    }
    const PARTS: [(&str, [u8; 3]); 21] = [
        ("water", WATER),
        ("seagrass", WATER),
        ("kelp", WATER),
        ("ice", [160, 190, 250]),
        ("snow", [244, 248, 250]),
        ("leaves", [56, 112, 40]),
        ("mangrove", [100, 70, 50]),
        ("_log", [104, 82, 50]),
        ("_wood", [104, 82, 50]),
        ("planks", [158, 128, 80]),
        ("sandstone", [216, 202, 148]),
        ("terracotta", [160, 92, 66]),
        ("deepslate", [80, 80, 86]),
        ("stone", [124, 124, 124]),
        ("andesite", [124, 124, 124]),
        ("diorite", [188, 188, 188]),
        ("granite", [150, 106, 90]),
        ("tuff", [108, 108, 98]),
        ("_ore", [124, 124, 124]),
        ("moss", [90, 120, 46]),
        ("pumpkin", [214, 128, 30]),
    ];
    PARTS
        .iter()
        .find(|(part, _)| name.contains(part))
        .map_or(UNKNOWN, |(_, colour)| *colour)
}

/// The colour of a numeric block id before 1.13; none for air and plants
/// that the column is seen through.
fn legacy_colour(id: u8) -> Option<[u8; 3]> {
    Some(match id {
        0
        | 6
        | 30..=32
        | 37..=40
        | 50
        | 51
        | 55
        | 59
        | 63
        | 65
        | 66
        | 68..=70
        | 72
        | 75..=77
        | 83
        | 104
        | 105
        | 106
        | 111
        | 115
        | 141
        | 142
        | 143
        | 147
        | 148
        | 157
        | 171
        | 175 => {
            return None;
        }
        2 => [104, 160, 64],
        3 => [134, 96, 66],
        8 | 9 => WATER,
        10 | 11 => [214, 92, 20],
        12 => [218, 206, 150],
        13 => [140, 132, 128],
        17 | 162 => [104, 82, 50],
        18 | 161 => [56, 112, 40],
        24 | 128 | 179 => [216, 202, 148],
        5 | 53 | 85 | 126 | 134..=136 => [158, 128, 80],
        78 | 80 => [244, 248, 250],
        79 | 174 => [160, 190, 250],
        82 => [160, 166, 180],
        87 => [112, 40, 40],
        110 => [112, 96, 112],
        121 => [220, 222, 160],
        159 | 172 => [160, 92, 66],
        _ => UNKNOWN,
    })
}

/// Just enough NBT for a map: big-endian, the root a named compound, and of
/// the root only the tags asked for kept (the rest is passed over unread).
pub(super) mod nbt {
    use super::{NBT_DEPTH, NBT_NODES};

    #[derive(Debug, Clone, PartialEq)]
    pub enum Tag<'a> {
        Number(i64),
        Bytes(&'a [u8]),
        Text(&'a [u8]),
        List(Vec<Tag<'a>>),
        Compound(Vec<(&'a [u8], Tag<'a>)>),
        Ints(&'a [u8]),
        Longs(&'a [u8]),
        /// Floats, doubles and whatever a map has no use for.
        Other,
    }

    impl<'a> Tag<'a> {
        pub fn get(&self, key: &str) -> Option<&Tag<'a>> {
            match self {
                Tag::Compound(entries) => entries
                    .iter()
                    .find(|(k, _)| *k == key.as_bytes())
                    .map(|(_, v)| v),
                _ => None,
            }
        }

        pub fn int(&self) -> Option<i32> {
            match self {
                Tag::Number(n) => i32::try_from(*n).ok(),
                _ => None,
            }
        }

        pub fn text(&self) -> Option<&'a str> {
            match self {
                Tag::Text(bytes) => std::str::from_utf8(bytes).ok(),
                _ => None,
            }
        }

        pub fn bytes(&self) -> Option<&'a [u8]> {
            match self {
                Tag::Bytes(bytes) => Some(bytes),
                _ => None,
            }
        }

        pub fn list(&self) -> Option<&[Tag<'a>]> {
            match self {
                Tag::List(items) => Some(items),
                _ => None,
            }
        }

        pub fn ints(&self) -> Option<Vec<i32>> {
            match self {
                Tag::Ints(bytes) => Some(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
                        .collect(),
                ),
                _ => None,
            }
        }

        pub fn longs(&self) -> Option<Vec<i64>> {
            match self {
                Tag::Longs(bytes) => Some(
                    bytes
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .map(|b| {
                            i64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
                        })
                        .collect(),
                ),
                _ => None,
            }
        }
    }

    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
        nodes: usize,
    }

    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let end = self.at.checked_add(n)?;
            let slice = self.bytes.get(self.at..end)?;
            self.at = end;
            Some(slice)
        }

        fn u8(&mut self) -> Option<u8> {
            Some(self.take(1)?[0])
        }

        fn u16(&mut self) -> Option<u16> {
            let b = self.take(2)?;
            Some(u16::from_be_bytes([b[0], b[1]]))
        }

        fn i32(&mut self) -> Option<i32> {
            let b = self.take(4)?;
            Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        }

        /// A length that must fit in what is left at `width` bytes each.
        fn length(&mut self, width: usize) -> Option<usize> {
            let n = usize::try_from(self.i32()?).ok()?;
            (n.checked_mul(width)? <= self.bytes.len() - self.at).then_some(n)
        }

        fn name(&mut self) -> Option<&'a [u8]> {
            let n = self.u16()? as usize;
            self.take(n)
        }

        /// The payload of a tag of `kind`, kept when `keep`, else passed over.
        fn payload(&mut self, kind: u8, depth: usize, keep: bool) -> Option<Tag<'a>> {
            self.nodes += 1;
            if depth > NBT_DEPTH || self.nodes > NBT_NODES {
                return None;
            }
            Some(match kind {
                1 => Tag::Number(i64::from(self.take(1)?[0] as i8)),
                2 => Tag::Number(i64::from(self.u16()? as i16)),
                3 => Tag::Number(i64::from(self.i32()?)),
                4 => {
                    let b = self.take(8)?;
                    Tag::Number(i64::from_be_bytes([
                        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                    ]))
                }
                5 => {
                    self.take(4)?;
                    Tag::Other
                }
                6 => {
                    self.take(8)?;
                    Tag::Other
                }
                7 => {
                    let n = self.length(1)?;
                    Tag::Bytes(self.take(n)?)
                }
                8 => Tag::Text(self.name()?),
                9 => {
                    let item = self.u8()?;
                    let n = self.length(if item == 0 { 0 } else { 1 })?;
                    if item == 0 && n > 0 {
                        return None;
                    }
                    let mut items = Vec::new();
                    for _ in 0..n {
                        let tag = self.payload(item, depth + 1, keep)?;
                        if keep {
                            items.push(tag);
                        }
                    }
                    if keep { Tag::List(items) } else { Tag::Other }
                }
                10 => {
                    let mut entries = Vec::new();
                    loop {
                        let kind = self.u8()?;
                        if kind == 0 {
                            break;
                        }
                        let name = self.name()?;
                        let tag = self.payload(kind, depth + 1, keep)?;
                        if keep {
                            entries.push((name, tag));
                        }
                    }
                    if keep {
                        Tag::Compound(entries)
                    } else {
                        Tag::Other
                    }
                }
                11 => {
                    let n = self.length(4)?;
                    Tag::Ints(self.take(n * 4)?)
                }
                12 => {
                    let n = self.length(8)?;
                    Tag::Longs(self.take(n * 8)?)
                }
                _ => return None,
            })
        }
    }

    /// The root compound with only the tags named in `keep`; none when the
    /// bytes are not such NBT or pass a bound.
    pub fn parse<'a>(bytes: &'a [u8], keep: &[&str]) -> Option<Tag<'a>> {
        let mut reader = Reader {
            bytes,
            at: 0,
            nodes: 0,
        };
        if reader.u8()? != 10 {
            return None;
        }
        reader.name()?;
        let mut entries = Vec::new();
        loop {
            let kind = reader.u8()?;
            if kind == 0 {
                break;
            }
            let name = reader.name()?;
            let wanted = keep.iter().any(|k| k.as_bytes() == name);
            let tag = reader.payload(kind, 1, wanted)?;
            if wanted {
                entries.push((name, tag));
            }
        }
        Some(Tag::Compound(entries))
    }
}

#[cfg(test)]
#[path = "map_tests.rs"]
mod tests;
