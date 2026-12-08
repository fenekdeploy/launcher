use mod_meta::{Loader, Manifest, Need, Provided, Side};

use super::*;
use crate::mods::content::{ContentLock, LockedItem};

fn provided(id: &str, version: Option<&str>, nested: bool) -> Provided {
    Provided {
        id: id.to_owned(),
        version: version.map(str::to_owned),
        name: None,
        nested,
        side: Side::Both,
        alias: false,
    }
}

fn need(by: &str, id: &str, versions: &[&str]) -> Need {
    Need {
        by: by.to_owned(),
        id: id.to_owned(),
        versions: versions.iter().map(|v| (*v).to_owned()).collect(),
        side: Side::Both,
    }
}

/// A Fabric jar at `mods/<file>` giving `id` 1.0.0 and needing `needs` (any
/// version).
fn jar(file: &str, id: &str, needs: &[&str]) -> Jar {
    versioned(
        file,
        id,
        "1.0.0",
        &needs.iter().map(|n| (*n, &[][..])).collect::<Vec<_>>(),
    )
}

fn versioned(file: &str, id: &str, version: &str, needs: &[(&str, &[&str])]) -> Jar {
    Jar {
        path: format!("mods/{file}"),
        on: !file.ends_with(".disabled"),
        manifest: Some(Manifest {
            loader: Loader::Fabric,
            mcmod: false,
            mods: vec![provided(id, Some(version), false)],
            needs: needs.iter().map(|(n, v)| need(id, n, v)).collect(),
            breaks: Vec::new(),
        }),
    }
}

fn locked(path: &str, project: &str, title: &str, dependency: bool) -> LockedItem {
    LockedItem {
        path: path.to_owned(),
        sha256: "0".repeat(64),
        size: 1,
        project_id: project.to_owned(),
        version_id: format!("{project}v"),
        kind: "mod".to_owned(),
        title: title.to_owned(),
        version_number: "1".to_owned(),
        published: 0,
        icon: None,
        dependency,
        requires: None,
        installed_at: 0,
        source: None,
        from: None,
        held_code: None,
    }
}

fn names(list: &[Link]) -> Vec<(&str, LinkState)> {
    list.iter().map(|l| (l.name.as_str(), l.state)).collect()
}

#[test]
fn a_mod_shows_what_it_needs_and_what_needs_it_with_their_states() {
    let jars = vec![
        jar(
            "create.jar",
            "create",
            &[
                "fabric-api",
                "flywheel",
                "ponder",
                "minecraft",
                "fabricloader",
            ],
        ),
        jar("fabric-api.jar", "fabric-api", &["minecraft"]),
        jar("flywheel.jar.disabled", "flywheel", &[]),
        jar("rails.jar.disabled", "railways", &["create"]),
        jar(
            "crafts.jar",
            "createaddition",
            &["create", "forgeconfigapiport"],
        ),
    ];
    let links = links_of(&jars, &ContentLock::default(), 0);
    assert!(links.read);
    assert_eq!(links.mod_ids, ["create"]);
    // Missing and off first, then on; the game and the loader are no links.
    assert_eq!(
        names(&links.needs),
        [
            ("flywheel", LinkState::Off),
            ("ponder", LinkState::Missing),
            ("fabric-api", LinkState::On),
        ]
    );
    assert_eq!(links.needs[1].path, None);
    assert_eq!(links.needs[2].path.as_deref(), Some("mods/fabric-api.jar"));
    assert_eq!(
        names(&links.needed_by),
        [
            ("railways", LinkState::Off),
            ("createaddition", LinkState::On)
        ]
    );
    // From the other side: a library nobody's needs mention needs nothing.
    let api = links_of(&jars, &ContentLock::default(), 1);
    assert!(api.needs.is_empty());
    assert_eq!(names(&api.needed_by), [("create", LinkState::On)]);
}

