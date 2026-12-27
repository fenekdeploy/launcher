use std::io::Write as _;

use super::*;

/// NBT as the game writes it, for the tests.
enum N {
    Int(i32),
    Text(&'static str),
    Longs(Vec<i64>),
    List(u8, Vec<N>),
    Compound(Vec<(&'static str, N)>),
}

impl N {
    fn kind(&self) -> u8 {
        match self {
            N::Int(_) => 3,
            N::Text(_) => 8,
            N::List(..) => 9,
            N::Compound(_) => 10,
            N::Longs(_) => 12,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            N::Int(i) => out.extend_from_slice(&i.to_be_bytes()),
            N::Text(t) => {
                out.extend_from_slice(&(t.len() as u16).to_be_bytes());
                out.extend_from_slice(t.as_bytes());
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

    fn root(self) -> Vec<u8> {
        let mut out = vec![10, 0, 0];
        self.write(&mut out);
        out
    }
}

fn palette(names: &[&'static str]) -> N {
    N::List(
        10,
        names
            .iter()
            .map(|n| N::Compound(vec![("Name", N::Text(n))]))
            .collect(),
    )
}

/// A chunk as 1.18 and later write it.
fn modern_chunk(names: &[&'static str]) -> Vec<u8> {
    N::Compound(vec![
        ("DataVersion", N::Int(3953)),
        (
            "sections",
            N::List(
                10,
                vec![N::Compound(vec![(
                    "block_states",
                    N::Compound(vec![
                        ("palette", palette(names)),
                        ("data", N::Longs(vec![0; 4])),
                    ]),
                )])],
            ),
        ),
    ])
    .root()
}

/// A chunk as 1.13 to 1.17 write it.
fn level_chunk(names: &[&'static str]) -> Vec<u8> {
    N::Compound(vec![
        ("DataVersion", N::Int(2586)),
        (
            "Level",
            N::Compound(vec![(
                "Sections",
                N::List(10, vec![N::Compound(vec![("Palette", palette(names))])]),
            )]),
        ),
    ])
    .root()
}

/// A region file with `chunk` at (0, 0), zlib-packed.
fn region(chunk: &[u8]) -> Vec<u8> {
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(chunk).unwrap();
    let packed = packed.finish().unwrap();
    let sectors = (packed.len() + 5).div_ceil(4096);
    let mut file = vec![0u8; 8192];
    file[0..3].copy_from_slice(&2u32.to_be_bytes()[1..]);
    file[3] = sectors as u8;
    file.extend_from_slice(&((packed.len() + 1) as u32).to_be_bytes());
    file.push(2);
    file.extend_from_slice(&packed);
    file.resize(file.len().div_ceil(4096) * 4096, 0);
    file
}

fn level_dat(data: N, fml: Option<N>) -> Vec<u8> {
    let mut entries = vec![("Data", data)];
    if let Some(fml) = fml {
        entries.push(("FML", fml));
    }
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(&N::Compound(entries).root()).unwrap();
    packed.finish().unwrap()
}

/// A world `name` in `saves` with `region` at `inside` (such as `region` or
/// `dimensions/create/mine/region`).
fn world(saves: &Path, name: &str, inside: &str, region: &[u8]) {
    let dir = saves.join(name);
    fs::create_dir_all(dir.join(inside)).unwrap();
    fs::write(dir.join(inside).join("r.0.-1.mca"), region).unwrap();
    fs::write(
        dir.join("level.dat"),
        level_dat(N::Compound(vec![("DataVersion", N::Int(3953))]), None),
    )
    .unwrap();
}

fn ids(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// Far past [`BUDGET`]: a busy build machine must not cut a look short.
fn later() -> Instant {
    Instant::now() + 30 * BUDGET
}

fn jar(dir: &Path, files: &[(&str, &str)]) -> PathBuf {
    let path = dir.join("mod.jar");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

/// [`jar_ids`] of the file at `path`, opened from its folder.
fn jar_ids_at(path: &Path) -> BTreeSet<String> {
    jar_ids(path.parent().unwrap(), Path::new(path.file_name().unwrap()))
}

#[test]
fn a_jar_names_its_mods_in_each_loaders_way() {
    let dir = tempfile::tempdir().unwrap();
    let fabric = jar(
        dir.path(),
        &[(
            "fabric.mod.json",
            r#"{"id":"create","provides":["flywheel"],"depends":{"minecraft":"*"}}"#,
        )],
    );
    assert_eq!(jar_ids_at(&fabric), ids(&["create", "flywheel"]));

    let forge = jar(
        dir.path(),
        &[(
            "META-INF/mods.toml",
            "modLoader=\"javafml\"\n[[mods]]\n modId = \"mekanism\" # the mod\n\
             [[dependencies.mekanism]]\n modId=\"forge\"\n[[mods]]\nmodId='mekanismtools'\n",
        )],
    );
    assert_eq!(jar_ids_at(&forge), ids(&["mekanism", "mekanismtools"]));

    let quilt = jar(
        dir.path(),
        &[(
            "quilt.mod.json",
            r#"{"quilt_loader":{"id":"qmod","provides":[{"id":"qlib"}]}}"#,
        )],
    );
    assert_eq!(jar_ids_at(&quilt), ids(&["qlib", "qmod"]));

    let old = jar(
        dir.path(),
        &[(
            "mcmod.info",
            r#"[{"modid":"buildcraft"},{"modid":"minecraft"}]"#,
        )],
    );
    assert_eq!(jar_ids_at(&old), ids(&["buildcraft"]));
}

#[test]
fn junk_jars_name_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bad_ids = jar(
        dir.path(),
        &[(
            "fabric.mod.json",
            r#"{"id":"../../etc","provides":["UPPER","<img>", "", "a b"]}"#,
        )],
    );
    assert!(jar_ids_at(&bad_ids).is_empty());
    let not_json = jar(dir.path(), &[("fabric.mod.json", "{{{{")]);
    assert!(jar_ids_at(&not_json).is_empty());
    fs::write(dir.path().join("plain.jar"), b"not a zip at all").unwrap();
    assert!(jar_ids_at(&dir.path().join("plain.jar")).is_empty());
    assert!(jar_ids_at(&dir.path().join("missing.jar")).is_empty());
    assert!(jar_ids_at(dir.path()).is_empty());
    // A link to a mod elsewhere, or a pipe that never answers, names nothing,
    // at once.
    #[cfg(unix)]
    {
        fs::create_dir_all(dir.path().join("elsewhere")).unwrap();
        let elsewhere = jar(
            &dir.path().join("elsewhere"),
            &[("fabric.mod.json", r#"{"id":"create"}"#)],
        );
        let linked = dir.path().join("linked.jar");
        std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
        assert!(jar_ids_at(&linked).is_empty());
        let pipe = dir.path().join("pipe.jar");
        crate::test_script::fifo(&pipe);
        assert!(jar_ids_at(&pipe).is_empty());
    }

    let many: Vec<String> = (0..100).map(|n| format!("\"m{n}\"")).collect();
    let json = format!(r#"{{"id":"big","provides":[{}]}}"#, many.join(","));
    let big = jar(dir.path(), &[("fabric.mod.json", &json)]);
    assert!(jar_ids_at(&big).len() <= MAX_IDS);
}

#[test]
fn worlds_with_the_mods_blocks_are_found_in_every_dimension() {
    let saves = tempfile::tempdir().unwrap();
    let saves = saves.path();
    world(
        saves,
        "Home",
        "region",
        &region(&modern_chunk(&["minecraft:stone", "create:shaft"])),
    );
    world(
        saves,
        "Plain",
        "region",
        &region(&modern_chunk(&["minecraft:stone"])),
    );
    world(
        saves,
        "Far",
        "dimensions/mekanism/moon/region",
        &region(&modern_chunk(&["mekanism:ore"])),
    );
    world(
        saves,
        "Old",
        "DIM7/region",
        &region(&level_chunk(&["create:cog"])),
    );

    let found = worlds_holding(saves, &ids(&["create"]), later());
    assert_eq!(found.worlds, vec!["Home", "Old"]);
    assert!(found.complete);
    let found = worlds_holding(saves, &ids(&["mekanism"]), later());
    assert_eq!(found.worlds, vec!["Far"]);
    let found = worlds_holding(saves, &ids(&["other"]), later());
    assert!(found.worlds.is_empty() && found.complete);
    // The game's own blocks are never a mod's.
    let found = worlds_holding(saves, &ids(&["minecraft"]), later());
    assert!(found.worlds.is_empty());
}

#[test]
fn a_world_before_1_13_is_told_by_forges_list() {
    let saves = tempfile::tempdir().unwrap();
    let dir = saves.path().join("Classic");
    fs::create_dir_all(&dir).unwrap();
    let list = N::Compound(vec![(
        "ModList",
        N::List(
            10,
            vec![
                N::Compound(vec![("ModId", N::Text("buildcraft"))]),
                N::Compound(vec![("ModId", N::Text("../x"))]),
            ],
        ),
    )]);
    fs::write(
        dir.join("level.dat"),
        level_dat(N::Compound(vec![("DataVersion", N::Int(1343))]), Some(list)),
    )
    .unwrap();
    let found = worlds_holding(saves.path(), &ids(&["buildcraft"]), later());
    assert_eq!(found.worlds, vec!["Classic"]);
    assert!(
        worlds_holding(saves.path(), &ids(&["ic2"]), later())
            .worlds
            .is_empty()
    );
}

#[test]
fn a_look_past_its_deadline_is_not_complete() {
    let saves = tempfile::tempdir().unwrap();
    world(
        saves.path(),
        "Slow",
        "region",
        &region(&modern_chunk(&["create:shaft"])),
    );
    let found = worlds_holding(saves.path(), &ids(&["create"]), Instant::now());
    assert!(found.worlds.is_empty());
    assert!(!found.complete);
}

#[test]
fn an_unchanged_region_is_read_once() {
    let saves = tempfile::tempdir().unwrap();
    world(
        saves.path(),
        "Kept",
        "region",
        &region(&modern_chunk(&["remembered:block"])),
    );
    let dir = saves.path().join("Kept");
    let path = dir.join("region/r.0.-1.mca");
    assert!(
        namespaces(&dir, &path, later())
            .unwrap()
            .contains("remembered")
    );
    // A remembered region needs no time.
    assert!(
        namespaces(&dir, &path, Instant::now())
            .unwrap()
            .contains("remembered")
    );
}

#[test]
fn junk_regions_chunks_and_names_find_nothing_and_do_not_fail() {
    let saves = tempfile::tempdir().unwrap();
    let saves = saves.path();
    // A header naming sectors past the end, a short file, random bytes.
    let mut lying = vec![0u8; 8192];
    lying[0..4].copy_from_slice(&[0xff, 0xff, 0xff, 0x7f]);
    world(saves, "Lying", "region", &lying);
    world(saves, "Short", "region", b"short");
    let noise: Vec<u8> = (0..20_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    world(saves, "Noise", "region", &noise);
    // A chunk whose NBT is cut, and one with junk in its names.
    let mut cut = modern_chunk(&["create:shaft"]);
    cut.truncate(cut.len() / 2);
    world(saves, "Cut", "region", &region(&cut));
    world(
        saves,
        "Names",
        "region",
        &region(&modern_chunk(&[
            "create",
            ":",
            "CREATE:X",
            "../create:x",
            "cr eate:y",
        ])),
    );
    // A world folder that is not a world name (a leading space, which every
    // system allows), and a stray file.
    fs::create_dir_all(saves.join(" Spaced/region")).unwrap();
    fs::write(
        saves.join(" Spaced/region/r.0.0.mca"),
        region(&modern_chunk(&["create:a"])),
    )
    .unwrap();
    fs::write(saves.join("stray.txt"), b"x").unwrap();

    let found = worlds_holding(saves, &ids(&["create"]), later());
    assert!(found.worlds.is_empty(), "{found:?}");
    assert!(found.complete);
}

#[test]
fn deep_or_huge_nbt_is_passed_over() {
    let mut set = BTreeSet::new();
    // Lists nested past the depth bound.
    let mut deep = vec![10, 0, 0, 9, 0, 8];
    deep.extend_from_slice(b"sections");
    for _ in 0..64 {
        deep.extend_from_slice(&[9, 0, 0, 0, 1]);
    }
    chunk_namespaces(&deep, &mut set);
    // A length larger than the bytes there.
    let mut long = vec![10, 0, 0, 9, 0, 8];
    long.extend_from_slice(b"sections");
    long.extend_from_slice(&[10, 0x7f, 0xff, 0xff, 0xff]);
    chunk_namespaces(&long, &mut set);
    chunk_namespaces(&[], &mut set);
    assert!(set.is_empty());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let outside = tempfile::tempdir().unwrap();
    let saves = tempfile::tempdir().unwrap();
    world(
        outside.path(),
        "Elsewhere",
        "region",
        &region(&modern_chunk(&["create:shaft"])),
    );
    std::os::unix::fs::symlink(
        outside.path().join("Elsewhere"),
        saves.path().join("Linked"),
    )
    .unwrap();
    fs::create_dir_all(saves.path().join("Own")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("Elsewhere/region"),
        saves.path().join("Own/region"),
    )
    .unwrap();
    let found = worlds_holding(saves.path(), &ids(&["create"]), later());
    assert!(found.worlds.is_empty(), "{found:?}");
}

#[cfg(unix)]
#[test]
fn a_region_that_would_not_open_leaves_the_look_incomplete() {
    let saves = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let real = elsewhere.path().join("r.0.0.mca");
    fs::write(&real, region(&modern_chunk(&["create:shaft"]))).unwrap();
    let folder = saves.path().join("Linked").join("region");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        saves.path().join("Linked").join("level.dat"),
        level_dat(N::Compound(vec![("DataVersion", N::Int(3953))]), None),
    )
    .unwrap();
    std::os::unix::fs::symlink(&real, folder.join("r.0.0.mca")).unwrap();

    let found = worlds_holding(saves.path(), &ids(&["create"]), later());
    assert!(found.worlds.is_empty(), "{found:?}");
    assert!(
        !found.complete,
        "a region not read is not one known to hold nothing"
    );
}
