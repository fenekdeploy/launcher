use std::cmp::Ordering;
use std::io::Write;

use serde_json::json;

use crate::{
    Clash, Jar, Loader, Manifest, Need, Problem, Setup, Side, allows, carries_module, check,
    check_with, clashes, compare, for_loader, read_bytes,
};

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn fabric_jar(meta: serde_json::Value, nested: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let text = meta.to_string();
    let mut entries: Vec<(&str, &[u8])> = vec![("fabric.mod.json", text.as_bytes())];
    for (name, bytes) in nested {
        entries.push((name, bytes));
    }
    zip_of(&entries)
}

fn fabric_mod(id: &str, version: &str, depends: serde_json::Value) -> Vec<u8> {
    fabric_jar(
        json!({"schemaVersion": 1, "id": id, "version": version, "depends": depends}),
        &[],
    )
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

// ----- versions -----

#[test]
fn versions_compare_as_the_loaders_do() {
    let cases = [
        ("1.21", "1.21.0", Ordering::Equal),
        ("1.21.1", "1.21", Ordering::Greater),
        ("1.21-pre1", "1.21", Ordering::Less),
        ("1.21-rc1", "1.21-pre2", Ordering::Greater),
        ("0.16.10", "0.16.9", Ordering::Greater),
        ("1.0.0-beta.2", "1.0.0-beta.1", Ordering::Greater),
        ("1.0.0-alpha", "1.0.0-beta", Ordering::Less),
        ("1.0.0+build.7", "1.0.0", Ordering::Equal),
        ("47.3.0", "47.2.11", Ordering::Greater),
        ("26.1.2", "26.1", Ordering::Greater),
        ("20.4.80-beta", "20.4.80", Ordering::Less),
        ("v2.1", "2.0", Ordering::Greater),
        ("1.0.1", "1.0-beta", Ordering::Greater),
        // Maven `<mc>-<mod>` versions: `.` stays in the current list while `-` opens a sublist.
        ("1.21.1-93-NEOFORGE", "1.21-87-NEOFORGE", Ordering::Greater),
        ("1.21.1-93-NEOFORGE", "1.21-87", Ordering::Greater),
        ("1.21-87-NEOFORGE", "1.21-87", Ordering::Greater),
        ("1.21-93-NEOFORGE", "1.21-87-NEOFORGE", Ordering::Greater),
        ("1.21.1-3.8.3", "1.21-3.2.3", Ordering::Greater),
        ("1.21.1-3.16.3", "1.21-3.4.4", Ordering::Greater),
        ("1.21-ga", "1.21", Ordering::Equal),
        ("1.21-0", "1.21", Ordering::Equal),
    ];
    for (a, b, want) in cases {
        assert_eq!(compare(a, b), Some(want), "{a} {b}");
        assert_eq!(compare(b, a), Some(want.reverse()), "{b} {a}");
    }
    for (a, b) in [
        ("mc1.21-2.0", "2.0"),
        ("${version}", "1.0"),
        ("", "1.0"),
        ("1.0", "1.\n0"),
        ("1 0", "1.0"),
    ] {
        assert_eq!(compare(a, b), None, "{a} {b}");
    }
    assert_eq!(compare(&"9".repeat(200), "1"), None);
    assert_eq!(compare("99999999999999999999999", "1"), None);
}

#[test]
fn maven_ranges_are_read() {
    let forge = |range: &str, version: &str| allows(Loader::Forge, &strings(&[range]), version);
    assert_eq!(forge("[1.21.1,)", "1.21"), Some(false));
    assert_eq!(forge("[1.21.1,)", "1.21.1"), Some(true));
    assert_eq!(forge("[1.21.1,)", "1.21.4"), Some(true));
    assert_eq!(forge("[1.20,1.21)", "1.20.6"), Some(true));
    assert_eq!(forge("[1.20,1.21)", "1.21"), Some(false));
    assert_eq!(forge("(1.20,1.21]", "1.20"), Some(false));
    assert_eq!(forge("(1.20,1.21]", "1.21"), Some(true));
    assert_eq!(forge("(,1.20]", "1.19.2"), Some(true));
    assert_eq!(forge("[1.20.1]", "1.20.1"), Some(true));
    assert_eq!(forge("[1.20.1]", "1.20.2"), Some(false));
    assert_eq!(forge("[1.0,2.0),[3.0,)", "2.5"), Some(false));
    assert_eq!(forge("[1.0,2.0),[3.0,)", "3.1"), Some(true));
    assert_eq!(forge(" [ 47 , ) ", "47.3.0"), Some(true));
    assert_eq!(forge("[47,)", "46.0.14"), Some(false));
    // ATM10 real NeoForge ranges: `<mc>-<mod>` comparisons must not treat `-` as `.`.
    assert_eq!(
        allows(
            Loader::NeoForge,
            &strings(&["[1.21-87-NEOFORGE,)"]),
            "1.21.1-93-NEOFORGE"
        ),
        Some(true)
    );
    assert_eq!(
        allows(
            Loader::NeoForge,
            &strings(&["[1.21-87,)"]),
            "1.21.1-93-NEOFORGE"
        ),
        Some(true)
    );
    assert_eq!(
        allows(
            Loader::NeoForge,
            &strings(&["[1.21-3.2.3,)"]),
            "1.21.1-3.8.3"
        ),
        Some(true)
    );
    assert_eq!(
        allows(
            Loader::NeoForge,
            &strings(&["(,1.21-3.4.4]"]),
            "1.21.1-3.16.3"
        ),
        Some(false)
    );
    // A bare version only recommends itself.
    assert_eq!(forge("1.20.1", "1.21"), Some(true));
    assert_eq!(forge("*", "1.21"), Some(true));
    assert_eq!(forge("", "1.21"), Some(true));
    assert_eq!(forge("[1.0", "1.21"), None);
    assert_eq!(forge("[1.0,2.0)x", "1.5"), Some(true));
    assert_eq!(forge("[1.0,2.0)x", "2.5"), None);
    assert_eq!(forge("[1.21.1,)", "${version}"), None);
    assert_eq!(allows(Loader::NeoForge, &[], "anything"), Some(true));
}

#[test]
fn fabric_predicates_are_read() {
    let fabric = |range: &[&str], version: &str| allows(Loader::Fabric, &strings(range), version);
    assert_eq!(fabric(&[">=0.16"], "0.15.11"), Some(false));
    assert_eq!(fabric(&[">=0.16"], "0.16.5"), Some(true));
    assert_eq!(fabric(&[">=0.16 <1"], "1.0.0"), Some(false));
    assert_eq!(fabric(&["~1.21.1"], "1.21.4"), Some(true));
    assert_eq!(fabric(&["~1.21.1"], "1.21"), Some(false));
    assert_eq!(fabric(&["~1.21.1"], "1.22"), Some(false));
    assert_eq!(fabric(&["~1.21"], "1.21.5"), Some(true));
    assert_eq!(fabric(&["1.21.x"], "1.21.4"), Some(true));
    assert_eq!(fabric(&["1.21.x"], "1.22"), Some(false));
    assert_eq!(fabric(&["1.21.x"], "1.21"), Some(true));
    assert_eq!(fabric(&[">=1.20.x"], "1.20"), Some(true));
    assert_eq!(fabric(&["<1.21.x"], "1.21.1"), Some(false));
    assert_eq!(fabric(&["1.21"], "1.21.1"), Some(false));
    assert_eq!(fabric(&["=1.21.1"], "1.21.1"), Some(true));
    assert_eq!(fabric(&["^1.2.3"], "1.9"), Some(true));
    assert_eq!(fabric(&["^1.2.3"], "2.0"), Some(false));
    assert_eq!(fabric(&["*"], "26.1"), Some(true));
    assert_eq!(fabric(&[">=1.21", "1.20.x"], "1.20.4"), Some(true));
    assert_eq!(fabric(&[">=1.21", "1.20.x"], "1.19.4"), Some(false));
    assert_eq!(fabric(&[">=1.21- <1.21.2-"], "1.21.1"), Some(true));
    assert_eq!(fabric(&[">1.21"], "1.21"), Some(false));
    assert_eq!(fabric(&["<=1.21"], "1.21"), Some(true));
    assert_eq!(fabric(&[">=1.0"], "${version}"), None);
    // One range that cannot be told and one that says no: can't tell.
    assert_eq!(fabric(&[">=1.0", ">=mc2"], "0.5"), None);
    assert_eq!(fabric(&[&"1".repeat(600)], "1"), None);
    assert_eq!(
        allows(Loader::Quilt, &strings(&[">=0.16 <1"]), "0.17"),
        Some(true)
    );
}

// ----- reading jars -----

#[test]
fn a_fabric_jar_and_the_jars_inside_it_are_read() {
    let deep = fabric_mod("deep", "1.0.0", json!({"fabricloader": ">=0.15"}));
    let inner = fabric_jar(
        json!({"schemaVersion": 1, "id": "fabric-api-base", "version": "0.4.42",
               "depends": {"fabricloader": ">=0.16.9"},
               "jars": [{"file": "META-INF/jars/deep.jar"}]}),
        &[("META-INF/jars/deep.jar", deep)],
    );
    let jar = fabric_jar(
        json!({"schemaVersion": 1, "id": "fabric-api", "version": "0.110.0+1.21.1",
               "environment": "*", "provides": ["fabric", "Bad Id"],
               "depends": {"fabricloader": ">=0.16.9", "minecraft": ["~1.21.1", "1.21"], "java": ">=21",
                           "bad": {"x": 1}},
               "breaks": {"optifabric": "<1.13"},
               "jars": [{"file": "META-INF/jars/base.jar"}, {"file": "META-INF/jars/none.jar"}]}),
        &[("META-INF/jars/base.jar", inner)],
    );
    let read = read_bytes(&jar);
    assert_eq!(read.len(), 1, "{read:?}");
    let m = &read[0];
    assert_eq!(m.loader, Loader::Fabric);
    let mods: Vec<(&str, Option<&str>, bool)> = m
        .mods
        .iter()
        .map(|p| (p.id.as_str(), p.version.as_deref(), p.nested))
        .collect();
    assert_eq!(
        mods,
        [
            ("fabric-api", Some("0.110.0+1.21.1"), false),
            ("fabric", Some("0.110.0+1.21.1"), false),
            ("fabric-api-base", Some("0.4.42"), true),
            ("deep", Some("1.0.0"), true),
        ]
    );
    let needs: Vec<(&str, &str, Vec<String>)> = m
        .needs
        .iter()
        .map(|n| (n.by.as_str(), n.id.as_str(), n.versions.clone()))
        .collect();
    assert!(
        needs.contains(&("fabric-api", "minecraft", strings(&["~1.21.1", "1.21"]))),
        "{needs:?}"
    );
    assert!(
        needs.contains(&("fabric-api-base", "fabricloader", strings(&[">=0.16.9"]))),
        "{needs:?}"
    );
    assert!(
        needs.contains(&("deep", "fabricloader", strings(&[">=0.15"]))),
        "{needs:?}"
    );
    assert!(!needs.iter().any(|n| n.1 == "bad"), "{needs:?}");
    assert_eq!(m.breaks.len(), 1);
    assert_eq!(m.breaks[0].id, "optifabric");
    // As the catalog keeps it.
    let kept = serde_json::to_string(&read).unwrap();
    let back: Vec<Manifest> = serde_json::from_str(&kept).unwrap();
    assert_eq!(back, read);
}

#[test]
fn a_quilt_jar_is_read() {
    let meta = json!({"schema_version": 1, "quilt_loader": {
        "id": "qsl", "version": "8.0.0",
        "provides": ["quilted_fabric_api", {"id": "fabric-api", "version": "0.100.0"}],
        "depends": [
            "quilt_loader",
            {"id": "minecraft", "versions": {"any": ["~1.20.1", "1.20"]}},
            {"id": "org.quiltmc:quilt_base", "versions": ">=1"},
            {"id": "sodium", "optional": true},
            {"id": "iris", "unless": "oculus"}
        ],
        "breaks": [{"id": "fabric-api", "versions": {"all": [">=0.1", "<0.50"]}}]
    }, "minecraft": {"environment": "client"}});
    let jar = zip_of(&[("quilt.mod.json", meta.to_string().as_bytes())]);
    let read = read_bytes(&jar);
    assert_eq!(read.len(), 1);
    let m = &read[0];
    assert_eq!(m.loader, Loader::Quilt);
    assert_eq!(m.mods.len(), 3);
    assert_eq!(m.mods[2].version.as_deref(), Some("0.100.0"));
    assert!(m.mods.iter().all(|p| p.side == Side::Client));
    // Only the mod's own ID is no alias; the IDs it provides are.
    let aliases: Vec<bool> = m.mods.iter().map(|p| p.alias).collect();
    assert_eq!(aliases, [false, true, true]);
    let ids: Vec<&str> = m.needs.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["quilt_loader", "minecraft", "quilt_base"]);
    assert_eq!(m.needs[1].versions, strings(&["~1.20.1", "1.20"]));
    assert_eq!(m.breaks[0].versions, strings(&[">=0.1 <0.50"]));
}