#[test]
fn a_version_the_mod_does_not_take_is_marked_with_both_versions() {
    let jars = vec![
        versioned("iris.jar", "iris", "1.8.8", &[("sodium", &[">=0.6.13"])]),
        versioned("sodium.jar", "sodium", "0.6.11", &[]),
    ];
    let links = links_of(&jars, &ContentLock::default(), 0);
    assert_eq!(links.needs.len(), 1);
    let sodium = &links.needs[0];
    assert_eq!(sodium.state, LinkState::Wrong);
    assert_eq!(sodium.wanted.as_deref(), Some(">=0.6.13"));
    assert_eq!(sodium.have.as_deref(), Some("0.6.11"));
    // The same from Sodium's side.
    let back = links_of(&jars, &ContentLock::default(), 1);
    assert_eq!(back.needed_by[0].state, LinkState::Wrong);
    assert_eq!(back.needed_by[0].have.as_deref(), Some("0.6.11"));
    // A version that fits, or one that cannot be compared, is fine.
    let fine = vec![
        versioned("iris.jar", "iris", "1.8.8", &[("sodium", &[">=0.6.13"])]),
        versioned("sodium.jar", "sodium", "${version}", &[]),
    ];
    assert_eq!(
        links_of(&fine, &ContentLock::default(), 0).needs[0].state,
        LinkState::On
    );
}

#[test]
fn a_mod_nested_in_a_jar_is_part_of_that_jar() {
    let mut api = jar("fabric-api.jar", "fabric-api", &[]);
    if let Some(m) = &mut api.manifest {
        m.mods
            .push(provided("fabric-networking-api-v1", Some("1.0"), true));
    }
    let mut own = jar("big.jar", "big", &["fabric-networking-api-v1", "inner"]);
    if let Some(m) = &mut own.manifest {
        // What it carries inside itself is no link.
        m.mods.push(provided("inner", None, true));
    }
    let jars = vec![own, api];
    let links = links_of(&jars, &ContentLock::default(), 0);
    assert_eq!(names(&links.needs), [("fabric-api", LinkState::On)]);
    assert_eq!(links.needs[0].mod_id, "fabric-networking-api-v1");
}

#[test]
fn a_copy_carried_inside_another_jar_gives_way_to_the_mod_itself() {
    // CoroUtil carries Fabric API's modules inside; the mods needing them need Fabric
    // API, seen from either end.
    let mut api = jar("fabric-api.jar", "fabric-api", &[]);
    let mut coro = jar("coroutil.jar", "coroutil", &[]);
    for j in [&mut api, &mut coro] {
        if let Some(m) = &mut j.manifest {
            m.mods
                .push(provided("fabric-api-base", Some("0.4.31"), true));
        }
    }
    if let Some(m) = &mut api.manifest {
        m.mods[0].nested = false;
    }
    let jars = vec![coro, api, jar("mod.jar", "user", &["fabric-api-base"])];
    let user = links_of(&jars, &ContentLock::default(), 2);
    assert_eq!(names(&user.needs), [("fabric-api", LinkState::On)]);
    assert_eq!(
        links_of(&jars, &ContentLock::default(), 1).needed_by.len(),
        1
    );
    assert!(
        links_of(&jars, &ContentLock::default(), 0)
            .needed_by
            .is_empty()
    );
    // Of two copies of the mod itself, the newer, as the loader takes it.
    let jars = vec![
        versioned("old.jar", "lib", "1.0.0", &[]),
        versioned("new.jar", "lib", "2.0.0", &[]),
        jar("user.jar", "user", &["lib"]),
    ];
    let user = links_of(&jars, &ContentLock::default(), 2);
    assert_eq!(user.needs[0].path.as_deref(), Some("mods/new.jar"));
    assert!(
        links_of(&jars, &ContentLock::default(), 0)
            .needed_by
            .is_empty()
    );
}

