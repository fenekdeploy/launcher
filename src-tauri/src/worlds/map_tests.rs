use std::io::Write as _;

use super::*;

/// NBT as the game writes it, for the tests.
enum N {
    Byte(i8),
    Int(i32),
    Long(i64),
    Text(&'static str),
    Bytes(Vec<u8>),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
    List(u8, Vec<N>),
    Compound(Vec<(&'static str, N)>),
}

impl N {
    fn kind(&self) -> u8 {
        match self {
            N::Byte(_) => 1,
            N::Int(_) => 3,
            N::Long(_) => 4,
            N::Bytes(_) => 7,
            N::Text(_) => 8,
            N::List(..) => 9,
            N::Compound(_) => 10,
            N::Ints(_) => 11,
            N::Longs(_) => 12,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            N::Byte(b) => out.push(*b as u8),
            N::Int(i) => out.extend_from_slice(&i.to_be_bytes()),
            N::Long(l) => out.extend_from_slice(&l.to_be_bytes()),
            N::Text(t) => {
                out.extend_from_slice(&(t.len() as u16).to_be_bytes());
                out.extend_from_slice(t.as_bytes());
            }
            N::Bytes(b) => {
                out.extend_from_slice(&(b.len() as i32).to_be_bytes());
                out.extend_from_slice(b);
            }
            N::Ints(v) => {
                out.extend_from_slice(&(v.len() as i32).to_be_bytes());
                v.iter()
                    .for_each(|i| out.extend_from_slice(&i.to_be_bytes()));
            }
            N::Longs(v) => {
                out.extend_from_slice(&(v.len() as i32).to_be_bytes());
                v.iter()
                    .for_each(|i| out.extend_from_slice(&i.to_be_bytes()));
            }
            N::List(kind, items) => {
                out.push(*kind);
                out.extend_from_slice(&(items.len() as i32).to_be_bytes());
                items.iter().for_each(|item| item.write(out));
            }
            N::Compound(entries) => {
                for (name, tag) in entries {
                    out.push(tag.kind());
                    N::Text(name).write(out);
                    tag.write(out);
                }
                out.push(0);
            }
        }
    }

    /// As a file's root: a compound with an empty name.
    fn root(self) -> Vec<u8> {
        let mut out = vec![10, 0, 0];
        self.write(&mut out);
        out
    }
}

/// Values of `bits` bits packed as the game packs them since 1.16, or before.
fn pack(values: &[u64], bits: usize, whole: bool) -> Vec<i64> {
    if whole {
        let per = 64 / bits;
        return values
            .chunks(per)
            .map(|c| {
                c.iter()
                    .enumerate()
                    .fold(0u64, |w, (i, v)| w | (v << (i * bits))) as i64
            })
            .collect();
    }
    let mut longs = vec![0u64; (values.len() * bits).div_ceil(64)];
    for (i, v) in values.iter().enumerate() {
        let bit = i * bits;
        longs[bit / 64] |= v << (bit % 64);
        if bit % 64 + bits > 64 {
            longs[bit / 64 + 1] |= v >> (64 - bit % 64);
        }
    }
    longs.into_iter().map(|w| w as i64).collect()
}

/// Indices of a section's 4096 blocks: `pick(x, y, z)`.
fn blocks(pick: impl Fn(usize, usize, usize) -> u64) -> Vec<u64> {
    (0..4096)
        .map(|i| pick(i % 16, i / 256, (i / 16) % 16))
        .collect()
}

/// A 1.18+ chunk: grass at y 64 in the west half, water at y 62 over a floor
/// at 57 in the east half.
fn modern_chunk() -> Vec<u8> {
    let section = |y: i8, names: [&'static str; 2], data: Vec<i64>| {
        N::Compound(vec![
            ("Y", N::Byte(y)),
            (
                "block_states",
                N::Compound(vec![
                    (
                        "palette",
                        N::List(
                            10,
                            names
                                .iter()
                                .map(|n| N::Compound(vec![("Name", N::Text(n))]))
                                .collect(),
                        ),
                    ),
                    ("data", N::Longs(data)),
                ]),
            ),
        ])
    };
    let water = pack(&blocks(|x, y, _| u64::from(x >= 8 && y == 14)), 4, true);
    let grass = pack(&blocks(|x, y, _| u64::from(x < 8 && y == 0)), 4, true);
    let heights = |west: u64, east: u64| {
        let values: Vec<u64> = (0..256)
            .map(|i| if i % 16 < 8 { west } else { east })
            .collect();
        N::Longs(pack(&values, 9, true))
    };
    N::Compound(vec![
        ("DataVersion", N::Int(3953)),
        ("yPos", N::Int(-4)),
        ("Status", N::Text("minecraft:full")),
        // Passed over: a map needs none of it.
        (
            "block_entities",
            N::List(
                10,
                vec![N::Compound(vec![("id", N::Text("minecraft:chest"))])],
            ),
        ),
        (
            "sections",
            N::List(
                10,
                vec![
                    section(3, ["minecraft:air", "minecraft:water"], water),
                    section(4, ["minecraft:air", "minecraft:grass_block"], grass),
                    // A section of one block needs no data.
                    N::Compound(vec![
                        ("Y", N::Byte(5)),
                        (
                            "block_states",
                            N::Compound(vec![(
                                "palette",
                                N::List(
                                    10,
                                    vec![N::Compound(vec![("Name", N::Text("minecraft:air"))])],
                                ),
                            )]),
                        ),
                    ]),
                ],
            ),
        ),
        (
            "Heightmaps",
            N::Compound(vec![
                ("MOTION_BLOCKING", heights(64 + 65, 62 + 65)),
                ("OCEAN_FLOOR", heights(64 + 65, 57 + 65)),
            ]),
        ),
    ])
    .root()
}

/// A 1.12 chunk: sand at y 70 under a flower at y 71 (seen through).
fn legacy_chunk() -> Vec<u8> {
    let mut ids = vec![0u8; 4096];
    for i in 0..256 {
        ids[6 * 256 + i] = 12;
        ids[7 * 256 + i] = 38;
    }
    N::Compound(vec![(
        "Level",
        N::Compound(vec![
            ("HeightMap", N::Ints(vec![72; 256])),
            (
                "Sections",
                N::List(
                    10,
                    vec![N::Compound(vec![
                        ("Y", N::Byte(4)),
                        ("Blocks", N::Bytes(ids)),
                    ])],
                ),
            ),
        ]),
    )])
    .root()
}

/// A region file with `chunk` at each of `places` (x, z within the region),
/// zlib-packed.
fn region(places: &[(i32, i32)], chunk: &[u8]) -> Vec<u8> {
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(chunk).unwrap();
    let packed = packed.finish().unwrap();
    let sectors = (packed.len() + 5).div_ceil(4096);
    let mut file = vec![0u8; 8192];
    for (n, (x, z)) in places.iter().enumerate() {
        let sector = 2 + n * sectors;
        let at = 4 * (*x + *z * 32) as usize;
        file[at..at + 3].copy_from_slice(&(sector as u32).to_be_bytes()[1..]);
        file[at + 3] = sectors as u8;
        file.resize(sector * 4096, 0);
        file.extend_from_slice(&((packed.len() + 1) as u32).to_be_bytes());
        file.push(2);
        file.extend_from_slice(&packed);
    }
    file.resize(file.len().div_ceil(4096) * 4096, 0);
    file
}

fn level(spawn: N) -> Vec<u8> {
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed
        .write_all(&N::Compound(vec![("Data", spawn)]).root())
        .unwrap();
    packed.finish().unwrap()
}

/// A save with `region` as `r.0.0.mca` and the spawn at (`x`, `z`).
fn save(region: &[u8], x: i32, z: i32) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("region")).unwrap();
    fs::write(dir.path().join("region/r.0.0.mca"), region).unwrap();
    let spawn = N::Compound(vec![("SpawnX", N::Int(x)), ("SpawnZ", N::Int(z))]);
    fs::write(dir.path().join("level.dat"), level(spawn)).unwrap();
    dir
}

/// The pixels of a map's data URL.
fn pixels(url: &str) -> Vec<u8> {
    use base64::Engine as _;
    let png = base64::engine::general_purpose::STANDARD
        .decode(url.strip_prefix("data:image/png;base64,").unwrap())
        .unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut out = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut out).unwrap();
    assert_eq!((info.width, info.height), (SIDE as u32, SIDE as u32));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    out
}