#[test]
fn mods_toml_is_read_for_forge_and_neoforge() {
    let forge = r#"
modLoader="javafml"
loaderVersion="[47,)"
[[mods]]
modId="jei"
version="${file.jarVersion}"
[[dependencies.jei]]
    modId="forge"
    mandatory=true
    versionRange="[47.1.3,)"
    side="BOTH"
[[dependencies.jei]]
    modId="minecraft"
    mandatory=true
    versionRange="[1.20.1,1.20.2)"
[[dependencies.jei]]
    modId="rei"
    mandatory=false
[[dependencies.jei]]
    modId="optifine"
    type="incompatible"
    versionRange="*"
"#;
    let manifest = "Manifest-Version: 1.0\r\nImplementation-Version: 15.20.0.105\r\n";
    let jar = zip_of(&[
        ("META-INF/mods.toml", forge.as_bytes()),
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
    ]);
    let read = read_bytes(&jar);
    assert_eq!(read.len(), 1);
    let m = &read[0];
    assert_eq!(m.loader, Loader::Forge);
    assert_eq!(m.mods[0].id, "jei");
    assert_eq!(m.mods[0].version.as_deref(), Some("15.20.0.105"));
    let needs: Vec<(&str, Vec<String>)> = m
        .needs
        .iter()
        .map(|n| (n.id.as_str(), n.versions.clone()))
        .collect();
    assert_eq!(
        needs,
        [
            ("javafml", strings(&["[47,)"])),
            ("forge", strings(&["[47.1.3,)"])),
            ("minecraft", strings(&["[1.20.1,1.20.2)"]))
        ]
    );
    assert_eq!(m.breaks.len(), 1);
    assert!(m.breaks[0].versions.is_empty());

    let neo = r#"
[[mods]]
modId="jei"
version="19.21.0.247"
[[dependencies.jei]]
modId="neoforge"
type="required"
versionRange="[21.1.0,)"
[[dependencies.jei]]
modId="minecraft"
type="REQUIRED"
versionRange="[1.21.1,)"
side="CLIENT"
[[dependencies.jei]]
modId="emi"
type="discouraged"
"#;
    // NeoForge's own file name, and a mods.toml that names NeoForge.
    for name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        let read = read_bytes(&zip_of(&[(name, neo.as_bytes())]));
        assert_eq!(read.len(), 1, "{name}");
        assert_eq!(read[0].loader, Loader::NeoForge, "{name}");
        assert_eq!(read[0].needs.len(), 2, "{name}");
        assert_eq!(read[0].needs[1].side, Side::Client, "{name}");
    }
    // Made for both: each file on its own.
    let both = read_bytes(&zip_of(&[
        ("META-INF/neoforge.mods.toml", neo.as_bytes()),
        ("META-INF/mods.toml", forge.as_bytes()),
    ]));
    let loaders: Vec<Loader> = both.iter().map(|m| m.loader).collect();
    assert_eq!(loaders, [Loader::NeoForge, Loader::Forge]);
    let twice = read_bytes(&zip_of(&[
        ("META-INF/neoforge.mods.toml", neo.as_bytes()),
        ("META-INF/mods.toml", neo.as_bytes()),
    ]));
    assert_eq!(twice.len(), 1);
}

#[test]
fn jar_in_jar_mods_are_read() {
    let inner = r#"
[[mods]]
modId="kotlinforforge"
version="5.5.0"
"#;
    let outer = r#"
[[mods]]
modId="mymod"
version="1.0"
[[dependencies.mymod]]
modId="kotlinforforge"
type="required"
versionRange="[5,)"
"#;
    let inner_jar = zip_of(&[("META-INF/neoforge.mods.toml", inner.as_bytes())]);
    let meta = json!({"jars": [{"path": "META-INF/jarjar/kff.jar"}, {"path": "../../etc/passwd"}]});
    let jar = zip_of(&[
        ("META-INF/neoforge.mods.toml", outer.as_bytes()),
        ("META-INF/jarjar/metadata.json", meta.to_string().as_bytes()),
        ("META-INF/jarjar/kff.jar", &inner_jar),
    ]);
    let read = read_bytes(&jar);
    assert_eq!(read[0].mods.len(), 2);
    assert!(read[0].mods[1].nested);
    let setup = setup("1.21.1", Loader::NeoForge, Some("21.1.77"));
    assert!(
        check(
            &setup,
            &[Jar {
                file: "mymod.jar",
                manifests: &read
            }]
        )
        .is_empty()
    );
}

#[test]
fn jarjar_library_container_without_root_toml_is_read() {
    let inner_toml = r#"
modLoader="kotlinforforge"
loaderVersion="[5,)"
[[mods]]
modId="kotlinforforge"
version="5.12.0"
displayName="Kotlin For Forge"
"#;
    let inner_jar = zip_of(&[
        ("META-INF/neoforge.mods.toml", inner_toml.as_bytes()),
        ("META-INF/mods.toml", inner_toml.as_bytes()),
    ]);
    let meta = json!({"jars": [{"path": "META-INF/jarjar/thedarkcolour.kffmod-5.12.0.jar"}]});
    let kff_container = zip_of(&[
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\r\nFMLModType: LIBRARY\r\n",
        ),
        ("META-INF/jarjar/metadata.json", meta.to_string().as_bytes()),
        (
            "META-INF/jarjar/thedarkcolour.kffmod-5.12.0.jar",
            &inner_jar,
        ),
    ]);
    let kff_read = read_bytes(&kff_container);
    let loaders: Vec<Loader> = kff_read.iter().map(|m| m.loader).collect();
    assert_eq!(loaders, [Loader::NeoForge, Loader::Forge]);
    for m in &kff_read {
        assert_eq!(m.mods.len(), 1);
        assert_eq!(m.mods[0].id, "kotlinforforge");
        assert_eq!(m.mods[0].version.as_deref(), Some("5.12.0"));
        assert!(!m.mods[0].nested);
    }

    let consumer_toml = r#"
[[mods]]
modId="fzzy_config"
version="0.7.7+fix1+1.21+neoforge"
[[dependencies.fzzy_config]]
modId="kotlinforforge"
type="required"
versionRange="[5.3.0,)"
"#;
    let consumer = read_bytes(&zip_of(&[(
        "META-INF/neoforge.mods.toml",
        consumer_toml.as_bytes(),
    )]));
    let setup = setup("1.21.1", Loader::NeoForge, Some("21.1.266"));
    let problems = check(
        &setup,
        &[
            Jar {
                file: "kotlinforforge-5.12.0-all.jar",
                manifests: &kff_read,
            },
            Jar {
                file: "fzzy_config-0.7.7+fix1+1.21+neoforge.jar",
                manifests: &consumer,
            },
        ],
    );
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn old_forge_mods_name_themselves_in_mcmod_info() {
    let list = json!([{"modid": "JourneyMap", "version": "5.7.1", "mcversion": "1.12.2"}]);
    let read = read_bytes(&zip_of(&[("mcmod.info", list.to_string().as_bytes())]));
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].loader, Loader::Forge);
    assert_eq!(read[0].mods[0].id, "journeymap");
    assert_eq!(read[0].needs[0].versions, strings(&["1.12.2"]));
    let jar = [Jar {
        file: "journeymap.jar",
        manifests: &read,
    }];
    // The game version it names is no requirement.
    assert!(check(&setup("1.12", Loader::Forge, None), &jar).is_empty());
    let wrapped = json!({"modListVersion": 2, "modList": [{"modid": "ic2", "version": "2.8"}]});
    let read = read_bytes(&zip_of(&[("mcmod.info", wrapped.to_string().as_bytes())]));
    assert_eq!(read[0].mods[0].id, "ic2");
}

#[test]
fn old_forge_mods_need_what_mcmod_info_requires() {
    // Mekanism: Generators 9.8.3 for 1.12.2: Forge reads `requiredMods` here.
    let info = json!([{
        "modid": "mekanismgenerators",
        "version": "1.12.2-9.8.3.390",
        "mcversion": "1.12.2",
        "useDependencyInformation": true,
        "dependencies": ["mekanism@[1.12.2-9.8.3.390]"],
        "requiredMods": ["mekanism@[1.12.2-9.8.3.390]", "Forge@[14.23.5.2768,)", "mekanismgenerators", "../bad"]
    }]);
    let read = read_bytes(&zip_of(&[("mcmod.info", info.to_string().as_bytes())]));
    let needs: Vec<(&str, usize)> = read[0]
        .needs
        .iter()
        .map(|n| (n.id.as_str(), n.versions.len()))
        .collect();
    assert_eq!(needs, [("minecraft", 1), ("mekanism", 0)]);
    let setup = setup("1.12.2", Loader::Forge, None);
    let alone = [Jar {
        file: "generators.jar",
        manifests: &read,
    }];
    assert!(matches!(
        &check(&setup, &alone)[..],
        [Problem::Missing { id, .. }] if id == "mekanism"
    ));
    // Any version of it will do: the range names the version its code gives.
    let mekanism = json!([{"modid": "mekanism", "version": "9.8.3"}]);
    let base = read_bytes(&zip_of(&[("mcmod.info", mekanism.to_string().as_bytes())]));
    let both = [
        alone[0],
        Jar {
            file: "mekanism.jar",
            manifests: &base,
        },
    ];
    assert!(check(&setup, &both).is_empty());
    // Without `useDependencyInformation` Forge reads the code, which we cannot.
    let code = json!([{"modid": "addon", "requiredMods": ["base"]}]);
    let read = read_bytes(&zip_of(&[("mcmod.info", code.to_string().as_bytes())]));
    assert!(read[0].needs.is_empty());
}

#[test]
fn a_jar_for_old_and_new_forge_is_checked_by_what_the_game_reads() {
    // Mouse Tweaks, Spartan Shields: one jar for 1.12.2 (`mcmod.info`) and later
    // games (`mods.toml`, which asks for a newer Forge and game). Forge 1.12.2
    // reads only the first (RLCraft asked "the game may not start" for them).
    let toml = r#"
modLoader="javafml"
loaderVersion="[33,)"
[[mods]]
modId="mousetweaks"
version="2.10.1"
[[dependencies.mousetweaks]]
modId="minecraft"
mandatory=true
versionRange="[1.16.5]"
side="BOTH"
"#;
    let info = json!([{"modid": "mousetweaks", "version": "2.10.1", "mcversion": "1.12.2"}]);
    let read = read_bytes(&zip_of(&[
        ("META-INF/mods.toml", toml.as_bytes()),
        ("mcmod.info", info.to_string().as_bytes()),
    ]));
    assert_eq!(read.len(), 2);
    assert!(!read[0].mcmod && read[1].mcmod);
    assert!(read.iter().all(Manifest::is_clean));
    let jar = [Jar {
        file: "MouseTweaks-2.10.1-mc1.12.2.jar",
        manifests: &read,
    }];
    let old = check(&setup("1.12.2", Loader::Forge, Some("14.23.5.2860")), &jar);
    assert!(old.is_empty(), "{old:?}");
    assert!(check(&setup("1.7.10", Loader::Forge, Some("10.13.4.1614")), &jar).is_empty());
    // A newer game reads the toml, and what it asks still counts there.
    let new = check(&setup("1.16.5", Loader::Forge, Some("36.2.39")), &jar);
    assert!(new.is_empty(), "{new:?}");
    let wrong = check(&setup("1.18.2", Loader::Forge, Some("40.2.0")), &jar);
    assert!(
        wrong
            .iter()
            .any(|p| matches!(p, Problem::Wrong { id, .. } if id == "minecraft")),
        "{wrong:?}"
    );
    // A jar with `mcmod.info` alone is the old game's, read by every Forge as before.
    let alone = read_bytes(&zip_of(&[("mcmod.info", info.to_string().as_bytes())]));
    assert_eq!(alone.len(), 1);
    assert!(alone[0].mcmod);
    let jar = [Jar {
        file: "old.jar",
        manifests: &alone,
    }];
    assert!(check(&setup("1.12.2", Loader::Forge, None), &jar).is_empty());
    assert!(for_loader(&alone, Loader::Forge, "1.20.1").is_some());
    // The marker is not written when it is not set, so older answers read the same.
    let json = serde_json::to_value(&read[0]).unwrap();
    assert!(json.get("mcmod").is_none());
    let back: Manifest = serde_json::from_value(json).unwrap();
    assert!(!back.mcmod);
}