#[test]
fn every_link_is_the_same_seen_from_either_end() {
    let jars = vec![
        jar("create.jar", "create", &["fabric-api", "flywheel"]),
        jar("fabric-api.jar", "fabric-api", &[]),
        jar("flywheel.jar.disabled", "flywheel", &["fabric-api"]),
        versioned(
            "iris.jar",
            "iris",
            "1",
            &[("sodium", &[">=2"]), ("fabric-api", &[])],
        ),
        versioned("sodium.jar", "sodium", "1", &[("fabric-api", &[])]),
    ];
    let all: Vec<Links> = (0..jars.len())
        .map(|i| links_of(&jars, &ContentLock::default(), i))
        .collect();
    for (i, links) in all.iter().enumerate() {
        for need in &links.needs {
            let Some(to) = jars
                .iter()
                .position(|j| Some(&j.path) == need.path.as_ref())
            else {
                continue;
            };
            let back = all[to]
                .needed_by
                .iter()
                .find(|l| l.path.as_deref() == Some(jars[i].path.as_str()))
                .unwrap_or_else(|| panic!("{} from {}", jars[i].path, jars[to].path));
            assert_eq!(back.mod_id, need.mod_id);
        }
    }
    let needs: usize = all.iter().map(|l| l.needs.len()).sum();
    let needed_by: usize = all.iter().map(|l| l.needed_by.len()).sum();
    assert_eq!(needs, needed_by);
}

#[test]
fn mods_needing_each_other_show_on_both_sides_and_a_mod_never_links_itself() {
    let jars = vec![jar("a.jar", "a", &["b", "a"]), jar("b.jar", "b", &["a"])];
    let links = links_of(&jars, &ContentLock::default(), 0);
    assert_eq!(names(&links.needs), [("b", LinkState::On)]);
    assert_eq!(names(&links.needed_by), [("b", LinkState::On)]);

    // A circle of a hundred: each has one on each side.
    let ring: Vec<Jar> = (0..100)
        .map(|i| {
            let next = format!("m{}", (i + 1) % 100);
            jar(&format!("m{i}.jar"), &format!("m{i}"), &[next.as_str()])
        })
        .collect();
    for i in [0, 57, 99] {
        let links = links_of(&ring, &ContentLock::default(), i);
        assert_eq!(links.needs.len(), 1);
        assert_eq!(links.needed_by.len(), 1);
    }
}

#[test]
fn the_catalogs_requires_link_files_the_jars_do_not_name() {
    let jars = vec![
        Jar {
            path: "mods/old.jar".to_owned(),
            on: true,
            manifest: None,
        },
        Jar {
            path: "mods/lib.jar".to_owned(),
            on: true,
            manifest: None,
        },
    ];
    let mut lock = ContentLock::default();
    let mut old = locked("mods/old.jar", "P1", "Old Mod", false);
    old.requires = Some(vec!["P2".to_owned()]);
    lock.items.push(old);
    lock.items
        .push(locked("mods/lib.jar", "P2", "The Library", true));
    let links = links_of(&jars, &lock, 0);
    // Unread: shown without links of its own, but the catalog's still count.
    assert!(!links.read);
    assert_eq!(names(&links.needs), [("The Library", LinkState::On)]);
    let back = links_of(&jars, &lock, 1);
    assert_eq!(names(&back.needed_by), [("Old Mod", LinkState::On)]);
}

#[test]
fn a_jar_with_a_thousand_needs_keeps_its_bound() {
    let wanted: Vec<String> = (0..1000).map(|i| format!("lib{i}")).collect();
    let refs: Vec<&str> = wanted.iter().map(String::as_str).collect();
    let mut jars = vec![jar("greedy.jar", "greedy", &refs)];
    for (i, id) in wanted.iter().enumerate().take(300) {
        jars.push(jar(&format!("lib{i}.jar"), id, &[]));
    }
    let links = links_of(&jars, &ContentLock::default(), 0);
    assert_eq!(links.needs.len(), MAX_NEEDS_PER_JAR);
}