/// The pixel of block (`x`, `z`) on a map centred on (`cx`, `cz`).
fn at(pixels: &[u8], x: i32, z: i32, cx: i32, cz: i32) -> [u8; 4] {
    let (px, pz) = (x - (cx - SIDE / 2), z - (cz - SIDE / 2));
    let i = (pz * SIDE + px) as usize * 4;
    pixels[i..i + 4].try_into().unwrap()
}

fn shaded(colour: [u8; 3], shade: u16) -> [u8; 4] {
    let [r, g, b] = colour.map(|c| (u16::from(c) * shade / 255) as u8);
    [r, g, b, 255]
}

const ALL_FOUR: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];

#[test]
fn a_save_is_drawn_from_above_around_its_spawn() {
    let dir = save(&region(&ALL_FOUR, &modern_chunk()), 16, 16);
    let map = pixels(&render(dir.path()).unwrap());
    let grass = colour_of("minecraft:grass_block");
    // The first row of the chunks has nothing to the north: drawn level.
    assert_eq!(at(&map, 0, 0, 16, 16), shaded(grass, 220));
    assert_eq!(at(&map, 3, 5, 16, 16), shaded(grass, 220));
    // Water 5 deep, by its depth.
    assert_eq!(at(&map, 8, 3, 16, 16), shaded(WATER, 220));
    assert_eq!(at(&map, 31, 31, 16, 16), shaded(WATER, 220));
    // No chunk there: nothing drawn.
    assert_eq!(at(&map, -1, 0, 16, 16), [0; 4]);
    assert_eq!(at(&map, 32, 0, 16, 16), [0; 4]);
}