#[test]
fn mods_name_themselves_in_every_descriptor() {
    let names = |jar: &[u8]| -> Vec<Option<String>> {
        read_bytes(jar)
            .iter()
            .flat_map(|m| &m.mods)
            .map(|p| p.name.clone())
            .collect()
    };
    let fabric = fabric_jar(
        json!({"schemaVersion": 1, "id": "sodium", "version": "0.6.0", "name": " Sodium ",
               "provides": ["indium"]}),
        &[],
    );
    assert_eq!(names(&fabric), [Some("Sodium".to_owned()), None]);
    let quilt = json!({"schema_version": 1, "quilt_loader": {
        "id": "qsl", "version": "8.0.0", "metadata": {"name": "Quilt Standard Libraries"}}});
    assert_eq!(
        names(&zip_of(&[("quilt.mod.json", quilt.to_string().as_bytes())])),
        [Some("Quilt Standard Libraries".to_owned())]
    );
    let toml = r#"
modLoader="javafml"
loaderVersion="[47,)"
[[mods]]
modId="thermal_expansion"
version="12.0.3"
displayName="Thermal Expansion"
"#;
    assert_eq!(
        names(&zip_of(&[("META-INF/mods.toml", toml.as_bytes())])),
        [Some("Thermal Expansion".to_owned())]
    );
    let info = json!([{"modid": "cofhcore", "version": "4.6.6", "name": "CoFH Core"}]);
    let read = read_bytes(&zip_of(&[("mcmod.info", info.to_string().as_bytes())]));
    assert_eq!(read[0].mods[0].name.as_deref(), Some("CoFH Core"));
    assert!(read[0].is_clean());

    // A name no player should read is no name; the mod still counts.
    for junk in [
        json!(""),
        json!("   "),
        json!("${mod_name}"),
        json!("Two\nlines"),
        json!("Bell\u{7}"),
        json!("Right\u{202e}to left"),
        json!("Zero\u{200b}width"),
        json!("Soft\u{ad}hyphen"),
        json!("Arabic\u{61c}mark"),
        json!("Mongolian\u{180e}space"),
        json!("Line\u{2028}separator"),
        json!("Paragraph\u{2029}separator"),
        json!("a".repeat(65)),
        json!(42),
        json!(null),
    ] {
        let jar = fabric_jar(
            json!({"schemaVersion": 1, "id": "x", "version": "1", "name": junk}),
            &[],
        );
        let read = read_bytes(&jar);
        assert_eq!(read[0].mods[0].id, "x", "{junk}");
        assert_eq!(read[0].mods[0].name, None, "{junk}");
    }
    let long = fabric_jar(
        json!({"schemaVersion": 1, "id": "x", "version": "1", "name": "я".repeat(64)}),
        &[],
    );
    assert_eq!(names(&long), [Some("я".repeat(64))]);
    // A name from elsewhere (the catalog's answers) is checked as read.
    let mut odd = read_bytes(&fabric)[0].clone();
    odd.mods[0].name = Some("x\u{202e}".to_owned());
    assert!(!odd.is_clean());
}

#[test]
fn junk_is_no_mod() {
    assert!(read_bytes(b"").is_empty());
    assert!(read_bytes(b"PK\x03\x04 not really a zip").is_empty());
    assert!(read_bytes(&zip_of(&[("readme.txt", b"hello")])).is_empty());
    assert!(read_bytes(&zip_of(&[("fabric.mod.json", b"{not json")])).is_empty());
    assert!(read_bytes(&zip_of(&[("fabric.mod.json", b"{\"id\": \"Has Spaces\"}")])).is_empty());
    assert!(read_bytes(&zip_of(&[("fabric.mod.json", b"[1, 2]")])).is_empty());
    assert!(read_bytes(&zip_of(&[("META-INF/mods.toml", b"[[mods]\nmodId=")])).is_empty());
    assert!(
        read_bytes(&zip_of(&[(
            "META-INF/mods.toml",
            b"[[mods]]\nversion=\"1\""
        )]))
        .is_empty()
    );
    assert!(read_bytes(&zip_of(&[("mcmod.info", b"{}")])).is_empty());
    // A descriptor over the limit is not read.
    let big = json!({"id": "big", "pad": "x".repeat(1024 * 1024 + 1)}).to_string();
    assert!(read_bytes(&zip_of(&[("fabric.mod.json", big.as_bytes())])).is_empty());
    // A byte order mark is fine.
    let bom = format!("\u{feff}{}", json!({"id": "bom", "version": "1"}));
    assert_eq!(
        read_bytes(&zip_of(&[("fabric.mod.json", bom.as_bytes())])).len(),
        1
    );
    // Control characters in a version or a range are left out.
    let odd = json!({"id": "odd", "version": "1\n2", "depends": {"x": "1\u{0}"}});
    let read = read_bytes(&zip_of(&[("fabric.mod.json", odd.to_string().as_bytes())]));
    assert_eq!(read[0].mods[0].version, None);
    assert!(read[0].needs.is_empty());
}

#[test]
fn jars_inside_jars_stop_at_a_depth() {
    // Each level holds the next; only three levels are opened.
    let mut jar = fabric_mod("level5", "1", json!({}));
    for level in (0..5).rev() {
        jar = fabric_jar(
            json!({"id": format!("level{level}"), "version": "1", "jars": [{"file": "inner.jar"}]}),
            &[("inner.jar", jar)],
        );
    }
    let read = read_bytes(&jar);
    let ids: Vec<&str> = read[0].mods.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["level0", "level1", "level2", "level3"]);
    // A jar that names itself is opened a bounded number of times.
    let mut looping = fabric_jar(
        json!({"id": "loop", "version": "1", "jars": [{"file": "self.jar"}]}),
        &[],
    );
    for _ in 0..3 {
        looping = fabric_jar(
            json!({"id": "loop", "version": "1", "jars": vec![json!({"file": "self.jar"}); 300]}),
            &[("self.jar", looping)],
        );
    }
    assert_eq!(read_bytes(&looping)[0].mods.len(), 1);
}

// ----- whether a set starts -----

fn setup<'a>(game: &'a str, loader: Loader, version: Option<&'a str>) -> Setup<'a> {
    Setup {
        game,
        loader,
        loader_version: version,
        java: Some(21),
        side: Side::Client,
    }
}

fn run(setup: &Setup<'_>, jars: &[(&str, Vec<u8>)]) -> Vec<Problem> {
    let read: Vec<(&str, Vec<Manifest>)> = jars.iter().map(|(f, b)| (*f, read_bytes(b))).collect();
    let jars: Vec<Jar<'_>> = read
        .iter()
        .map(|(file, manifests)| Jar { file, manifests })
        .collect();
    check(setup, &jars)
}

#[test]
fn neoforge_reads_only_the_type_of_a_dependency() {
    // All The Arcanist Gear 21.3.2: Patchouli `mandatory=false` in neoforge.mods.toml,
    // which FML 4 does not read, so it is required and the game did not load without it.
    let toml = r#"
[[mods]]
modId="allthearcanistgear"
[[dependencies.allthearcanistgear]]
modId="patchouli"
mandatory=false
versionRange="[1.21-87,)"
[[dependencies.allthearcanistgear]]
modId="jei"
type="optional"
"#;
    let neo = read_bytes(&zip_of(&[("META-INF/neoforge.mods.toml", toml.as_bytes())]));
    let needs: Vec<&str> = neo[0].needs.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(needs, ["patchouli"]);
    // Forge's mods.toml still reads it.
    let forge =
        format!("{toml}[[dependencies.allthearcanistgear]]\nmodId=\"forge\"\nmandatory=true\n");
    let forge = read_bytes(&zip_of(&[("META-INF/mods.toml", forge.as_bytes())]));
    let needs: Vec<&str> = forge[0].needs.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(needs, ["forge"]);
}

#[test]
fn a_language_provider_too_new_for_the_game_is_caught() {
    // Simply Houses 1.1.5 "1.21.x": javafml 10, NeoForge for 1.21.9 and later.
    let toml = |range: &str| {
        format!(
            "modLoader=\"javafml\"\nloaderVersion=\"{range}\"\n[[mods]]\nmodId=\"simply_houses\"\n\
             [[dependencies.simply_houses]]\nmodId=\"neoforge\"\ntype=\"required\"\nversionRange=\"[21,)\"\n"
        )
    };
    let jar = zip_of(&[("META-INF/neoforge.mods.toml", toml("[10,)").as_bytes())]);
    let problems = run(
        &setup("1.21.1", Loader::NeoForge, Some("21.1.267")),
        &[("houses.jar", jar.clone())],
    );
    assert!(
        matches!(&problems[..], [Problem::Wrong { id, found, from: None, .. }]
            if id == "javafml" && found == "4.0.45"),
        "{problems:?}"
    );
    for game in ["1.21.10", "26.4"] {
        let fine = run(
            &setup(game, Loader::NeoForge, None),
            &[("houses.jar", jar.clone())],
        );
        assert!(fine.is_empty(), "{game}: {fine:?}");
    }
    let old = zip_of(&[("META-INF/neoforge.mods.toml", toml("[4,)").as_bytes())]);
    assert!(
        run(
            &setup("1.21.1", Loader::NeoForge, Some("21.1.267")),
            &[("houses.jar", old)]
        )
        .is_empty()
    );
    // On Forge the provider's version is Forge's major one.
    let forge = |range: &str| {
        zip_of(&[(
            "META-INF/mods.toml",
            format!("modLoader=\"javafml\"\nloaderVersion=\"{range}\"\n[[mods]]\nmodId=\"a\"\n")
                .as_bytes(),
        )])
    };
    let on = setup("1.20.1", Loader::Forge, Some("47.3.0"));
    assert!(run(&on, &[("a.jar", forge("[47,)"))]).is_empty());
    assert!(
        matches!(&run(&on, &[("a.jar", forge("[48,)"))])[..], [Problem::Wrong { found, .. }] if found == "47")
    );
    assert!(
        run(
            &setup("1.20.1", Loader::Forge, None),
            &[("a.jar", forge("[48,)"))]
        )
        .is_empty()
    );
}

#[test]
fn a_mod_made_for_a_later_game_version_is_caught() {
    // JEI for NeoForge tagged 1.21 on its page, asking for 1.21.1 inside.
    let toml = r#"
[[mods]]
modId="jei"
version="19.21.0.247"
[[dependencies.jei]]
modId="minecraft"
type="required"
versionRange="[1.21.1,1.22)"
[[dependencies.jei]]
modId="neoforge"
type="required"
versionRange="[21.1.0,)"
"#;
    let jar = zip_of(&[("META-INF/neoforge.mods.toml", toml.as_bytes())]);
    let problems = run(
        &setup("1.21", Loader::NeoForge, Some("21.0.167")),
        &[("jei.jar", jar.clone())],
    );
    assert_eq!(
        problems,
        [
            Problem::Wrong {
                file: "jei.jar".into(),
                by: "jei".into(),
                id: "minecraft".into(),
                versions: strings(&["[1.21.1,1.22)"]),
                found: "1.21".into(),
                from: None,
            },
            Problem::Wrong {
                file: "jei.jar".into(),
                by: "jei".into(),
                id: "neoforge".into(),
                versions: strings(&["[21.1.0,)"]),
                found: "21.0.167".into(),
                from: None,
            }
        ]
    );
    assert!(
        run(
            &setup("1.21.1", Loader::NeoForge, Some("21.1.77")),
            &[("jei.jar", jar.clone())]
        )
        .is_empty()
    );
    // Without the loader's version, only the game is checked.
    assert_eq!(
        run(&setup("1.21", Loader::NeoForge, None), &[("jei.jar", jar)]).len(),
        1
    );
}