#[test]
fn more_jars_than_the_bound_are_not_read() {
    let jars: Vec<Jar> = (0..MAX_JARS + 10)
        .map(|i| jar(&format!("m{i}.jar"), &format!("m{i}"), &["m0"]))
        .collect();
    let links = links_of(&jars, &ContentLock::default(), 0);
    assert_eq!(links.needed_by.len(), MAX_JARS - 1);
    assert_eq!(
        links_of(&jars, &ContentLock::default(), MAX_JARS + 5),
        Links::default()
    );
    // The edges of everything stay under the bound too.
    let units: Vec<UnitInfo> = (0..MAX_JARS + 10)
        .map(|i| UnitInfo {
            ids: vec![format!("m{i}")],
            needs: (0..300).map(|n| format!("m{n}")).collect(),
            ..UnitInfo::default()
        })
        .collect();
    let needs = needs_of(&units);
    assert_eq!(needs.len(), MAX_JARS);
    assert!(needs.iter().map(Vec::len).sum::<usize>() <= MAX_EDGES);
    assert!(needs.iter().all(|n| n.len() <= MAX_NEEDS_PER_JAR));
}

#[test]
fn names_and_ids_from_a_jar_or_the_catalog_are_cleaned() {
    assert_eq!(
        clean_name("  Create\u{202E}  Fixed§c\n"),
        Some("Create Fixed§c".replace('§', ""))
    );
    assert_eq!(
        clean_name("<script>alert(1)</script>").as_deref(),
        Some("<script>alert(1)</script>")
    );
    assert_eq!(clean_name("\u{2066}\u{200F}\u{0007}"), None);
    let long = "x".repeat(500);
    assert_eq!(clean_name(&long).map(|n| n.chars().count()), Some(MAX_NAME));
    assert_eq!(clean_id("Fabric-API"), Some("fabric-api".to_owned()));
    assert_eq!(clean_id("<script>"), None);
    assert_eq!(clean_id("../x"), None);
    assert_eq!(clean_id(&"a".repeat(129)), None);

    // A catalog title is cut the same way; text stays text (the interface puts
    // it in a `bdi`).
    let jars = vec![jar("a.jar", "a", &["b"]), jar("b.jar", "b", &[])];
    let mut lock = ContentLock::default();
    lock.items.push(locked(
        "mods/b.jar",
        "P",
        "\u{202E}<b>Bold</b>§4 Lib\u{0000}",
        true,
    ));
    let links = links_of(&jars, &lock, 0);
    assert_eq!(links.needs[0].name, "<b>Bold</b>4 Lib");
    // IDs a jar gives that are no IDs are left out.
    let junk = vec![
        jar("x.jar", "x", &["<script>", "../../etc", ""]),
        jar("y.jar", "<script>", &[]),
    ];
    let links = links_of(&junk, &ContentLock::default(), 0);
    assert!(links.needs.is_empty());
    assert!(
        links_of(&junk, &ContentLock::default(), 1)
            .mod_ids
            .is_empty()
    );
}