#[test]
fn a_26_1_save_is_drawn_from_its_overworld_folder() {
    let dir = tempfile::tempdir().unwrap();
    let region_dir = dir.path().join("dimensions/minecraft/overworld/region");
    fs::create_dir_all(&region_dir).unwrap();
    fs::write(
        region_dir.join("r.0.0.mca"),
        region(&ALL_FOUR, &modern_chunk()),
    )
    .unwrap();
    let spawn = N::Compound(vec![(
        "spawn",
        N::Compound(vec![("pos", N::Ints(vec![16, 64, 16]))]),
    )]);
    fs::write(dir.path().join("level.dat"), level(spawn)).unwrap();
    let map = pixels(&render(dir.path()).unwrap());
    let grass = colour_of("minecraft:grass_block");
    assert_eq!(at(&map, 0, 0, 16, 16), shaded(grass, 220));
}

#[test]
fn ground_rising_to_the_north_is_lighter() {
    let column = |height| Column {
        colour: [100; 3],
        height,
        depth: None,
    };
    assert_eq!(shade(column(65), 64), 255);
    assert_eq!(shade(column(64), 64), 220);
    assert_eq!(shade(column(63), 64), 180);
    let water = |depth| Column {
        depth: Some(depth),
        ..column(62)
    };
    assert_eq!(
        (shade(water(1), 0), shade(water(5), 0), shade(water(20), 0)),
        (255, 220, 180)
    );
}

#[test]
fn the_spawn_comes_from_either_way_level_dat_tells_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("level.dat");
    fs::write(
        &path,
        level(N::Compound(vec![
            ("SpawnX", N::Int(-300)),
            ("SpawnZ", N::Int(41)),
        ])),
    )
    .unwrap();
    assert_eq!(spawn(dir.path()), Some((-300, 41)));
    let newer = N::Compound(vec![(
        "spawn",
        N::Compound(vec![("pos", N::Ints(vec![7, 70, -9]))]),
    )]);
    fs::write(&path, level(newer)).unwrap();
    assert_eq!(spawn(dir.path()), Some((7, -9)));
    for junk in [b"not gzip".to_vec(), Vec::new(), level(N::Compound(vec![]))] {
        fs::write(&path, junk).unwrap();
        assert_eq!(spawn(dir.path()), None);
    }
}