#[test]
fn a_loader_takes_mods_for_the_versions_it_names_beside_its_own() {
    // JEI's release for NeoForge 1.21.1 asks for [1.21, 1.21.1), and
    // NeoForge on 1.21.1 runs it: it also takes mods made for 1.21.
    let toml = r#"
[[mods]]
modId="jei"
version="19.64.0.455"
[[dependencies.jei]]
modId="neoforge"
type="required"
versionRange="[21.1.238,)"
[[dependencies.jei]]
modId="minecraft"
type="required"
versionRange="[1.21, 1.21.1)"
"#;
    let jei = zip_of(&[("META-INF/neoforge.mods.toml", toml.as_bytes())]);
    assert!(
        run(
            &setup("1.21.1", Loader::NeoForge, Some("21.1.264")),
            &[("jei.jar", jei.clone())]
        )
        .is_empty()
    );
    // Only where the loader says so: not on 1.21.2.
    assert_eq!(
        run(
            &setup("1.21.2", Loader::NeoForge, Some("21.2.1")),
            &[("jei.jar", jei)]
        )
        .len(),
        1
    );

    let mod_for = |minecraft: &str, loader: &str, range: &str| {
        let toml = format!(
            "[[mods]]\nmodId=\"tool\"\nversion=\"1.0\"\n\
             [[dependencies.tool]]\nmodId=\"minecraft\"\nmandatory=true\nversionRange=\"{minecraft}\"\n\
             [[dependencies.tool]]\nmodId=\"{loader}\"\nmandatory=true\nversionRange=\"{range}\"\n"
        );
        let name = if loader == "neoforge" {
            "META-INF/neoforge.mods.toml"
        } else {
            "META-INF/mods.toml"
        };
        zip_of(&[(name, toml.as_bytes())])
    };
    let starts = |setup: &Setup<'_>, jar: Vec<u8>| run(setup, &[("tool.jar", jar)]).is_empty();
    // NeoForge 21.0.166, the build for 1.21, counts on 1.21.1.
    assert!(starts(
        &setup("1.21.1", Loader::NeoForge, Some("21.1.264")),
        mod_for("[1.21.1]", "neoforge", "[21.0.166]")
    ));
    assert!(!starts(
        &setup("1.21.1", Loader::NeoForge, Some("21.1.264")),
        mod_for("[1.21.1]", "neoforge", "[21.0.167]")
    ));
    assert!(starts(
        &setup("1.21.8", Loader::NeoForge, Some("21.8.52")),
        mod_for("[1.21.7]", "neoforge", "[21.7.26-beta,)")
    ));
    assert!(starts(
        &setup("1.19.2", Loader::Forge, Some("43.5.0")),
        mod_for("[1.19.1]", "forge", "[42.0.9,)")
    ));
    assert!(starts(
        &setup("1.20.1", Loader::Forge, Some("47.4.0")),
        mod_for("[1.20.1]", "forge", "[47.1.79]")
    ));
    assert!(starts(
        &setup("1.21.1", Loader::Forge, Some("52.1.0")),
        mod_for("[1.21, 1.21.1)", "forge", "[51.0.33,)")
    ));
    // Forge on 1.20.1 takes no other game version.
    assert!(!starts(
        &setup("1.20.1", Loader::Forge, Some("47.4.0")),
        mod_for("[1.20]", "forge", "[47,)")
    ));
}

#[test]
fn needs_are_checked_across_the_set() {
    let mine = fabric_mod(
        "mine",
        "1.0",
        json!({"fabricloader": ">=0.16", "fabric-api": ">=0.100", "cloth-config": "*", "java": ">=21",
               "mixinextras": ">=0.3"}),
    );
    let old_api = fabric_jar(
        json!({"id": "fabric-api", "version": "0.92.2+1.20.1", "provides": ["fabric"]}),
        &[],
    );
    let new_api = fabric_mod("fabric-api", "0.110.0+1.21.1", json!({}));
    let fabric = setup("1.21.1", Loader::Fabric, Some("0.15.11"));
    let problems = run(&fabric, &[("mine.jar", mine.clone()), ("api.jar", old_api)]);
    let kinds: Vec<(&str, &str)> = problems
        .iter()
        .map(|p| match p {
            Problem::Missing { id, .. } => ("missing", id.as_str()),
            Problem::Wrong { id, .. } => ("wrong", id.as_str()),
            _ => ("other", ""),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("missing", "cloth-config"),
            ("wrong", "fabric-api"),
            ("wrong", "fabricloader")
        ]
    );
    assert!(problems.contains(&Problem::Wrong {
        file: "mine.jar".into(),
        by: "mine".into(),
        id: "fabric-api".into(),
        versions: strings(&[">=0.100"]),
        found: "0.92.2+1.20.1".into(),
        from: Some("api.jar".into()),
    }));
    let cloth = fabric_mod("cloth-config", "15.0.140", json!({}));
    let fine = setup("1.21.1", Loader::Fabric, Some("0.16.9"));
    assert!(
        run(
            &fine,
            &[
                ("mine.jar", mine.clone()),
                ("api.jar", new_api.clone()),
                ("cloth.jar", cloth.clone())
            ]
        )
        .is_empty()
    );
    // Java 17 is too old for it.
    let mut java17 = fine;
    java17.java = Some(17);
    let problems = run(
        &java17,
        &[
            ("mine.jar", mine.clone()),
            ("api.jar", new_api.clone()),
            ("cloth.jar", cloth.clone()),
        ],
    );
    assert!(
        matches!(&problems[..], [Problem::Wrong { id, .. }] if id == "java"),
        "{problems:?}"
    );
    // Quilt runs the same Fabric mods.
    let quilt = setup("1.21.1", Loader::Quilt, Some("0.27.1"));
    assert!(
        run(
            &quilt,
            &[
                ("mine.jar", mine),
                ("api.jar", new_api),
                ("cloth.jar", cloth)
            ]
        )
        .is_empty()
    );
}

#[test]
fn a_mod_inside_another_counts_as_there() {
    let lib = fabric_mod("cloth-config", "15.0.140", json!({}));
    let bundle = fabric_jar(
        json!({"id": "bundle", "version": "1", "jars": [{"file": "META-INF/jars/cloth.jar"}]}),
        &[("META-INF/jars/cloth.jar", lib.clone())],
    );
    let user = fabric_mod("user", "1", json!({"cloth-config": ">=15"}));
    let fabric = setup("1.21.1", Loader::Fabric, Some("0.16.9"));
    assert!(
        run(
            &fabric,
            &[("user.jar", user), ("bundle.jar", bundle.clone())]
        )
        .is_empty()
    );
    // The same library inside a jar and on its own is no clash; two files
    // of the same mod are.
    assert!(
        run(
            &fabric,
            &[("bundle.jar", bundle), ("cloth.jar", lib.clone())]
        )
        .is_empty()
    );
    assert_eq!(
        run(
            &fabric,
            &[("cloth-a.jar", lib.clone()), ("cloth-b.jar", lib)]
        ),
        [Problem::Twice {
            id: "cloth-config".into(),
            files: strings(&["cloth-a.jar", "cloth-b.jar"]),
        }]
    );
}