#[test]
fn a_library_no_turned_on_mod_needs_is_unused_and_a_chosen_mod_never_is() {
    let jars = vec![
        jar("create.jar", "create", &["flywheel"]),
        jar("flywheel.jar", "flywheel", &["fabric-api"]),
        jar("fabric-api.jar", "fabric-api", &[]),
        jar("cloth.jar", "cloth-config", &[]),
        jar("kotlin.jar", "fabric-language-kotlin", &[]),
        jar("old.jar.disabled", "old", &["fabric-language-kotlin"]),
        jar("chosen.jar", "chosen", &[]),
    ];
    let mut lock = ContentLock::default();
    for (path, project) in [
        ("mods/flywheel.jar", "FLY"),
        ("mods/fabric-api.jar", "API"),
        ("mods/cloth.jar", "CLOTH"),
        ("mods/kotlin.jar", "KT"),
    ] {
        lock.items.push(locked(path, project, project, true));
    }
    lock.items
        .push(locked("mods/chosen.jar", "CH", "Chosen", false));
    // Cloth: nobody; Kotlin: only a turned-off mod.
    assert_eq!(unused(&jars, &lock), ["mods/cloth.jar", "mods/kotlin.jar"]);

    // Create off: Flywheel, then Fabric API that only Flywheel needs, go too.
    let mut off = jars.clone();
    off[0].on = false;
    off[0].path = "mods/create.jar.disabled".to_owned();
    assert_eq!(
        unused(&off, &lock),
        [
            "mods/cloth.jar",
            "mods/fabric-api.jar",
            "mods/flywheel.jar",
            "mods/kotlin.jar"
        ]
    );

    // A library needed by the catalog's word alone stays.
    let mut lock2 = lock.clone();
    lock2.items.push({
        let mut i = locked("mods/create.jar", "CREATE", "Create", false);
        i.requires = Some(vec!["CLOTH".to_owned()]);
        i
    });
    assert_eq!(unused(&jars, &lock2), ["mods/kotlin.jar"]);
    // A mod a resource pack the launcher added needs stays too.
    let mut lock3 = lock.clone();
    lock3.items.push({
        let mut i = locked("resourcepacks/fresh.zip", "FRESH", "Fresh", false);
        i.kind = "resourcepack".to_owned();
        i.requires = Some(vec!["KT".to_owned()]);
        i
    });
    assert_eq!(unused(&jars, &lock3), ["mods/cloth.jar"]);
    // Nothing from the launcher: nothing to say.
    assert!(unused(&jars, &ContentLock::default()).is_empty());
}

#[test]
fn libraries_needing_each_other_with_no_one_else_are_unused_together() {
    let jars = vec![jar("a.jar", "a", &["b"]), jar("b.jar", "b", &["a"])];
    let mut lock = ContentLock::default();
    lock.items.push(locked("mods/a.jar", "A", "A", true));
    lock.items.push(locked("mods/b.jar", "B", "B", true));
    // Each is needed only by the other, which nothing needs.
    assert_eq!(unused(&jars, &lock), ["mods/a.jar", "mods/b.jar"]);
    // One mod of the player's needing one of them keeps both.
    let mut more = jars.clone();
    more.push(jar("mine.jar", "mine", &["a"]));
    assert!(unused(&more, &lock).is_empty());
}

#[test]
fn jars_are_read_once_and_kept_by_their_hash() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.jar");
    std::fs::write(&file, b"not a zip").unwrap();
    let first = read(&file).unwrap();
    assert_eq!(first.size, 9);
    assert!(first.manifests.is_empty());
    let copy = dir.path().join("b.jar");
    std::fs::copy(&file, &copy).unwrap();
    let second = read(&copy).unwrap();
    assert_eq!(second.sha256, first.sha256);
    assert!(Arc::ptr_eq(&first.manifests, &second.manifests));
    // A folder or a missing file is no jar.
    assert!(read(dir.path()).is_none());
    assert!(read(&dir.path().join("none.jar")).is_none());
    #[cfg(unix)]
    {
        let link = dir.path().join("link.jar");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(read(&link).is_none());
    }
}