#[test]
fn level_dat_tells_when_the_world_was_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("level.dat");
    let saved = N::Compound(vec![
        ("LastPlayed", N::Long(1_794_000_000_123)),
        ("DayTime", N::Long(4242)),
    ]);
    fs::write(&path, level(saved)).unwrap();
    assert_eq!(saved_at(dir.path()), Some((1_794_000_000_123, Some(4242))));
    // A version that keeps its time elsewhere.
    fs::write(&path, level(N::Compound(vec![("LastPlayed", N::Long(7))]))).unwrap();
    assert_eq!(saved_at(dir.path()), Some((7, None)));
    for junk in [
        b"not gzip".to_vec(),
        level(N::Compound(vec![])),
        level(N::Compound(vec![("LastPlayed", N::Text("soon"))])),
    ] {
        fs::write(&path, junk).unwrap();
        assert_eq!(saved_at(dir.path()), None);
    }
}

#[test]
fn chunks_before_1_13_are_seen_through_their_plants() {
    let dir = save(&region(&ALL_FOUR, &legacy_chunk()), 16, 16);
    let map = pixels(&render(dir.path()).unwrap());
    assert_eq!(
        at(&map, 5, 0, 16, 16),
        shaded(legacy_colour(12).unwrap(), 220)
    );
    assert_eq!(legacy_colour(38), None);
}

#[test]
fn chunks_of_1_13_to_1_17_keep_them_under_level_and_pack_across_longs() {
    let values: Vec<u64> = (0..256).map(|i| (i % 300) as u64).collect();
    let spanning = pack(&values, 9, false);
    assert_eq!(spanning.len(), 36);
    let heights = unpack_heights(&spanning, 1976).unwrap();
    assert_eq!(
        heights.iter().map(|h| u64::from(*h)).collect::<Vec<_>>(),
        values
    );
    let whole = pack(&values, 9, true);
    assert_eq!(whole.len(), 37);
    assert_eq!(unpack_heights(&whole, 2586).unwrap(), heights);
    assert_eq!(unpack_heights(&whole[..30], 2586), None);

    let stone = pack(&blocks(|_, y, _| u64::from(y == 3)), 4, false);
    let chunk = N::Compound(vec![
        ("DataVersion", N::Int(1976)),
        (
            "Level",
            N::Compound(vec![
                (
                    "Heightmaps",
                    N::Compound(vec![(
                        "MOTION_BLOCKING",
                        N::Longs(pack(&[4; 256], 9, false)),
                    )]),
                ),
                (
                    "Sections",
                    N::List(
                        10,
                        vec![N::Compound(vec![
                            ("Y", N::Byte(0)),
                            (
                                "Palette",
                                N::List(
                                    10,
                                    vec![
                                        N::Compound(vec![("Name", N::Text("minecraft:air"))]),
                                        N::Compound(vec![("Name", N::Text("minecraft:stone"))]),
                                    ],
                                ),
                            ),
                            ("BlockStates", N::Longs(stone)),
                        ])],
                    ),
                ),
            ]),
        ),
    ])
    .root();
    let tops = chunk_tops(&chunk).unwrap();
    assert!(tops.iter().all(|t| *t
        == Some(Column {
            colour: colour_of("minecraft:stone"),
            height: 3,
            depth: None
        })));
}

#[test]
fn blocks_take_the_colour_of_their_kind() {
    assert_eq!(
        colour_of("minecraft:oak_leaves"),
        colour_of("minecraft:birch_leaves")
    );
    assert_eq!(
        colour_of("minecraft:cherry_log"),
        colour_of("minecraft:oak_log")
    );
    assert_ne!(
        colour_of("minecraft:cherry_leaves"),
        colour_of("minecraft:oak_leaves")
    );
    assert_eq!(
        colour_of("minecraft:deepslate_iron_ore"),
        colour_of("minecraft:deepslate")
    );
    assert_eq!(
        colour_of("create:andesite_casing"),
        colour_of("minecraft:andesite")
    );
    assert_eq!(colour_of(""), UNKNOWN);
    assert_eq!(colour_of("\u{202e}<script>"), UNKNOWN);
}