#[test]
fn breaks_are_caught_whichever_mod_says_so() {
    let optifabric = fabric_mod("optifabric", "1.14.3", json!({}));
    let sodium = fabric_jar(
        json!({"id": "sodium", "version": "0.6.0", "breaks": {"optifabric": "*", "iris": "<1.8"}}),
        &[],
    );
    let iris = fabric_mod("iris", "1.7.2", json!({}));
    let fabric = setup("1.21.1", Loader::Fabric, Some("0.16.9"));
    let problems = run(
        &fabric,
        &[
            ("optifabric.jar", optifabric),
            ("sodium.jar", sodium.clone()),
            ("iris.jar", iris),
        ],
    );
    let ids: Vec<&str> = problems
        .iter()
        .map(|p| match p {
            Problem::Breaks { id, file, .. } => {
                assert_eq!(file, "sodium.jar");
                id.as_str()
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ids, ["iris", "optifabric"]);
    let newer_iris = fabric_mod("iris", "1.8.1", json!({}));
    assert!(run(&fabric, &[("sodium.jar", sodium), ("iris.jar", newer_iris)]).is_empty());
}

#[test]
fn mods_for_another_loader_and_sides_are_told_apart() {
    let forge = zip_of(&[(
        "META-INF/mods.toml",
        b"[[mods]]\nmodId=\"jei\"\nversion=\"15.0\"\n" as &[u8],
    )]);
    let fabric = setup("1.21.1", Loader::Fabric, Some("0.16.9"));
    assert_eq!(
        run(&fabric, &[("jei.jar", forge.clone())]),
        [Problem::OtherLoader {
            file: "jei.jar".into(),
            loader: Loader::Forge,
        }]
    );
    // NeoForge for 1.20.1 still runs Forge's mods, and gives `forge`.
    let forge_dep = zip_of(&[(
        "META-INF/mods.toml",
        b"[[mods]]\nmodId=\"a\"\n[[dependencies.a]]\nmodId=\"forge\"\nmandatory=true\nversionRange=\"[47,)\"\n" as &[u8],
    )]);
    assert!(
        run(
            &setup("1.20.1", Loader::NeoForge, Some("47.1.106")),
            &[("a.jar", forge_dep.clone())]
        )
        .is_empty()
    );
    assert_eq!(
        run(
            &setup("1.21.1", Loader::NeoForge, Some("21.1.77")),
            &[("a.jar", forge_dep)]
        )
        .len(),
        1
    );
    // A library jar is no mod.
    assert!(
        run(
            &fabric,
            &[("lib.jar", zip_of(&[("a/B.class", b"\xca\xfe")]))]
        )
        .is_empty()
    );

    // A client mod on a server: not loaded, so what it needs does not count.
    let client = fabric_jar(
        json!({"id": "minimap", "version": "1", "environment": "client", "depends": {"cloth-config": "*"}}),
        &[],
    );
    let user = fabric_mod("user", "1", json!({"minimap": "*"}));
    let mut server = fabric;
    server.side = Side::Server;
    assert_eq!(
        run(
            &server,
            &[("minimap.jar", client.clone()), ("user.jar", user)]
        ),
        [Problem::Missing {
            file: "user.jar".into(),
            by: "user".into(),
            id: "minimap".into(),
            versions: Vec::new(),
        }]
    );
    assert_eq!(run(&fabric, &[("minimap.jar", client)]).len(), 1);
}

#[test]
fn what_cannot_be_compared_is_taken_as_fine() {
    let dev = fabric_mod("dev", "${version}", json!({}));
    let user = fabric_mod(
        "user",
        "1",
        json!({"dev": ">=2.0", "minecraft": ">=mc1.21"}),
    );
    let fabric = setup("1.21.1", Loader::Fabric, Some("0.16.9"));
    assert!(run(&fabric, &[("dev.jar", dev), ("user.jar", user.clone())]).is_empty());
    // A snapshot cannot be compared with a release.
    let snapshot = setup("24w14a", Loader::Fabric, Some("0.16.9"));
    let needs_release = fabric_mod("r", "1", json!({"minecraft": ">=1.21"}));
    assert!(run(&snapshot, &[("r.jar", needs_release)]).is_empty());
}

#[test]
fn the_descriptor_a_loader_reads_is_picked() {
    let fabric = read_bytes(&fabric_mod("a", "1", json!({})));
    let quilt = read_bytes(&zip_of(&[
        (
            "quilt.mod.json",
            json!({"quilt_loader": {"id": "a", "version": "1"}})
                .to_string()
                .as_bytes(),
        ),
        (
            "fabric.mod.json",
            json!({"id": "a", "version": "1"}).to_string().as_bytes(),
        ),
    ]));
    assert_eq!(quilt.len(), 2);
    assert_eq!(
        for_loader(&quilt, Loader::Quilt, "1.21.1").map(|m| m.loader),
        Some(Loader::Quilt)
    );
    assert_eq!(
        for_loader(&quilt, Loader::Fabric, "1.21.1").map(|m| m.loader),
        Some(Loader::Fabric)
    );
    assert_eq!(
        for_loader(&fabric, Loader::Quilt, "1.21.1").map(|m| m.loader),
        Some(Loader::Fabric)
    );
    assert!(for_loader(&fabric, Loader::Forge, "1.21.1").is_none());
}

#[test]
fn manifests_from_elsewhere_are_checked() {
    let read = read_bytes(&fabric_mod(
        "sodium",
        "0.6.0",
        json!({"minecraft": ">=1.21", "fabricloader": ">=0.16"}),
    ));
    assert!(read[0].is_clean());
    // As the catalog gives them back.
    let back: Vec<Manifest> = serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
    assert_eq!(back, read);
    assert!(back[0].is_clean());

    let bad = |change: &dyn Fn(&mut Manifest)| {
        let mut m = read[0].clone();
        change(&mut m);
        !m.is_clean()
    };
    assert!(bad(&|m| m.mods.clear()));
    assert!(bad(&|m| m.mods[0].id = "Sodium".to_owned()));
    assert!(bad(&|m| m.mods[0].id = "a\u{202e}b".to_owned()));
    assert!(bad(&|m| m.mods[0].id = "x".repeat(65)));
    assert!(bad(&|m| m.mods[0].version = Some("1.0\u{7}".to_owned())));
    assert!(bad(&|m| m.mods[0].version = Some("${version}".to_owned())));
    assert!(bad(&|m| m.mods[0].version = Some("1".repeat(129))));
    assert!(bad(&|m| m.needs[0].by = "../x".to_owned()));
    assert!(bad(&|m| m.needs[0].versions = vec!["1\n2".to_owned()]));
    assert!(bad(&|m| m.needs[0].versions = vec!["1".to_owned(); 17]));
    assert!(bad(&|m| m.breaks.push(Need {
        by: "sodium".to_owned(),
        id: "".to_owned(),
        versions: Vec::new(),
        side: Side::Both,
    })));
    // Junk does not deserialize at all.
    for junk in [
        json!([{"loader": "rift", "mods": []}]),
        json!([{"loader": "fabric"}]),
        json!([{"loader": "fabric", "mods": [{"id": 5}]}]),
        json!({"loader": "fabric"}),
    ] {
        assert!(serde_json::from_value::<Vec<Manifest>>(junk).is_err());
    }
}

#[test]
fn optifine_and_what_does_not_start_with_it_are_known() {
    let optifine = zip_of(&[
        ("net/optifine/Config.class", b"\xca\xfe"),
        ("optifine/Installer.class", b"\xca\xfe"),
    ]);
    let read = read_bytes(&optifine);
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].loader, Loader::Forge);
    assert_eq!(read[1].loader, Loader::Fabric);
    assert_eq!(read[0].mods[0].id, "optifine");
    assert_eq!(read[0].mods[0].side, Side::Client);
    // A mod that only mentions it is no OptiFine.
    let mentions = zip_of(&[
        ("fabric.mod.json", br#"{"id": "compat", "version": "1"}"#),
        ("net/optifine/Shim.class", b"\xca\xfe"),
    ]);
    assert_eq!(read_bytes(&mentions)[0].mods[0].id, "compat");
    assert!(read_bytes(&zip_of(&[("a/B.class", b"\xca\xfe")])).is_empty());

    let sodium = fabric_mod("sodium", "0.6.0", json!({}));
    let jars = [("sodium.jar", sodium), ("optifine.jar", optifine)];
    let fabric = setup("1.21.1", Loader::Fabric, Some("0.16.14"));
    // Neither says so.
    assert!(run(&fabric, &jars).is_empty());
    let known = clashes();
    assert!(known.iter().all(Clash::is_clean));
    let read: Vec<(&str, Vec<Manifest>)> = jars.iter().map(|(f, b)| (*f, read_bytes(b))).collect();
    let set: Vec<Jar<'_>> = read
        .iter()
        .map(|(file, manifests)| Jar { file, manifests })
        .collect();
    assert_eq!(
        check_with(&fabric, &set, &known),
        [Problem::Breaks {
            file: "sodium.jar".to_owned(),
            by: "sodium".to_owned(),
            id: "optifine".to_owned(),
            found: None,
            from: Some("optifine.jar".to_owned()),
        }]
    );
    // On a server OptiFine is not there.
    let server = Setup {
        side: Side::Server,
        ..fabric
    };
    assert!(check_with(&server, &set, &known).is_empty());

    for bad in [
        ("Sodium", "optifine"),
        ("sodium", "sodium"),
        ("", "x"),
        ("a b", "c"),
    ] {
        let clash = Clash {
            a: bad.0.to_owned(),
            b: bad.1.to_owned(),
        };
        assert!(!clash.is_clean(), "{bad:?}");
    }
}

mod natives {
    use super::zip_of;
    use crate::{Platform, natives_bytes};

    fn elf(little: bool, machine: u16) -> Vec<u8> {
        let mut head = vec![0x7F, b'E', b'L', b'F', 2, if little { 1 } else { 2 }, 1, 0];
        head.resize(18, 0);
        head.extend(if little {
            machine.to_le_bytes()
        } else {
            machine.to_be_bytes()
        });
        head.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        head
    }

    const PE: &[u8] = b"MZ\x90\0\x03\0\0\0";
    const MACHO: &[u8] = &[0xCF, 0xFA, 0xED, 0xFE, 7, 0, 0, 1];

    #[test]
    fn library_names_are_known_by_their_endings() {
        use crate::natives::is_library_name;
        for name in [
            "natives/windows-x64/libopus4j.dll",
            "de/fabmax/physxjni/macos/libPhysXJniBindings_64.dylib",
            "libjinput-osx.jnilib",
            "natives/linux-aarch64/librnnoise4j.so",
            "lib/libfoo.so.1",
            "lib\\LIBFOO.SO.1.2.3",
            "X.DLL",
        ] {
            assert!(is_library_name(name), "{name}");
        }
        for name in [
            ".so",
            "dll",
            "a.dll/",
            "notes.solution",
            "libfoo.so.",
            "libfoo.so.x",
            "libfoo.so.1..2",
            "readme.so.txt",
            "a.class",
            "",
        ] {
            assert!(!is_library_name(name), "{name}");
        }
        assert!(!is_library_name(&format!("{}.dll", "a".repeat(300))));
    }

    #[test]
    fn the_bytes_decide_whom_a_library_is_for() {
        use crate::natives::platform_of;
        assert_eq!(platform_of(PE), Some(Platform::Windows));
        assert_eq!(platform_of(MACHO), Some(Platform::MacosX64));
        assert_eq!(
            platform_of(&[0xFE, 0xED, 0xFA, 0xCE]),
            Some(Platform::Macos)
        );
        // A universal Mach-O (two parts) against a Java class (major 52).
        assert_eq!(
            platform_of(&[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 2]),
            Some(Platform::Macos)
        );
        assert_eq!(platform_of(&[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 52]), None);
        assert_eq!(platform_of(&[0xCA, 0xFE, 0xBA, 0xBE]), None);
        assert_eq!(platform_of(&elf(true, 62)), Some(Platform::LinuxX64));
        assert_eq!(platform_of(&elf(true, 3)), Some(Platform::Linux));
        assert_eq!(platform_of(&elf(true, 183)), Some(Platform::AndroidArm64));
        assert_eq!(platform_of(&elf(true, 40)), Some(Platform::AndroidArm32));
        assert_eq!(platform_of(&elf(false, 183)), Some(Platform::AndroidArm64));
        assert_eq!(platform_of(&elf(false, 62)), Some(Platform::LinuxX64));
        // Junk: cut short, an unknown byte order, a script, a letter, nothing.
        assert_eq!(platform_of(&elf(true, 183)[..19]), None);
        let mut odd = elf(true, 183);
        odd[5] = 7;
        assert_eq!(platform_of(&odd), None);
        assert_eq!(platform_of(b"#!/bin/sh\n"), None);
        assert_eq!(platform_of(b"M"), None);
        assert_eq!(platform_of(&[]), None);
    }

    /// Build a minimal valid ELF64 or ELF32 little-endian binary with PT_LOAD,
    /// PT_DYNAMIC (DT_NEEDED + DT_STRTAB), optional PT_INTERP and optional PT_NOTE.
    fn build_elf(
        is_64: bool,
        machine: u16,
        load_align: u64,
        needed: &[&str],
        interp: Option<&str>,
        note: Option<(&[u8], u32)>,
    ) -> Vec<u8> {
        let ehdr_len = if is_64 { 64usize } else { 52usize };
        let phent_len = if is_64 { 56usize } else { 32usize };
        let dynent_len = if is_64 { 16usize } else { 8usize };

        let mut phnum = 2usize; // PT_LOAD + PT_DYNAMIC
        if interp.is_some() {
            phnum += 1;
        }
        if note.is_some() {
            phnum += 1;
        }
        let phoff = ehdr_len;
        let data_start = phoff + phnum * phent_len;

        // Build strtab starting with a NUL byte.
        let mut strtab = vec![0u8];
        let mut needed_offs = Vec::new();
        for name in needed {
            needed_offs.push(strtab.len() as u64);
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
        }

        let strtab_off = data_start;
        let dyn_off = strtab_off + strtab.len();
        // DT_STRTAB + DT_STRSZ + needed.len() + DT_NULL
        let dyn_entries = needed_offs.len() + 3;
        let dyn_len = dyn_entries * dynent_len;

        let mut cursor = dyn_off + dyn_len;
        let interp_loc = interp.map(|s| {
            let off = cursor;
            let len = s.len() + 1;
            cursor += len;
            (off, len, s)
        });
        let note_loc = note.map(|(name, ntype)| {
            let off = cursor;
            let namesz = name.len();
            let padded = (namesz + 3) & !3;
            let len = 12 + padded;
            cursor += len;
            (off, len, name, ntype)
        });

        let total_len = cursor;
        let mut out = vec![0u8; total_len];
        out[0..4].copy_from_slice(b"\x7FELF");
        out[4] = if is_64 { 2 } else { 1 };
        out[5] = 1; // LE
        out[6] = 1; // EV_CURRENT
        out[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        out[18..20].copy_from_slice(&machine.to_le_bytes());

        if is_64 {
            out[32..40].copy_from_slice(&(phoff as u64).to_le_bytes());
            out[54..56].copy_from_slice(&(phent_len as u16).to_le_bytes());
            out[56..58].copy_from_slice(&(phnum as u16).to_le_bytes());
        } else {
            out[28..32].copy_from_slice(&(phoff as u32).to_le_bytes());
            out[42..44].copy_from_slice(&(phent_len as u16).to_le_bytes());
            out[44..46].copy_from_slice(&(phnum as u16).to_le_bytes());
        }

        let write_phdr = |buf: &mut [u8],
                          idx: usize,
                          p_type: u32,
                          off: usize,
                          vaddr: usize,
                          sz: usize,
                          align: u64| {
            let p = phoff + idx * phent_len;
            if is_64 {
                buf[p..p + 4].copy_from_slice(&p_type.to_le_bytes());
                buf[p + 8..p + 16].copy_from_slice(&(off as u64).to_le_bytes());
                buf[p + 16..p + 24].copy_from_slice(&(vaddr as u64).to_le_bytes());
                buf[p + 32..p + 40].copy_from_slice(&(sz as u64).to_le_bytes());
                buf[p + 40..p + 48].copy_from_slice(&(sz as u64).to_le_bytes());
                buf[p + 48..p + 56].copy_from_slice(&align.to_le_bytes());
            } else {
                buf[p..p + 4].copy_from_slice(&p_type.to_le_bytes());
                buf[p + 4..p + 8].copy_from_slice(&(off as u32).to_le_bytes());
                buf[p + 8..p + 12].copy_from_slice(&(vaddr as u32).to_le_bytes());
                buf[p + 16..p + 20].copy_from_slice(&(sz as u32).to_le_bytes());
                buf[p + 20..p + 24].copy_from_slice(&(sz as u32).to_le_bytes());
                buf[p + 28..p + 32].copy_from_slice(&(align as u32).to_le_bytes());
            }
        };

        let mut ph_i = 0;
        write_phdr(&mut out, ph_i, 1, 0, 0, total_len, load_align); // PT_LOAD
        ph_i += 1;
        write_phdr(&mut out, ph_i, 2, dyn_off, dyn_off, dyn_len, 8); // PT_DYNAMIC
        ph_i += 1;
        if let Some((off, len, s)) = interp_loc {
            write_phdr(&mut out, ph_i, 3, off, off, len, 1); // PT_INTERP
            ph_i += 1;
            out[off..off + s.len()].copy_from_slice(s.as_bytes());
            out[off + s.len()] = 0;
        }
        if let Some((off, len, name, ntype)) = note_loc {
            write_phdr(&mut out, ph_i, 4, off, off, len, 4); // PT_NOTE
            out[off..off + 4].copy_from_slice(&(name.len() as u32).to_le_bytes());
            out[off + 4..off + 8].copy_from_slice(&0u32.to_le_bytes());
            out[off + 8..off + 12].copy_from_slice(&ntype.to_le_bytes());
            out[off + 12..off + 12 + name.len()].copy_from_slice(name);
        }

        out[strtab_off..strtab_off + strtab.len()].copy_from_slice(&strtab);

        let mut d_i = 0;
        let mut write_dyn = |tag: u64, val: u64| {
            let p = dyn_off + d_i * dynent_len;
            d_i += 1;
            if is_64 {
                out[p..p + 8].copy_from_slice(&tag.to_le_bytes());
                out[p + 8..p + 16].copy_from_slice(&val.to_le_bytes());
            } else {
                out[p..p + 4].copy_from_slice(&(tag as u32).to_le_bytes());
                out[p + 4..p + 8].copy_from_slice(&(val as u32).to_le_bytes());
            }
        };
        write_dyn(5, strtab_off as u64); // DT_STRTAB
        write_dyn(10, strtab.len() as u64); // DT_STRSZ
        for off in needed_offs {
            write_dyn(1, off); // DT_NEEDED
        }
        write_dyn(0, 0); // DT_NULL
        out
    }

    #[test]
    fn arm_elf_abi_distinguishes_glibc_from_bionic_and_checks_page_alignment() {
        use crate::natives::platform_of;
        // Desktop Linux ARM64 linked against glibc: incompatible with Android.
        let glibc_arm64 = build_elf(true, 183, 65536, &["libc.so.6", "libm.so.6"], None, None);
        let jar = zip_of(&[
            ("natives/windows-x64/mod.dll", PE),
            ("natives/linux-aarch64/libmod.so", &glibc_arm64),
        ]);
        let found = natives_bytes(&jar);
        assert!(found.has(Platform::LinuxArm64));
        assert!(!found.has(Platform::AndroidArm64));
        assert!(found.computers_only_for(crate::AndroidArch::Arm64));
        assert_eq!(found.pc_only_words(), ["windows", "linux"]);
        assert!(!found.align_4k());

        // Desktop Linux ARM64 linked against X11 or musl: also desktop-only.
        let x11_arm64 = build_elf(true, 183, 65536, &["libX11.so.6"], None, None);
        assert_eq!(platform_of(&x11_arm64), Some(Platform::LinuxArm64));
        let musl_arm64 = build_elf(
            true,
            183,
            65536,
            &[],
            Some("/lib/ld-musl-aarch64.so.1"),
            None,
        );
        assert_eq!(platform_of(&musl_arm64), Some(Platform::LinuxArm64));
        let gnu_note_arm64 = build_elf(true, 183, 65536, &[], None, Some((b"GNU\0", 1)));
        assert_eq!(platform_of(&gnu_note_arm64), Some(Platform::LinuxArm64));

        // Android NDK ARM64 linked against Bionic + NT_GNU_BUILD_ID (type 3) + 16 KB aligned.
        let bionic_16k = build_elf(
            true,
            183,
            16384,
            &["libc.so", "liblog.so", "libdl.so"],
            None,
            Some((b"GNU\0", 3)),
        );
        let ok_jar = zip_of(&[
            ("natives/windows-x64/mod.dll", PE),
            ("natives/android-arm64/libmod.so", &bionic_16k),
        ]);
        let found = natives_bytes(&ok_jar);
        assert!(found.has(Platform::AndroidArm64));
        assert!(!found.computers_only_for(crate::AndroidArch::Arm64));
        assert!(found.supports_android(crate::AndroidArch::Arm64));
        assert!(!found.align_4k());
        assert_eq!(found.android_arch_words(), ["android-arm64"]);

        // Android ARM64 with 4 KB PT_LOAD alignment: compatible, flagged align-4k for Android 15+.
        let bionic_4k = build_elf(true, 183, 4096, &["libc.so", "libm.so"], None, None);
        let warn_jar = zip_of(&[("lib/arm64-v8a/libmod.so", &bionic_4k)]);
        let found = natives_bytes(&warn_jar);
        assert!(found.has(Platform::AndroidArm64));
        assert!(found.align_4k());
        assert_eq!(found.words(), ["android-arm64", "align-4k"]);
        let roundtrip = crate::Natives::from_words(found.words());
        assert_eq!(roundtrip, found);

        // 32-bit Android ARM only: incompatible with 64-bit Android, compatible with 32-bit Android.
        let bionic_arm32 = build_elf(false, 40, 4096, &["libc.so", "liblog.so"], None, None);
        let arm32_jar = zip_of(&[
            ("natives/windows/mod.dll", PE),
            ("natives/android-arm32/libmod.so", &bionic_arm32),
        ]);
        let found = natives_bytes(&arm32_jar);
        assert!(found.has(Platform::AndroidArm32));
        assert!(!found.supports_android(crate::AndroidArch::Arm64));
        assert!(found.supports_android(crate::AndroidArch::Arm32));
        assert_eq!(found.pc_only_words(), ["windows"]);
        assert_eq!(found.android_arch_words(), ["android-arm32"]);

        // Desktop Linux 32-bit ARM with glibc: incompatible with both Android ABIs.
        let glibc_arm32 = build_elf(false, 40, 4096, &["libc.so.6"], None, None);
        assert_eq!(platform_of(&glibc_arm32), Some(Platform::LinuxArm32));

        // Legacy "arm" word from older DB rows stays compatible during rolling re-index.
        let legacy = crate::Natives::from_words(["windows", "arm"]);
        assert!(legacy.supports_android(crate::AndroidArch::Arm64));
        assert!(legacy.supports_android(crate::AndroidArch::Arm32));
        assert!(!legacy.computers_only());
    }

    #[test]
    fn a_jar_is_for_computers_only_when_no_library_is_for_a_phone() {
        // Physics Mod 3.2.5: Windows, macOS and Linux on a computer.
        let linux = elf(true, 62);
        let physics = zip_of(&[
            ("de/fabmax/physxjni/windows/PhysX_64.dll", PE),
            (
                "de/fabmax/physxjni/macosarm/libPhysXJniBindings_64.dylib",
                MACHO,
            ),
            ("de/fabmax/physxjni/linux/libPhysXJniBindings_64.so", &linux),
            ("a/B.class", &[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65]),
        ]);
        let found = natives_bytes(&physics);
        assert!(found.computers_only());
        assert_eq!(found.words(), ["windows", "macos-x64", "linux-x64"]);
        assert_eq!(found.pc_only_words(), ["windows", "macos", "linux"]);
        // Simple Voice Chat with Android-compatible aarch64 binary.
        let arm = build_elf(true, 183, 16384, &["libc.so"], None, None);
        let voice = zip_of(&[
            ("natives/windows-x64/libopus4j.dll", PE),
            ("natives/linux-aarch64/libopus4j.so", &arm),
        ]);
        let found = natives_bytes(&voice);
        assert!(!found.computers_only() && found.has(Platform::AndroidArm64));
        // A library inside a jar inside the jar counts.
        let inner = zip_of(&[("lib/x.dll", PE)]);
        let outer = zip_of(&[("META-INF/jars/lib.jar", &inner), ("a.txt", b"hi")]);
        assert_eq!(natives_bytes(&outer).words(), ["windows"]);
        // Too deep is not read: a jar in a jar in a jar.
        let deep = zip_of(&[("x.jar", &zip_of(&[("y.jar", &inner)]))]);
        assert_eq!(
            natives_bytes(&zip_of(&[("z.jar", &deep)])).words(),
            Vec::<&str>::new()
        );
    }

    /// Build a minimal Windows PE header with the requested COFF machine id.
    fn build_pe(machine: u16) -> Vec<u8> {
        let mut buf = vec![0u8; 0x90];
        buf[0] = b'M';
        buf[1] = b'Z';
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        buf[0x80..0x84].copy_from_slice(b"PE\0\0");
        buf[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
        buf
    }

    /// Build a minimal little-endian 64-bit thin Mach-O header with `cputype`.
    fn build_macho_thin(cputype: u32) -> Vec<u8> {
        let mut buf = vec![0u8; 16];
        buf[0..4].copy_from_slice(&[0xCF, 0xFA, 0xED, 0xFE]);
        buf[4..8].copy_from_slice(&cputype.to_le_bytes());
        buf
    }

    /// Build a minimal universal (fat) Mach-O header listing `cputypes`.
    fn build_macho_universal(cputypes: &[u32]) -> Vec<u8> {
        let mut buf = Vec::with_capacity(8 + cputypes.len() * 20);
        buf.extend_from_slice(&[0xCA, 0xFE, 0xBA, 0xBE]);
        buf.extend_from_slice(&(cputypes.len() as u32).to_be_bytes());
        for &cpu in cputypes {
            buf.extend_from_slice(&cpu.to_be_bytes());
            buf.extend_from_slice(&[0u8; 16]);
        }
        buf
    }

    #[test]
    fn pe_and_macho_headers_detect_cpu_architectures_and_universal_binaries() {
        let win_x64 = build_pe(0x8664);
        let win_arm64 = build_pe(0xAA64);
        let win_x86 = build_pe(0x014C);
        let mac_arm64 = build_macho_thin(0x0100_000C);
        let mac_x64 = build_macho_thin(0x0100_0007);
        let mac_uni = build_macho_universal(&[0x0100_0007, 0x0100_000C]);
        let lin_x64 = elf(true, 62);

        let jar = zip_of(&[
            ("natives/win64/a.dll", &win_x64),
            ("natives/winarm/a.dll", &win_arm64),
            ("natives/mac/liba.dylib", &mac_uni),
            ("natives/lin64/liba.so", &lin_x64),
        ]);
        let found = natives_bytes(&jar);
        assert_eq!(
            found.words(),
            [
                "windows-x64",
                "windows-arm64",
                "macos-arm64",
                "macos-x64",
                "linux-x64"
            ]
        );
        assert_eq!(found.pc_only_words(), ["windows", "macos", "linux"]);

        assert_eq!(
            crate::natives::platform_of(&win_x86),
            Some(Platform::Windows)
        );
        assert_eq!(
            crate::natives::platform_of(&mac_arm64),
            Some(Platform::MacosArm64)
        );
        assert_eq!(
            crate::natives::platform_of(&mac_x64),
            Some(Platform::MacosX64)
        );
    }

    #[test]
    fn cross_platform_compatibility_distinguishes_optional_dll_from_mandatory_and_arch_mismatch() {
        use crate::{HostTarget, NativeCompat, Natives};

        // Pure Java: compatible everywhere.
        let pure = Natives::default();
        for host in [
            HostTarget::WindowsX64,
            HostTarget::MacosArm64,
            HostTarget::MacosX64,
            HostTarget::LinuxX64,
            HostTarget::AndroidArm64,
        ] {
            assert_eq!(pure.compatibility(host), NativeCompat::Compatible);
        }

        // Single Windows-only DLL: soft warning on macOS/Linux (often optional),
        // strong on Windows ARM64 (same-OS arch mismatch) and Android.
        let win_only = Natives::from_words(["windows-x64"]);
        assert_eq!(
            win_only.compatibility(HostTarget::WindowsX64),
            NativeCompat::Compatible
        );
        assert_eq!(
            win_only.compatibility(HostTarget::MacosArm64),
            NativeCompat::Incompatible {
                platforms: vec!["windows"],
                strong: false,
            }
        );
        assert_eq!(
            win_only.compatibility(HostTarget::WindowsArm64),
            NativeCompat::Incompatible {
                platforms: vec!["windows-x64"],
                strong: true,
            }
        );
        assert_eq!(
            win_only.compatibility(HostTarget::AndroidArm64),
            NativeCompat::Incompatible {
                platforms: vec!["windows"],
                strong: true,
            }
        );

        // Windows + Linux (no macOS): libraries for other systems alone are no
        // sign the mod needs one on macOS (CorgiLib in All the Mods 9).
        let win_lin = Natives::from_words(["windows-x64", "linux-x64"]);
        assert_eq!(
            win_lin.compatibility(HostTarget::MacosArm64),
            NativeCompat::Incompatible {
                platforms: vec!["windows", "linux"],
                strong: false,
            }
        );
        // CraftPresence: Discord's link needs a library on macOS and Linux only.
        let craft = Natives::from_words(["macos-x64", "linux-x64"]);
        assert!(matches!(
            craft.compatibility(HostTarget::WindowsX64),
            NativeCompat::Incompatible { strong: false, .. }
        ));
        assert!(matches!(
            craft.compatibility(HostTarget::MacosArm64),
            NativeCompat::Incompatible { strong: false, .. }
        ));
        assert_eq!(
            win_lin.compatibility(HostTarget::LinuxX64),
            NativeCompat::Compatible
        );

        // Intel-only macOS dylib: strong on Apple Silicon, compatible on Intel Mac.
        let intel_mac = Natives::from_words(["windows-x64", "macos-x64", "linux-x64"]);
        assert_eq!(
            intel_mac.compatibility(HostTarget::MacosX64),
            NativeCompat::Compatible
        );
        assert_eq!(
            intel_mac.compatibility(HostTarget::MacosArm64),
            NativeCompat::Incompatible {
                platforms: vec!["windows", "macos-x64", "linux"],
                strong: true,
            }
        );

        // Legacy coarse words remain compatible with their whole OS family.
        let legacy = Natives::from_words(["windows", "macos", "linux"]);
        assert_eq!(
            legacy.compatibility(HostTarget::MacosArm64),
            NativeCompat::Compatible
        );
        assert_eq!(
            legacy.compatibility(HostTarget::WindowsArm64),
            NativeCompat::Compatible
        );
        assert_eq!(
            legacy.compatibility(HostTarget::LinuxArm64),
            NativeCompat::Compatible
        );

        // Server-side manual overrides always produce strong incompatibility on matching hosts.
        assert_eq!(
            pure.compatibility_with_overrides(HostTarget::MacosArm64, &["macos-arm64"]),
            NativeCompat::Incompatible {
                platforms: vec![],
                strong: true,
            }
        );
        assert_eq!(
            pure.compatibility_with_overrides(HostTarget::MacosX64, &["macos-arm64"]),
            NativeCompat::Compatible
        );
        assert_eq!(
            pure.compatibility_with_overrides(HostTarget::MacosX64, &["macos"]),
            NativeCompat::Incompatible {
                platforms: vec![],
                strong: true,
            }
        );
    }

    #[test]
    fn junk_carries_no_libraries() {
        let arm = elf(true, 183);
        // Names that lie about their bytes, a broken nested jar, a library named like a
        // path out of the jar, and no archive at all.
        let liar = zip_of(&[
            ("fake.so", b"not a library at all"),
            ("fake.dll", b""),
            ("x.jar", b"PK\x03\x04 broken"),
            ("../../evil.so", &arm),
            ("notes/readme.md", b"MZ"),
        ]);
        let found = natives_bytes(&liar);
        assert_eq!(found.words(), ["android-arm64"]);
        assert!(!found.computers_only());
        assert!(natives_bytes(b"not a zip").is_empty());
        assert!(natives_bytes(&[]).is_empty());
        assert!(!natives_bytes(&zip_of(&[("a.class", b"MZ")])).computers_only());
        // Stored words round trip; unknown ones are dropped.
        assert_eq!(
            crate::Natives::from_words(["linux", "android-arm64", "align-4k", "<b>", ""]).words(),
            ["linux", "android-arm64", "align-4k"]
        );
    }

    /// A stored (not deflated) archive whose entries' last byte is flipped after the
    /// checksum was taken, so every read inflates the whole entry and then fails.
    fn zip_with_bad_crcs(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let mut ends = Vec::new();
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
            ends.push(zip.get_ref().unwrap().get_ref().len() - 1);
        }
        let mut out = zip.finish().unwrap().into_inner();
        for end in ends {
            out[end] ^= 0xFF;
        }
        out
    }

    #[test]
    fn reads_that_fail_their_check_are_charged_to_the_budget() {
        let mut lib = elf(true, 183);
        lib.resize(64 * 1024, 0x5A);
        let mut nested = zip_of(&[("a.txt", b"hello")]);
        nested.resize(48 * 1024, 0);
        let broken = zip_with_bad_crcs(&[("natives/libbad.so", &lib), ("inner.jar", &nested)]);
        // Both reads fail at the end, after the whole entry was inflated: the library is
        // judged by its head alone, the nested jar is left out, and both are paid for.
        assert_eq!(natives_bytes(&broken).words(), ["android-arm64"]);
        let (elf_bytes, jar_bytes) = crate::natives::charged(&broken);
        assert_eq!(elf_bytes, lib.len() as u64);
        assert_eq!(jar_bytes, nested.len() as u64);
    }

    /// A reader that says it is larger than any jar read, and reads nothing.
    struct Huge;

    impl std::io::Read for Huge {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("a jar this large is never read");
        }
    }

    impl std::io::Seek for Huge {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            Ok(match to {
                std::io::SeekFrom::End(_) => 4 << 30,
                _ => 0,
            })
        }
    }

    #[test]
    fn a_jar_too_large_is_not_read_at_all() {
        assert!(crate::natives(Huge).is_empty());
    }
}