/// A real installation's `mods/` (stage 3): every jar's links, how long the first
/// and the second reading take, and whether the missing and wrong-version links are the
/// ones the check before a launch (the loaders' rules in `mod_meta`) names.
///
/// `LINKS_LIVE_DIR=<mods folder> LINKS_LIVE_LOADER=fabric|neoforge|forge
/// LINKS_LIVE_GAME=1.21.1 cargo test --lib links::tests::a_real_folder -- --ignored --nocapture`
#[test]
#[ignore = "needs a real mods folder"]
#[allow(clippy::print_stdout)]
fn a_real_folder() {
    let dir = std::path::PathBuf::from(std::env::var("LINKS_LIVE_DIR").unwrap());
    let loader = match std::env::var("LINKS_LIVE_LOADER").unwrap().as_str() {
        "fabric" => Loader::Fabric,
        "quilt" => Loader::Quilt,
        "forge" => Loader::Forge,
        _ => Loader::NeoForge,
    };
    let game = std::env::var("LINKS_LIVE_GAME").unwrap();
    let setup = mod_meta::Setup {
        game: &game,
        loader,
        loader_version: None,
        java: None,
        side: mod_meta::Side::Client,
    };
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".jar"))
        .collect();
    names.sort();
    let read_all = || -> Vec<(String, Arc<Vec<Manifest>>)> {
        names
            .iter()
            .map(|n| {
                let read = read(&dir.join(n)).map(|r| r.manifests).unwrap_or_default();
                (format!("mods/{n}"), read)
            })
            .collect()
    };
    let started = std::time::Instant::now();
    let first = read_all();
    let first_time = started.elapsed();
    let started = std::time::Instant::now();
    let read_again = read_all();
    let again_time = started.elapsed();
    assert_eq!(first.len(), read_again.len());
    let jars: Vec<Jar> = first
        .iter()
        .map(|(path, m)| Jar::of(path.clone(), m, Some(&setup)))
        .collect();
    let started = std::time::Instant::now();
    let all: Vec<Links> = (0..jars.len())
        .map(|i| links_of(&jars, &ContentLock::default(), i))
        .collect();
    let links_time = started.elapsed();
    let unread = all.iter().filter(|l| !l.read).count();
    // Missing ones have no other end.
    let edges: usize = all
        .iter()
        .map(|l| l.needs.iter().filter(|n| n.path.is_some()).count())
        .sum();
    let back: usize = all.iter().map(|l| l.needed_by.len()).sum();
    let mut missing: BTreeSet<String> = BTreeSet::new();
    let mut wrong: BTreeSet<String> = BTreeSet::new();
    for l in &all {
        for n in &l.needs {
            match n.state {
                LinkState::Missing => {
                    missing.insert(n.mod_id.clone());
                }
                LinkState::Wrong => {
                    wrong.insert(n.mod_id.clone());
                }
                _ => {}
            }
        }
    }
    // What the check before a launch says, without the game, Java and the loader.
    let checked: Vec<mod_meta::Jar<'_>> = first
        .iter()
        .map(|(path, m)| mod_meta::Jar {
            file: path,
            manifests: m,
        })
        .collect();
    let problems = mod_meta::check(&setup, &checked);
    let mut check_missing: BTreeSet<String> = BTreeSet::new();
    let mut check_wrong: BTreeSet<String> = BTreeSet::new();
    for p in &problems {
        match p {
            mod_meta::Problem::Missing { id, .. } if !HIDDEN.contains(&id.as_str()) => {
                check_missing.insert(id.clone());
            }
            mod_meta::Problem::Wrong { id, .. } if !HIDDEN.contains(&id.as_str()) => {
                check_wrong.insert(id.clone());
            }
            _ => {}
        }
    }
    let mut top: Vec<(usize, &str)> = all
        .iter()
        .zip(&jars)
        .map(|(l, j)| (l.needed_by.len(), j.path.as_str()))
        .collect();
    top.sort_unstable_by(|a, b| b.cmp(a));
    let widest = all
        .iter()
        .map(|l| l.needs.len().max(l.needed_by.len()))
        .max();
    println!(
        "jars {} unread {unread} needs {edges} needed-by {back} first read {first_time:?} \
         again {again_time:?} all links {links_time:?} widest side {widest:?}",
        jars.len()
    );
    println!("most needed: {:?}", &top[..top.len().min(6)]);
    println!("missing {missing:?} check says {check_missing:?}");
    println!("wrong {wrong:?} check says {check_wrong:?}");
    assert_eq!(edges, back, "every link is seen from both ends");
    assert_eq!(missing, check_missing);
    assert_eq!(wrong, check_wrong);
}