#[test]
fn too_little_of_a_world_is_no_map() {
    let dir = save(&region(&ALL_FOUR[..3], &modern_chunk()), 16, 16);
    assert_eq!(render(dir.path()), None);
    // Far from the spawn the chunks are not on the map.
    let dir = save(&region(&ALL_FOUR, &modern_chunk()), 5000, 5000);
    assert_eq!(render(dir.path()), None);
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(render(empty.path()), None);
}

#[test]
fn junk_regions_and_chunks_draw_nothing() {
    let good = region(&ALL_FOUR, &modern_chunk());
    let mut junk: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0xff; 8192],
        vec![0xff; 20_000],
        (0..40_000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect(),
        good[..9000].to_vec(),
    ];
    // Each chunk 4 GiB long, or packed with LZ4, or kept in its own file.
    for (byte, value) in [(8192, 0x7f), (8196, 4), (8196, 0x82)] {
        let mut bad = good.clone();
        bad[byte] = value;
        for n in 1..4 {
            let at = 8192 + n * 4096 * usize::from(good[3]);
            bad[at + byte - 8192] = value;
        }
        junk.push(bad);
    }
    for (n, bytes) in junk.iter().enumerate() {
        let dir = save(bytes, 16, 16);
        assert_eq!(render(dir.path()), None, "junk region {n}");
    }

    // NBT that is not, or passes a bound.
    let deep = {
        let mut out = vec![10, 0, 0];
        for _ in 0..1000 {
            out.extend_from_slice(&[10, 0, 1, b'a']);
        }
        out
    };
    let wide = {
        let mut out = vec![10, 0, 0, 9, 0, 1, b'a', 10];
        out.extend_from_slice(&i32::MAX.to_be_bytes());
        out
    };
    let many = {
        let mut out = vec![10, 0, 0, 9, 0, 1, b'a', 1];
        out.extend_from_slice(&1_000_000i32.to_be_bytes());
        out.extend(std::iter::repeat_n(0, 1_000_000));
        out.push(0);
        out
    };
    let negative = {
        let mut out = vec![10, 0, 0, 12, 0, 1, b'a'];
        out.extend_from_slice(&(-1i32).to_be_bytes());
        out
    };
    let empties = {
        let mut out = vec![10, 0, 0, 9, 0, 1, b'a', 0];
        out.extend_from_slice(&5i32.to_be_bytes());
        out.push(0);
        out
    };
    for (name, bytes) in [
        ("deep", deep),
        ("wide", wide),
        ("many", many),
        ("negative", negative),
        ("empties", empties),
        ("text", b"hello".to_vec()),
        ("cut", modern_chunk()[..200].to_vec()),
    ] {
        assert_eq!(nbt::parse(&bytes, &["a", "sections"]), None, "{name}");
        assert_eq!(chunk_tops(&bytes), None, "{name}");
    }
    // Indices past the palette, or a palette of nothing, leave columns blank.
    assert_eq!(block_at(&[[1; 3], [2; 3]], &[-1; 256], 5, 3953), None);
    assert_eq!(packed(&[], 0, 4, true), None);
    assert_eq!(packed(&[1], 0, 0, true), None);
}

#[cfg(unix)]
#[test]
fn a_region_file_that_is_a_link_is_not_followed() {
    let elsewhere = tempfile::tempdir().unwrap();
    let real = elsewhere.path().join("r.mca");
    fs::write(&real, region(&ALL_FOUR, &modern_chunk())).unwrap();
    let dir = save(&[], 16, 16);
    let path = dir.path().join("region/r.0.0.mca");
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&real, &path).unwrap();
    assert_eq!(render(dir.path()), None);
}