mod risk_tests {
    use super::zip_of;
    use crate::{PhoneRisk, PhoneRisks, phone_risks_bytes};

    /// Build a minimal valid JVM `.class` header + constant pool with UTF-8 entries,
    /// optionally interleaved with a 2-slot `CONSTANT_Long` entry to verify slot accounting.
    fn class_with_utf8(entries: &[&str], with_long_before_last: bool) -> Vec<u8> {
        let mut out = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65];
        let extra_slots = if with_long_before_last && !entries.is_empty() {
            2
        } else {
            0
        };
        let cp_count = (1 + entries.len() + extra_slots) as u16;
        out.extend_from_slice(&cp_count.to_be_bytes());
        for (i, s) in entries.iter().enumerate() {
            if with_long_before_last && i + 1 == entries.len() {
                out.push(5); // CONSTANT_Long (8 bytes, 2 CP slots)
                out.extend_from_slice(&42u64.to_be_bytes());
            }
            out.push(1); // CONSTANT_Utf8
            out.extend_from_slice(&(s.len() as u16).to_be_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        out
    }

    #[test]
    fn detects_vulkan_desktop_gui_and_desktop_gl_from_constant_pool() {
        let vulkan = class_with_utf8(
            &["net/vulkanmod/Initializer", "org/lwjgl/vulkan/VK10"],
            true,
        );
        let gui = class_with_utf8(&["javax/swing/JFrame", "org/cef/CefApp"], false);
        let gl = class_with_utf8(
            &["org/lwjgl/opengl/GL46", "org/lwjgl/glfw/GLFWNativeWin32"],
            true,
        );

        let r1 = phone_risks_bytes(&zip_of(&[("a/Vulkan.class", &vulkan)]));
        assert!(r1.has(PhoneRisk::VulkanOnly));
        assert_eq!(r1.words(), ["vulkan_only"]);
        assert!(PhoneRisk::VulkanOnly.is_user_facing());

        let r2 = phone_risks_bytes(&zip_of(&[("a/Gui.class", &gui)]));
        assert!(r2.has(PhoneRisk::DesktopGui));
        assert!(PhoneRisk::DesktopGui.is_user_facing());

        let r3 = phone_risks_bytes(&zip_of(&[("a/Gl.class", &gl)]));
        assert!(r3.has(PhoneRisk::DesktopGl));
        assert!(!PhoneRisk::DesktopGl.is_user_facing());

        // Clean pure-Java mod triggers no risk flags.
        let clean = class_with_utf8(
            &["net/minecraft/client/Minecraft", "java/lang/Object"],
            false,
        );
        assert!(phone_risks_bytes(&zip_of(&[("a/Clean.class", &clean)])).is_empty());
    }

    #[test]
    fn detects_runtime_native_download_only_when_no_native_is_bundled() {
        let dl = class_with_utf8(
            &["java/lang/System", "load", "java/net/URL", "libfoo.so"],
            false,
        );
        let no_native = phone_risks_bytes(&zip_of(&[("a/Loader.class", &dl)]));
        assert!(no_native.has(PhoneRisk::RuntimeNativeDl));
        assert!(!PhoneRisk::RuntimeNativeDl.is_user_facing());

        // If the jar already bundles a native library, runtime_native_dl is suppressed.
        let with_native = phone_risks_bytes(&zip_of(&[
            ("a/Loader.class", &dl),
            ("natives/libfoo.so", b"\x7FELF"),
        ]));
        assert!(!with_native.has(PhoneRisk::RuntimeNativeDl));
    }

    #[test]
    fn corrupt_class_bytes_and_word_roundtrip_are_safe() {
        let truncated = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65, 0, 10, 1, 0, 200, b'a'];
        let bad_tag = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65, 0, 5, 99, 1, 2, 3];
        let jar = zip_of(&[
            ("a/Trunc.class", &truncated),
            ("a/BadTag.class", &bad_tag),
            ("a/NotClass.class", b"hello"),
        ]);
        assert!(phone_risks_bytes(&jar).is_empty());
        assert_eq!(
            PhoneRisks::from_words(["vulkan_only", "desktop_gl", "junk", ""]).words(),
            ["vulkan_only", "desktop_gl"]
        );
    }

    /// A zip whose single entry claims `claimed` bytes in both headers but inflates
    /// `real.len()` bytes.
    fn lying_zip(name: &str, real: &[u8], claimed: u32) -> Vec<u8> {
        let mut jar = zip_of(&[(name, real)]);
        let local = jar.windows(4).position(|w| w == b"PK\x03\x04").unwrap();
        jar[local + 22..local + 26].copy_from_slice(&claimed.to_le_bytes());
        let central = jar.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        jar[central + 24..central + 28].copy_from_slice(&claimed.to_le_bytes());
        jar
    }

    fn walk_with(jar: &[u8], class_bytes: u64, jar_bytes: u64) -> crate::risk::Budget {
        let mut budget = crate::risk::Budget {
            classes: 1000,
            class_bytes,
            jars: 1000,
            jar_bytes,
        };
        let mut state = crate::risk::ScanState::default();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(jar)).unwrap();
        crate::risk::walk(&mut zip, 0, &mut budget, &mut state);
        assert!(state.finish().is_empty());
        budget
    }

    #[test]
    fn an_entry_that_inflates_past_its_size_is_paid_for_and_stops_early() {
        // Claims 100 bytes, holds 1 MiB: the read stops at the claim and fails its
        // checksum, and the claim is still charged.
        let big = vec![0u8; 1024 * 1024];
        let class = lying_zip("a/Lie.class", &big, 100);
        assert_eq!(walk_with(&class, 1000, 1000).class_bytes, 900);
        let jar = lying_zip("META-INF/jars/lie.jar", &big, 100);
        assert_eq!(walk_with(&jar, 1000, 1000).jar_bytes, 900);
    }
}

#[test]
fn jars_inside_are_opened_once_each_from_a_budget_several_jars_share() {
    let inner = |id: &str| fabric_jar(serde_json::json!({ "id": id, "version": "1" }), &[]);
    let listed = |path: &str, times: usize| {
        serde_json::json!({
            "id": "outer", "version": "1",
            "jars": vec![serde_json::json!({ "file": path }); times],
        })
    };
    let a = fabric_jar(
        listed("META-INF/jars/a.jar", 5),
        &[("META-INF/jars/a.jar", inner("a"))],
    );
    let b = fabric_jar(
        listed("META-INF/jars/b.jar", 1),
        &[("META-INF/jars/b.jar", inner("b"))],
    );
    let mut budget = crate::Budget::new(2, u64::MAX);
    // A path listed five times is opened once.
    let read = crate::read_bytes_within(&a, &mut budget);
    assert!(read[0].mods.iter().any(|m| m.id == "a"), "{read:?}");
    assert!(!budget.spent());
    // The next jar of the same pack spends what is left.
    let read = crate::read_bytes_within(&b, &mut budget);
    assert!(read[0].mods.iter().any(|m| m.id == "b"), "{read:?}");
    assert!(budget.spent());
    // Spent: a jar's own descriptor is still read, the jars inside are not.
    let read = crate::read_bytes_within(&a, &mut budget);
    assert!(read[0].mods.iter().any(|m| m.id == "outer"), "{read:?}");
    assert!(!read[0].mods.iter().any(|m| m.id == "a"), "{read:?}");
}

// ----- what popular modpacks ship (2026-12-06: ten of the catalog's top packs) -----

fn forge_toml(id: &str, version: &str, deps: &str) -> Vec<u8> {
    format!(
        "modLoader=\"javafml\"\nloaderVersion=\"[47,)\"\n[[mods]]\nmodId=\"{id}\"\nversion=\"{version}\"\n{deps}"
    )
    .into_bytes()
}

#[test]
fn dependencies_of_a_mod_the_jar_does_not_have_are_not_read() {
    // Farsight names its mod `farsight_view` and its needs `farsight`: Forge never
    // reads them, and the too-new Cupboard they ask for starts fine.
    let deps = "[[dependencies.farsight]]\nmodId=\"cupboard\"\nmandatory=true\nversionRange=\"[1.20.2-1.5,)\"\n";
    let farsight = read_bytes(&zip_of(&[(
        "META-INF/mods.toml",
        &forge_toml("farsight_view", "4.5", deps),
    )]));
    assert!(farsight[0].needs.iter().all(|n| n.id != "cupboard"));
    let cupboard = read_bytes(&zip_of(&[(
        "META-INF/mods.toml",
        &forge_toml("cupboard", "1.20.1-2.7", ""),
    )]));
    let jars = [
        Jar {
            file: "farsight.jar",
            manifests: &farsight,
        },
        Jar {
            file: "cupboard.jar",
            manifests: &cupboard,
        },
    ];
    assert!(check(&setup("1.20.1", Loader::Forge, Some("47.4.0")), &jars).is_empty());
}

#[test]
fn a_mods_toml_for_forge_and_neoforge_is_read_by_forge() {
    // Terralith, Packet Fixer: optional entries for both loaders.
    let deps = "[[dependencies.terralith]]\nmodId=\"forge\"\nmandatory=false\nversionRange=\"[46,)\"\n\
                [[dependencies.terralith]]\nmodId=\"neoforge\"\nmandatory=false\nversionRange=\"[20.2,)\"\n";
    let toml = forge_toml("terralith", "2.5.4", deps);
    let read = read_bytes(&zip_of(&[
        ("META-INF/neoforge.mods.toml", toml.as_slice()),
        ("META-INF/mods.toml", toml.as_slice()),
    ]));
    let loaders: Vec<Loader> = read.iter().map(|m| m.loader).collect();
    assert_eq!(loaders, [Loader::NeoForge, Loader::Forge]);
    let jars = [Jar {
        file: "terralith.jar",
        manifests: &read,
    }];
    assert!(check(&setup("1.20.1", Loader::Forge, Some("47.4.0")), &jars).is_empty());
}

#[test]
fn mcmod_info_names_no_game_and_no_twins() {
    // ReAuth says `[1.12]`; WAIM and Career Bees both kept the example's
    // `examplemod`. Forge 1.12.2 starts them all (StoneBlock, All the Mods 3).
    let reauth = json!([{"modid": "reauth", "version": "4.0.7", "mcversion": "[1.12]"}]);
    let example = json!([{"modid": "examplemod", "version": "1.0.0", "mcversion": "1.12.2"}]);
    let a = read_bytes(&zip_of(&[("mcmod.info", reauth.to_string().as_bytes())]));
    let b = read_bytes(&zip_of(&[("mcmod.info", example.to_string().as_bytes())]));
    let c = read_bytes(&zip_of(&[("mcmod.info", example.to_string().as_bytes())]));
    let jars = [
        Jar {
            file: "reauth.jar",
            manifests: &a,
        },
        Jar {
            file: "waim.jar",
            manifests: &b,
        },
        Jar {
            file: "careerbees.jar",
            manifests: &c,
        },
    ];
    assert!(check(&setup("1.12.2", Loader::Forge, Some("14.23.5.2860")), &jars).is_empty());
}

#[test]
fn newer_forge_keeps_the_newest_of_two_copies() {
    let old = read_bytes(&zip_of(&[(
        "META-INF/mods.toml",
        &forge_toml("computercraft", "1.113.1", ""),
    )]));
    let new = read_bytes(&zip_of(&[(
        "META-INF/mods.toml",
        &forge_toml("computercraft", "1.116.1", ""),
    )]));
    let jars = [
        Jar {
            file: "cc-1.113.1.jar",
            manifests: &old,
        },
        Jar {
            file: "cc-1.116.1.jar",
            manifests: &new,
        },
    ];
    // All the Mods 9 ships both; Forge 1.20.1 starts the newest.
    assert!(check(&setup("1.20.1", Loader::Forge, Some("47.4.0")), &jars).is_empty());
    assert!(check(&setup("1.20.1", Loader::NeoForge, Some("47.1.106")), &jars).is_empty());
    // Older Forge stops on it.
    assert!(
        check(&setup("1.16.5", Loader::Forge, Some("36.2.0")), &jars)
            .iter()
            .any(|p| matches!(p, Problem::Twice { .. }))
    );
    // A copy that is not a jar's first mod is still one too many.
    let two = format!(
        "{}[[mods]]\nmodId=\"computercraft\"\nversion=\"1.0\"\n",
        String::from_utf8(forge_toml("bundle", "1.0", "")).unwrap()
    );
    let bundle = read_bytes(&zip_of(&[("META-INF/mods.toml", two.as_bytes())]));
    let jars = [
        Jar {
            file: "cc-1.116.1.jar",
            manifests: &new,
        },
        Jar {
            file: "bundle.jar",
            manifests: &bundle,
        },
    ];
    assert!(matches!(
        check(&setup("1.20.1", Loader::Forge, Some("47.4.0")), &jars)[..],
        [Problem::Twice { .. }]
    ));
}

/// A class file whose only annotation is `@Mod(modid, dependencies)` of `kind`.
fn mod_class(kind: &str, id: &str, dependencies: &str) -> Vec<u8> {
    let utf8 = |out: &mut Vec<u8>, text: &str| {
        out.push(1);
        out.extend_from_slice(&(text.len() as u16).to_be_bytes());
        out.extend_from_slice(text.as_bytes());
    };
    let mut c = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 52, 0, 11];
    utf8(&mut c, "a/Addon"); // 1
    c.extend_from_slice(&[7, 0, 1]); // 2
    utf8(&mut c, "java/lang/Object"); // 3
    c.extend_from_slice(&[7, 0, 3]); // 4
    utf8(&mut c, "RuntimeVisibleAnnotations"); // 5
    utf8(&mut c, kind); // 6
    utf8(&mut c, "modid"); // 7
    utf8(&mut c, id); // 8
    utf8(&mut c, "dependencies"); // 9
    utf8(&mut c, dependencies); // 10
    // Public, this, super, no interfaces, fields or methods, one attribute.
    c.extend_from_slice(&[0, 33, 0, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 1, 0, 5]);
    let body = [0, 1, 0, 6, 0, 2, 0, 7, b's', 0, 8, 0, 9, b's', 0, 10];
    c.extend_from_slice(&(body.len() as u32).to_be_bytes());
    c.extend_from_slice(&body);
    c
}

#[test]
fn old_forge_mods_need_what_their_mod_annotation_requires() {
    // XNet for 1.12.2 names McJtyLib only in its code.
    let info = json!([{"modid": "xnet", "version": "1.8.2", "mcversion": "1.12.2"}]);
    let deps = "required-after:mcjtylib_ng@[3.5.0,);after:rftools@[7.50,);required-after:forge@[14.23,);required:Baubles";
    let class = mod_class("Lnet/minecraftforge/fml/common/Mod;", "XNet", deps);
    let read = read_bytes(&zip_of(&[
        ("mcmod.info", info.to_string().as_bytes()),
        ("mcjty/xnet/XNet.class", &class),
    ]));
    let needs: Vec<&str> = read[0].needs.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(needs, ["minecraft", "mcjtylib_ng", "baubles"]);
    assert!(read[0].needs.iter().all(|n| n.by == "xnet"));
    // 1.7.10's annotation too; a class of a mod the jar does not name adds nothing.
    let old = mod_class(
        "Lcpw/mods/fml/common/Mod;",
        "xnet",
        "required-after:CoFHCore",
    );
    let other = mod_class("Lcpw/mods/fml/common/Mod;", "shaded", "required-after:x");
    let read = read_bytes(&zip_of(&[
        ("mcmod.info", info.to_string().as_bytes()),
        ("a/A.class", &old),
        ("b/B.class", &other),
    ]));
    let needs: Vec<&str> = read[0].needs.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(needs, ["minecraft", "cofhcore"]);
    // Junk where a class should be is passed over.
    let mut cut = class.clone();
    cut.truncate(class.len() - 5);
    let read = read_bytes(&zip_of(&[
        ("mcmod.info", info.to_string().as_bytes()),
        ("a/A.class", &cut),
        (
            "b/B.class",
            b"\xCA\xFE\xBA\xBELnet/minecraftforge/fml/common/Mod;",
        ),
    ]));
    assert_eq!(read[0].needs.len(), 1);
}

#[test]
fn a_mod_that_needs_another_loader_is_that_loaders() {
    // A NeoForge mod whose `mods.toml` also names Forge, as optional: Forge reads
    // it and stops on the missing NeoForge.
    let toml = r#"
modLoader="javafml"
loaderVersion="[1,)"
[[mods]]
modId="skinlayers3d"
version="1.7.5"
[[dependencies.skinlayers3d]]
    modId="neoforge"
    type="required"
    versionRange="[20.4,)"
[[dependencies.skinlayers3d]]
    modId="forge"
    mandatory=false
    versionRange="[51,)"
"#;
    let read = read_bytes(&zip_of(&[("META-INF/mods.toml", toml.as_bytes())]));
    let jar = [Jar {
        file: "mods/skinlayers3d-neoforge.jar",
        manifests: &read,
    }];
    assert_eq!(
        check(&setup("1.21.1", Loader::Forge, Some("52.1.0")), &jar),
        [Problem::OtherLoader {
            file: "mods/skinlayers3d-neoforge.jar".to_owned(),
            loader: Loader::NeoForge,
        }]
    );
}

#[test]
fn a_library_inside_a_mod_goes_by_its_file_name() {
    let meta = json!({"jars": [
        {"path": "META-INF/jarjar/kotlin-stdlib-jdk7-2.0.0.jar"},
        {"path": "META-INF/jarjar/kotlinx-coroutines-core-jvm-1.8.1.jar"},
    ]});
    let jar = zip_of(&[("META-INF/jarjar/metadata.json", meta.to_string().as_bytes())]);
    let carries = |module: &str| carries_module(std::io::Cursor::new(&jar), module);
    assert!(carries("kotlin.stdlib.jdk7"));
    assert!(carries("kotlinx.coroutines.core"));
    assert!(!carries("kotlin.stdlib.jdk8"));
    assert!(!carries("kotlinx.coroutines.co"));
    assert!(!carries(""));
    assert!(!carries_module(
        std::io::Cursor::new(b"not a jar"),
        "kotlin.stdlib"
    ));
}
