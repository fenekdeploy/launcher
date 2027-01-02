use std::cmp::Ordering;
use std::io::Write;

use serde_json::json;

use crate::{
    Clash, Jar, Loader, Manifest, Need, Problem, Setup, Side, allows, carries_library,
    carries_module, check, check_with, clashes, compare, for_loader, read_bytes,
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
        // A lone letter is alpha, beta or milestone only right before a digit.
        ("1.0a1", "1.0", Ordering::Less),
        ("1.0b2", "1.0b1", Ordering::Greater),
        ("0.5.1.b", "0.5.1", Ordering::Greater),
        ("1.0b", "1.0", Ordering::Greater),
        // Zeros before a closing sublist go, as Maven's normalize drops them.
        ("1.20-4.0.3", "1.20.0-4.0.1", Ordering::Greater),
        ("1.20.0-4.0.1", "1.20-4.0.1", Ordering::Equal),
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
fn a_description_broken_over_lines_does_not_hide_a_mods_needs() {
    let text = "{\"schemaVersion\": 1, \"id\": \"a\", \"version\": \"1\",
        \"description\": \"One.

        Two.\", \"depends\": {\"b\": \"*\"}}";
    let found = read_bytes(&zip_of(&[("fabric.mod.json", text.as_bytes())]));
    assert_eq!(found[0].mods[0].id, "a");
    assert_eq!(found[0].needs[0].id, "b");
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
        // musl calls its library what Android does, and FreeBSD numbers its own:
        // Distant Horizons carries both and no Android one.
        for needed in ["libc.so", "libc.so.7"] {
            let other = build_elf(true, 183, 65536, &[needed], None, None);
            assert_eq!(platform_of(&other), Some(Platform::LinuxArm64), "{needed}");
        }
        // The NDK's note tells an Android library that needs `libc.so` alone.
        let ndk = build_elf(
            true,
            183,
            65536,
            &["libc.so"],
            None,
            Some((b"Android\0", 1)),
        );
        assert_eq!(platform_of(&ndk), Some(Platform::AndroidArm64));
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
        let arm = build_elf(true, 183, 16384, &["libc.so", "libm.so"], None, None);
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
    fn an_archive_of_libraries_is_named_but_blamed_for_nothing() {
        let inner = zip_of(&[("natives/x/binaries.zip.l4z", b"packed")]);
        let jar = zip_of(&[
            ("libreal.so", b"abc"),
            ("META-INF/x.jar", &inner),
            ("a.png", b""),
        ]);
        let found = crate::libraries(std::io::Cursor::new(&jar));
        assert_eq!(
            found,
            [
                ("libreal.so".to_owned(), 3),
                ("binaries.zip.l4z".to_owned(), 6)
            ]
        );
        assert!(crate::carries_library(
            std::io::Cursor::new(&jar),
            "libreal123.so"
        ));
        assert!(!crate::carries_library(
            std::io::Cursor::new(&jar),
            "binaries.zip7.so"
        ));
    }

    #[test]
    fn a_mod_of_many_archives_names_only_so_many() {
        let names: Vec<String> = (0..3000).map(|n| format!("{n}.bin")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let inner = zip_of(&files);
        let mut outer = files.clone();
        outer.push(("META-INF/x.jar", &inner));
        let found = crate::libraries(std::io::Cursor::new(&zip_of(&outer)));
        assert_eq!(found.len(), 4096);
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

#[test]
fn a_broken_jar_inside_is_paid_for() {
    let inner = fabric_jar(serde_json::json!({ "id": "in", "version": "1" }), &[]);
    let path = "META-INF/jars/in.jar";
    let outer = |sum: bool| {
        let mut jar = fabric_jar(
            serde_json::json!({ "id": "outer", "version": "1", "jars": [{ "file": path }] }),
            &[(path, inner.clone())],
        );
        if !sum {
            // Another checksum than its bytes have, in both headers.
            for (mark, name, crc) in [(b"PK\x03\x04", 30, 14), (b"PK\x01\x02", 46, 16)] {
                let at = (0..jar.len())
                    .find(|&i| {
                        jar[i..].starts_with(mark)
                            && jar.get(i + name..i + name + path.len()) == Some(path.as_bytes())
                    })
                    .unwrap();
                jar[at + crc] ^= 1;
            }
        }
        jar
    };
    for (whole, mods) in [(true, 2), (false, 1)] {
        let mut budget = crate::Budget::new(9, inner.len() as u64);
        let read = crate::read_bytes_within(&outer(whole), &mut budget);
        assert_eq!(read[0].mods.len(), mods, "{read:?}");
        assert!(budget.spent(), "{whole}");
    }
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
fn an_old_forge_mod_named_only_in_its_code_is_there() {
    // No `mcmod.info`, or one that is not JSON: Forge still loads the mod by its annotation.
    let base = mod_class("Lnet/minecraftforge/fml/common/Mod;", "Base", "");
    let addon = mod_class(
        "Lnet/minecraftforge/fml/common/Mod;",
        "addon",
        "required-after:base",
    );
    for info in [None, Some(&b"{ not json"[..])] {
        let mut files: Vec<(&str, &[u8])> = vec![("a/Base.class", &base)];
        if let Some(info) = info {
            files.push(("mcmod.info", info));
        }
        let read = read_bytes(&zip_of(&files));
        assert_eq!(read.len(), 1, "{info:?}");
        assert_eq!(read[0].loader, Loader::Forge);
        assert_eq!(read[0].mods[0].id, "base");
        let needing = read_bytes(&zip_of(&[("b/Addon.class", &addon[..])]));
        assert_eq!(needing[0].needs[0].id, "base");
    }
    // A jar of no mod at all stays nothing.
    assert!(read_bytes(&zip_of(&[("a/Util.class", &b"\xCA\xFE\xBA\xBE"[..])])).is_empty());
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
fn a_native_library_is_found_under_the_name_a_mod_unpacks_it_by() {
    let sockets = zip_of(&[("lib/aarch64/libjunixsocket-native-2.6.2.so", b"x")]);
    let jar = zip_of(&[
        ("linux/aarch64/libzstd-jni_dh-1.6.0-1.so", b"x".as_slice()),
        ("linux/a.so", b"x"),
        ("META-INF/jars/sockets.jar", &sockets),
    ]);
    let carries = |file: &str| carries_library(std::io::Cursor::new(&jar), file);
    assert!(carries("libzstd-jni_dh-1.6.0-1.so"));
    assert!(carries("libzstd-jni_dh-1.6.0-17721844.so"));
    assert!(carries("libtmp1libjunixsocket-native-2.6.2.so"));
    // Another version, a name too short to tell by, and nothing at all.
    assert!(!carries("libzstd-jni_dh-1.5.7-6.so"));
    assert!(!carries("liba.so"));
    assert!(!carries(""));
    assert!(!carries_library(
        std::io::Cursor::new(b"PK junk".as_slice()),
        "libzstd-jni_dh-1.6.0-1.so"
    ));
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

#[test]
fn an_entry_with_data_under_a_folder_name_is_a_file() {
    let bytes = zip_of(&[
        ("a/", b""),
        ("a/X.class/", b"\xca\xfe\xba\xbe"),
        ("b/", b""),
    ]);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut seen = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).unwrap();
        let name = crate::entry_name(&entry.name().unwrap()).to_owned();
        seen.push((name, crate::is_folder(&entry)));
    }
    assert_eq!(
        seen,
        [
            ("a".to_owned(), true),
            ("a/X.class".to_owned(), false),
            ("b".to_owned(), true),
        ]
    );
}

#[test]
fn archives_open_only_when_read_one_way() {
    use crate::archive::open;
    use std::io::Cursor;
    let meta = json!({"schemaVersion": 1, "id": "hello", "version": "1.0.0"}).to_string();
    let plain = zip_of(&[
        ("fabric.mod.json", meta.as_bytes()),
        ("Hello.class", b"\xCA\xFE\xBA\xBE"),
    ]);
    let opens = |bytes: &[u8]| open(Cursor::new(bytes)).map(|z| z.len()).ok();
    assert_eq!(opens(&plain), Some(2));
    assert_eq!(read_bytes(&plain).len(), 1);
    let mut count1 = plain.clone();
    let end = count1.len() - 22;
    count1[end + 8..end + 12].copy_from_slice(&[1, 0, 1, 0]);
    assert_eq!(opens(&count1), None);
    assert!(read_bytes(&count1).is_empty());
    let mut tail = plain.clone();
    tail.extend(b"PK\x05\x06");
    tail.extend([0u8; 18]);
    tail.push(0);
    assert_eq!(opens(&tail), None);
    let mut after = plain.clone();
    after.extend([0u8; 5]);
    assert_eq!(opens(&after), None);
    let two = zip_of(&[("a.class", b"one"), ("b.class", b"two")]);
    assert_eq!(opens(&two), Some(2));
    let mut same = two.clone();
    for i in 0..same.len() - 7 {
        if &same[i..i + 7] == b"b.class" {
            same[i] = b'a';
        }
    }
    assert_eq!(opens(&same), None);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("a.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"a").unwrap();
    let mut inner = b"PK\x05\x06".to_vec();
    inner.extend([0u8; 18]);
    writer.set_raw_comment(inner.into_boxed_slice()).unwrap();
    let commented = writer.finish().unwrap().into_inner();
    assert_eq!(opens(&commented), None);
    // An ordinary comment, and a picture before the archive, still open.
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("a.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"a").unwrap();
    writer.set_comment("made by hand").unwrap();
    assert_eq!(opens(&writer.finish().unwrap().into_inner()), Some(1));
    let mut picture = b"\x89PNG\r\n\x1a\n".to_vec();
    picture.extend([7u8; 64]);
    picture.extend(&plain);
    assert_eq!(opens(&picture), Some(2));
    // Junk is no archive.
    for junk in [&b""[..], b"PK\x05\x06", b"not a zip"] {
        assert_eq!(opens(junk), None);
    }
}

/// An archive of up to ten entries whose names may repeat: written as `A~0`
/// and `A~1`, then both named `A~~`.
fn zip_repeating(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let named: Vec<(String, &[u8])> = entries
        .iter()
        .enumerate()
        .map(|(i, (name, bytes))| (format!("{name}~{i}"), *bytes))
        .collect();
    let named: Vec<(&str, &[u8])> = named.iter().map(|(n, b)| (n.as_str(), *b)).collect();
    let mut bytes = zip_of(&named);
    for i in 0..bytes.len() - 1 {
        if bytes[i] == b'~' && bytes[i + 1].is_ascii_digit() {
            bytes[i + 1] = b'~';
        }
    }
    bytes
}

#[test]
fn a_name_may_repeat_only_with_the_same_bytes() {
    let opens = |bytes: &[u8]| {
        crate::archive::open(std::io::Cursor::new(bytes))
            .map(|z| z.len())
            .ok()
    };
    // The same file added twice or more, as build tools do.
    let same = zip_repeating(&[
        ("A.class", b"one"),
        ("A.class", b"one"),
        ("B.class", b"two"),
    ]);
    assert_eq!(opens(&same), Some(2));
    let thrice = zip_repeating(&[
        ("A.class", b"one"),
        ("A.class", b"one"),
        ("A.class", b"one"),
    ]);
    assert_eq!(opens(&thrice), Some(1));
    // With something before the archive too.
    let mut shifted = vec![7u8; 100];
    shifted.extend(&same);
    assert_eq!(opens(&shifted), Some(2));
    // Another file under the same name, in any place.
    for other in [&b"two"[..], b"longer than one", b""] {
        for entries in [
            [
                ("A.class", &b"one"[..]),
                ("A.class", other),
                ("B.class", b"x"),
            ],
            [("A.class", other), ("B.class", b"x"), ("A.class", b"one")],
        ] {
            assert_eq!(opens(&zip_repeating(&entries)), None);
        }
    }
    let third = zip_repeating(&[
        ("A.class", b"one"),
        ("A.class", b"one"),
        ("A.class", b"two"),
    ]);
    assert_eq!(opens(&third), None);
    // The directory calls the two the same, the data differs.
    let at = |bytes: &[u8], sign: &[u8], n: usize| {
        (0..bytes.len() - 4)
            .filter(|&i| &bytes[i..i + 4] == sign)
            .nth(n)
            .unwrap()
    };
    let mut lied = zip_repeating(&[("A.class", b"one"), ("A.class", b"two")]);
    let (a, b) = (at(&lied, b"PK\x01\x02", 0), at(&lied, b"PK\x01\x02", 1));
    let facts = lied[a + 8..a + 28].to_vec();
    lied[b + 8..b + 28].copy_from_slice(&facts);
    assert_eq!(opens(&lied), None);
    // A place that holds no entry.
    let mut lost = same.clone();
    let b = at(&lost, b"PK\x01\x02", 1);
    lost[b + 42..b + 46].copy_from_slice(&5u32.to_le_bytes());
    assert_eq!(opens(&lost), None);
    // One place for both, or sizes and places the short fields do not say.
    let mut shared = same.clone();
    let (a, b) = (at(&shared, b"PK\x01\x02", 0), at(&shared, b"PK\x01\x02", 1));
    let place = shared[a + 42..a + 46].to_vec();
    shared[b + 42..b + 46].copy_from_slice(&place);
    assert_eq!(opens(&shared), Some(2));
    for field in [20, 24, 42] {
        let mut wide = shared.clone();
        for header in [a, b] {
            wide[header + field..header + field + 4].fill(0xFF);
        }
        assert_eq!(opens(&wide), None);
    }
}

#[test]
fn licenses_under_one_name_may_differ_while_each_is_text() {
    // Written as `0ETA-INF/…` and `1ETA-INF/…`, then both named as they are.
    let opens = |entries: &[(&str, &[u8])]| {
        let named: Vec<(String, &[u8])> = entries
            .iter()
            .enumerate()
            .map(|(i, (name, bytes))| (format!("{i}{}", &name[1..]), *bytes))
            .collect();
        let named: Vec<(&str, &[u8])> = named.iter().map(|(n, b)| (n.as_str(), *b)).collect();
        let mut bytes = zip_of(&named);
        let name = entries[0].0.as_bytes();
        for at in 0..bytes.len() - name.len() {
            if bytes[at].is_ascii_digit() && bytes[at + 1..at + name.len()] == name[1..] {
                bytes[at] = name[0];
            }
        }
        crate::archive::open(std::io::Cursor::new(bytes))
            .map(|z| z.len())
            .ok()
    };
    for name in [
        "META-INF/LICENSE",
        "META-INF/LICENSE.txt",
        "META-INF/NOTICE.md",
        "META-INF/some_at.cfg",
    ] {
        let one = (name, &b"Apache License"[..]);
        assert_eq!(opens(&[one, (name, b"MIT \xc2\xa9")]), Some(1), "{name}");
        assert_eq!(opens(&[one, (name, b""), one]), Some(1), "{name}");
        // A class, an archive or anything else that is no text, whichever comes first.
        for other in [&b"\xca\xfe\xba\xbe\0\0"[..], b"PK\x03\x04\x0a\0", b"\xff"] {
            assert_eq!(opens(&[one, (name, other)]), None, "{name}");
            assert_eq!(opens(&[(name, other), one]), None, "{name}");
            assert_eq!(opens(&[one, one, (name, other)]), None, "{name}");
        }
    }
    // Only these names.
    for name in [
        "LICENSE",
        "META-INF/LICENSE.class",
        "META-INF/a/LICENSE",
        "META-INF/a/b_at.cfg",
        "META-INF/MANIFEST.MF",
        "META-INF/mods.toml",
        "META-INF/license",
        "META-INF/LICENSE.txt.txt",
    ] {
        assert_eq!(opens(&[(name, b"one"), (name, b"two")]), None, "{name}");
    }
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, b| {
        (0..8).fold(crc ^ u32::from(*b), |c, _| {
            (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// The Unicode Path field that gives the entry `name` the name `to`.
fn unicode_path(name: &[u8], to: &str) -> Vec<u8> {
    let mut field = b"up".to_vec();
    field.extend((5 + to.len() as u16).to_le_bytes());
    field.push(1);
    field.extend(crc(name).to_le_bytes());
    field.extend(to.as_bytes());
    field
}

/// An archive of stored entries: the name in the headers, the bytes, and the
/// name its Unicode Path field gives it in the directory.
fn zip_renaming(entries: &[(&str, &[u8], Option<&str>)]) -> Vec<u8> {
    let entries: Vec<(&[u8], &[u8], Vec<u8>)> = entries
        .iter()
        .map(|(name, bytes, renamed)| {
            let name = name.as_bytes();
            let extra = renamed.map(|to| unicode_path(name, to));
            (name, *bytes, extra.unwrap_or_default())
        })
        .collect();
    zip_with_fields(&entries)
}

/// An archive of stored entries: the name in the headers, the bytes, and the
/// fields in the directory.
fn zip_with_fields(entries: &[(&[u8], &[u8], Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, bytes, extra) in entries {
        let place = out.len() as u32;
        let mut facts = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        facts.extend(crc(bytes).to_le_bytes());
        facts.extend((bytes.len() as u32).to_le_bytes());
        facts.extend((bytes.len() as u32).to_le_bytes());
        facts.extend((name.len() as u16).to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&facts);
        out.extend([0u8; 2]);
        out.extend(*name);
        out.extend(*bytes);
        directory.extend(b"PK\x01\x02\x14\0");
        directory.extend(&facts);
        directory.extend((extra.len() as u16).to_le_bytes());
        directory.extend([0u8; 10]);
        directory.extend(place.to_le_bytes());
        directory.extend(*name);
        directory.extend(extra);
    }
    let (begin, count) = (out.len() as u32, entries.len() as u16);
    out.extend(&directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(begin.to_le_bytes());
    out.extend([0u8; 2]);
    out
}

#[test]
fn a_repeat_is_refused_where_a_field_renames_an_entry() {
    let opens = |entries: &[(&str, &[u8], Option<&str>)]| {
        crate::archive::open(std::io::Cursor::new(zip_renaming(entries)))
            .map(|z| z.len())
            .ok()
    };
    // The count of names comes out right, with another file under one of them.
    let entries = [
        ("a", &b"one"[..], None),
        ("a", b"one", Some("b")),
        ("C.class", b"two", None),
        ("d", b"one", Some("C.class")),
    ];
    assert_eq!(opens(&entries), None);
    // The same archive without the fields opens: its repeat is harmless.
    let plain = entries.map(|(name, bytes, _)| (name, bytes, None));
    assert_eq!(opens(&plain), Some(3));
}

#[test]
fn a_file_is_read_under_the_name_java_finds_it_by() {
    let opens = |name: &[u8], extra: Vec<u8>| {
        let bytes = zip_with_fields(&[(b"b.txt", b"two", Vec::new()), (name, b"one", extra)]);
        crate::archive::open(std::io::Cursor::new(bytes))
            .map(|z| z.file_names_raw().map(<[u8]>::to_vec).collect::<Vec<_>>())
            .ok()
    };
    let class = b"a/Hidden.class";
    let shown = |name: &[u8]| Some(vec![b"b.txt".to_vec(), name.to_vec()]);
    // Another name for this reader alone, whatever it is and wherever the field lies.
    let time = [b'U', b'T', 5, 0, 3, 1, 2, 3, 4];
    for to in ["assets/a.txt", "a/Other.class", "a/Hidd\u{435}n.class", ""] {
        let field = unicode_path(class, to);
        assert_eq!(opens(class, field.clone()), None);
        assert_eq!(opens(class, [&time[..], &field].concat()), None);
        assert_eq!(opens(class, [&field, &time[..]].concat()), None);
        let same = unicode_path(class, "a/Hidden.class");
        assert_eq!(opens(class, [&same[..], &field].concat()), None);
    }
    // The same name, or one for other bytes, changes nothing.
    assert_eq!(
        opens(class, unicode_path(class, "a/Hidden.class")),
        shown(class)
    );
    assert_eq!(
        opens(class, unicode_path(b"x", "assets/a.txt")),
        shown(class)
    );
    // The two letters inside another field are no name.
    assert_eq!(
        opens(class, vec![b'U', b'T', 5, 0, 3, b'u', b'p', 3, 4]),
        shown(class)
    );
    // An older packer: the name in a system's own letters, which Java does not read.
    let old = b"\x8c\xa8\xe0.txt";
    let real = "\u{41c}\u{438}\u{440}.txt";
    assert_eq!(opens(old, unicode_path(old, real)), shown(real.as_bytes()));
}

#[test]
fn a_check_refuses_what_only_a_reader_from_the_start_finds() {
    use crate::archive::{open, open_checked};
    use std::io::Cursor;
    let checked = |bytes: &[u8]| {
        open_checked(Cursor::new(bytes), &mut Default::default())
            .map(|z| z.len())
            .ok()
    };
    // What the directory says stays as it is, so the archive opens as before.
    let opens = |bytes: &[u8]| open(Cursor::new(bytes)).map(|z| z.len()).ok();
    let hidden = zip_with_fields(&[(b"Hidden.class", b"three", Vec::new())]);
    let hidden = &hidden[..30 + 12 + 5];
    let plain = zip_with_fields(&[
        (b"a.txt", b"one", Vec::new()),
        (b"b.txt", b"two", Vec::new()),
    ]);
    let entry = 30 + 5 + 3;
    assert_eq!(checked(&plain), Some(2));
    // Puts bytes in front of the entry `n`, or after the last, and moves the places after.
    let with = |bytes: &[u8], n: usize, insert: &[u8]| {
        let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        let mut out = bytes.to_vec();
        for i in n..2 {
            let at = begin + i * (46 + 5) + 42;
            let place = (i * entry + insert.len()) as u32;
            out[at..at + 4].copy_from_slice(&place.to_le_bytes());
        }
        let end = out.len() - 22 + 16;
        out[end..end + 4].copy_from_slice(&((begin + insert.len()) as u32).to_le_bytes());
        let at = (n * entry).min(begin);
        out.splice(at..at, insert.iter().copied());
        out
    };
    for n in 1..=2 {
        let bytes = with(&plain, n, hidden);
        assert_eq!(opens(&bytes), Some(2));
        assert_eq!(checked(&bytes), None);
        // Bytes no reader stops at are no entry.
        assert_eq!(checked(&with(&plain, n, b"spare bytes")), Some(2));
        let apart = [&b"spare bytes"[..], hidden].concat();
        assert_eq!(checked(&with(&plain, n, &apart)), Some(2));
    }
    // After an entry whose sizes stand behind its data, in each form of that record.
    for form in 0..4 {
        let mut record = Vec::new();
        if form % 2 == 1 {
            record.extend(b"PK\x07\x08");
        }
        record.extend(crc(b"one").to_le_bytes());
        for n in [3u64, 3] {
            record.extend(&n.to_le_bytes()[..if form < 2 { 4 } else { 8 }]);
        }
        let mut open_ended = with(&plain, 1, &record);
        open_ended[6] |= 8;
        assert_eq!(checked(&open_ended), Some(2));
        let mut bytes = with(&plain, 1, &[&record[..], hidden].concat());
        bytes[6] |= 8;
        assert_eq!(opens(&bytes), Some(2));
        assert_eq!(checked(&bytes), None);
    }
    // Another name, or another way of packing, in the entry's own header.
    for (at, byte) in [(30, b'z'), (8, 8), (22, 2)] {
        let mut bytes = plain.clone();
        bytes[at] = byte;
        assert_eq!(opens(&bytes), Some(2));
        assert_eq!(checked(&bytes), None);
    }
    // An entry before the first one, and what is no archive at its first byte.
    assert_eq!(checked(&with(&plain, 0, hidden)), None);
    let picture = [&b"\x89PNG\r\n\x1a\n"[..], &plain].concat();
    assert_eq!(checked(&picture), Some(2));
    let own = [&b"quiltmczipcmpv3"[..], &plain].concat();
    assert_eq!(opens(&own), Some(2));
    assert_eq!(checked(&own), None);
}

#[test]
fn a_check_passes_over_copies_that_build_tools_leave_behind() {
    use crate::archive::{open, open_checked};
    use std::io::Cursor;
    let opens = |bytes: &[u8]| open(Cursor::new(bytes)).map(|z| z.len()).ok();
    let checked = |bytes: &[u8]| {
        open_checked(Cursor::new(bytes), &mut Default::default())
            .map(|z| z.len())
            .ok()
    };
    let entry = 30 + 5 + 3;
    // Three entries, of which the directory gives the last place for the first two too.
    let left = |copies: [&[u8]; 3], names: [&[u8]; 3]| {
        let mut bytes = zip_with_fields(&[
            (names[0], copies[0], Vec::new()),
            (names[1], copies[1], Vec::new()),
            (names[2], copies[2], Vec::new()),
        ]);
        let begin = 3 * entry;
        for i in 0..2 {
            let at = begin + i * (46 + 5);
            bytes.copy_within(begin + 2 * (46 + 5)..begin + 3 * (46 + 5), at);
        }
        bytes
    };
    // The first entry must be listed, so one stands before them.
    let behind = |copies: [&[u8]; 3], names: [&[u8]; 3]| {
        let bytes = left(copies, names);
        let begin = 3 * entry;
        let first = zip_with_fields(&[(b"0.txt", b"new", Vec::new())]);
        let mut rows = bytes[begin..begin + 3 * (46 + 5)].to_vec();
        for i in 0..3 {
            let at = i * (46 + 5) + 42;
            rows[at..at + 4].copy_from_slice(&((3 * entry) as u32).to_le_bytes());
        }
        let mut out = first[..entry].to_vec();
        out.extend(&bytes[..begin]);
        let start = out.len() as u32;
        out.extend(&first[entry..first.len() - 22]);
        out.extend(&rows);
        let size = out.len() as u32 - start;
        out.extend(b"PK\x05\x06\0\0\0\0\x04\0\x04\0");
        out.extend(size.to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    };
    let same = [&b"a.txt"[..]; 3];
    let bytes = behind([b"one"; 3], same);
    assert_eq!(opens(&bytes), Some(2));
    assert_eq!(checked(&bytes), Some(2));
    // Other bytes, or another name, in the first copy or the one behind it.
    for n in 0..2 {
        let mut copies = [&b"one"[..]; 3];
        copies[n] = b"two";
        let bytes = behind(copies, same);
        assert_eq!(opens(&bytes), Some(2));
        assert_eq!(checked(&bytes), None);
        let mut names = same;
        names[n] = b"b.txt";
        let bytes = behind([b"one"; 3], names);
        assert_eq!(opens(&bytes), Some(2));
        assert_eq!(checked(&bytes), None);
        // Another size or way of packing in its own header.
        for (at, byte) in [(8, 8), (18, 2), (22, 2), (6, 8)] {
            let mut bytes = behind([b"one"; 3], same);
            bytes[(n + 1) * entry + at] = byte;
            assert_eq!(opens(&bytes), Some(2));
            assert_eq!(checked(&bytes), None);
        }
    }
}

#[test]
fn a_check_refuses_data_kept_as_it_is_with_two_sizes() {
    use crate::archive::{open, open_checked};
    use std::io::Cursor;
    let mut bytes = zip_with_fields(&[(b"a", b"one", Vec::new())]);
    assert!(open_checked(Cursor::new(&bytes), &mut Default::default()).is_ok());
    // Its size is longer than its data, in its own header and in the directory.
    let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    for at in [22, begin + 24] {
        bytes[at] = 9;
    }
    assert!(open(Cursor::new(&bytes)).is_ok());
    assert!(open_checked(Cursor::new(&bytes), &mut Default::default()).is_err());
}

#[test]
fn a_check_opens_folders_that_hold_bytes_and_are_called_empty() {
    use crate::archive::open_checked;
    use std::io::Cursor;
    let checked = |bytes: &[u8]| {
        open_checked(Cursor::new(bytes), &mut Default::default())
            .map(|z| z.len())
            .ok()
    };
    let archive = |name: &[u8], inside: &[u8]| {
        let mut bytes =
            zip_with_fields(&[(name, inside, Vec::new()), (b"a/b.txt", b"two", Vec::new())]);
        let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        for at in [22, begin + 24] {
            bytes[at..at + 4].fill(0);
        }
        bytes
    };
    assert_eq!(checked(&archive(b"a/", b"\x03\0")), Some(2));
    assert_eq!(checked(&archive(b"a", b"\x03\0")), None);
    // A reader from the start goes on right after the header, and finds an entry there.
    let hidden = zip_with_fields(&[(b"Hidden.class", b"three", Vec::new())]);
    assert_eq!(checked(&archive(b"a/", &hidden[..30 + 12 + 5])), None);
}

#[test]
fn a_check_goes_by_where_packed_data_ends() {
    use crate::archive::open_checked;
    use std::io::{Cursor, Write};
    // `own` puts the sizes into the entry's own header, as most tools do.
    let written = |own: bool| {
        let name = "a.jar_";
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut zip = zip::ZipWriter::new_stream(Vec::new());
        if own {
            let mut whole = zip::ZipWriter::new(Cursor::new(Vec::new()));
            whole.start_file(name, options).unwrap();
            whole.write_all(&[7; 5000]).unwrap();
            return whole.finish().unwrap().into_inner();
        }
        zip.start_file(name, options).unwrap();
        zip.write_all(&[7; 5000]).unwrap();
        zip.finish().unwrap().into_inner()
    };
    for own in [true, false] {
        for end in *b"_\\/" {
            let mut whole = written(own);
            let begin = whole.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
            // The name's last byte, in both headers.
            whole[30 + 5] = end;
            whole[begin + 46 + 5] = end;
            assert_eq!(whole[6] & 8 != 0, !own);
            let stating = |crc: u32, packed: u32, full: u32| {
                let mut bytes = whole.clone();
                for (at, n) in [(16, crc), (20, packed), (24, full)] {
                    bytes[begin + at..begin + at + 4].copy_from_slice(&n.to_le_bytes());
                }
                open_checked(Cursor::new(bytes), &mut Default::default()).is_ok()
            };
            let number = |at: usize| {
                u32::from_le_bytes(whole[begin + at..begin + at + 4].try_into().unwrap())
            };
            let (crc, packed) = (number(16), number(20));
            assert!(stating(crc, packed, 5000));
            for (packed, full) in [
                (0, 0),
                (2, 0),
                (packed, 0),
                (packed, 4999),
                (packed, 5001),
                (packed - 1, 5000),
                (packed + 1, 5000),
            ] {
                assert!(!stating(0, packed, full), "{end} {packed} {full}");
                assert!(!stating(crc, packed, full), "{end} {packed} {full}");
            }
        }
    }
}

/// A change to an archive: its bytes, then where its directory begins.
type Change = fn(&mut [u8], usize);

#[test]
fn a_check_goes_by_the_full_size_of_data_kept_as_it_is() {
    use std::io::Cursor;
    let opens = |before: &[u8], change: Change| {
        let mut bytes = zip_with_fields(&[(b"a.jar", b"onetwo", Vec::new())]);
        let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        change(&mut bytes, begin);
        let bytes = [before, &bytes].concat();
        crate::archive::open_checked(Cursor::new(bytes), &mut Default::default()).is_ok()
    };
    // The sizes stand after the data, says the entry's own header and the directory.
    let after: Change = |bytes, begin| {
        bytes[6] |= 8;
        bytes[begin + 8] |= 8;
    };
    let shorter: Change = |bytes, begin| bytes[begin + 20] = 3;
    let both: Change = |bytes, begin| {
        bytes[6] |= 8;
        bytes[begin + 8] |= 8;
        bytes[begin + 20] = 3;
    };
    for before in [&b""[..], b"X", b"#!/bin/sh\n"] {
        assert!(opens(before, |_, _| ()), "{before:?}");
        assert!(opens(before, after), "{before:?}");
        assert!(!opens(before, shorter), "{before:?}");
        assert!(!opens(before, both), "{before:?}");
    }
}

#[test]
fn a_check_refuses_a_place_java_8_reads_from_another_number() {
    use std::io::Cursor;
    let opens = |packed: u32, place: u32, extra: Vec<u8>| {
        let mut bytes = zip_with_fields(&[(b"a", b"one", extra)]);
        let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[begin + 20..begin + 24].copy_from_slice(&packed.to_le_bytes());
        bytes[begin + 42..begin + 46].copy_from_slice(&place.to_le_bytes());
        crate::archive::open_checked(Cursor::new(bytes), &mut Default::default()).is_ok()
    };
    assert!(opens(3, u32::MAX, wide_field(&[0])));
    assert!(opens(u32::MAX, 0, wide_field(&[3])));
    assert!(!opens(u32::MAX, u32::MAX, wide_field(&[3, 0])));
}

#[test]
fn a_zip64_record_the_short_one_does_not_name_is_refused() {
    use std::io::Cursor;
    let plain = zip_with_fields(&[(b"a", b"one", Vec::new())]);
    let end = plain.len() - 22;
    let begin = plain.windows(4).position(|w| w == b"PK\x01\x02").unwrap() as u64;
    let mut wide = plain[..end].to_vec();
    wide.extend(b"PK\x06\x06");
    wide.extend(44u64.to_le_bytes());
    wide.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    for n in [1, 1, end as u64 - begin, begin] {
        wide.extend(n.to_le_bytes());
    }
    wide.extend(b"PK\x06\x07\0\0\0\0");
    wide.extend((end as u64).to_le_bytes());
    wide.extend(1u32.to_le_bytes());
    let opens = |fields: &[std::ops::Range<usize>]| {
        let mut short = plain[end..].to_vec();
        for field in fields {
            short[field.clone()].fill(0xFF);
        }
        let bytes = [&wide[..], &short].concat();
        crate::archive::open(Cursor::new(bytes)).is_ok()
    };
    // Java 8 passes the record over there, and takes the directory from another place.
    assert!(!opens(&[]));
    // The number of entries, the directory's size and its place.
    for field in [8..12, 12..16, 16..20] {
        assert!(opens(&[field]));
    }
    assert!(opens(&[8..12, 12..16, 16..20]));
}

#[test]
fn a_check_refuses_entries_over_each_other() {
    use std::io::Cursor;
    // The first entry's data holds the second one whole.
    let inner = zip_with_fields(&[(b"b", b"two", Vec::new())]);
    let inner = &inner[..30 + 1 + 3];
    let mut bytes = zip_with_fields(&[(b"a", inner, Vec::new()), (b"b", b"two", Vec::new())]);
    let open = |bytes: &[u8]| {
        crate::archive::open_checked(Cursor::new(bytes), &mut Default::default()).is_ok()
    };
    assert!(open(&[b"X", &bytes[..]].concat()));
    let row = bytes.len() - 22 - 47;
    bytes[row + 42..row + 46].copy_from_slice(&31u32.to_le_bytes());
    assert!(crate::archive::open(Cursor::new(&bytes)).is_ok());
    assert!(!open(&bytes));
    assert!(!open(&[b"X", &bytes[..]].concat()));
}

#[test]
fn a_folder_is_one_by_its_slash() {
    let folder = |name: &str| {
        let bytes = zip_with_fields(&[(name.as_bytes(), b"", Vec::new())]);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        crate::is_folder(&zip.by_index(0).unwrap())
    };
    assert!(folder("a/"));
    assert!(!folder("a\\"));
    assert!(!folder("a"));
}

#[test]
fn a_check_unpacks_no_more_than_its_bounds() {
    use std::io::{Cursor, Write};
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    // Each of them alone is within the bounds.
    for i in 0..3 {
        zip.start_file(format!("{i}"), options).unwrap();
        zip.write_all(&vec![0; 700 << 10]).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    assert!(crate::archive::open(Cursor::new(&bytes)).is_ok());
    assert!(crate::archive::open_checked(Cursor::new(&bytes), &mut Default::default()).is_err());
    // Archives of one file share what it may unpack to.
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("0", options).unwrap();
    zip.write_all(&vec![0; 700 << 10]).unwrap();
    let one = zip.finish().unwrap().into_inner();
    let mut budget = crate::archive::UnpackBudget::default();
    assert!(crate::archive::open_checked(Cursor::new(&one), &mut budget).is_ok());
    assert!(crate::archive::open_checked(Cursor::new(&one), &mut budget).is_err());
}

#[test]
fn a_check_of_many_entries_under_one_name_ends_soon() {
    use std::io::Cursor;
    // Copies of the last of the listed entries, which all have one name.
    let count = 30_000usize;
    let mut entries: Vec<(&[u8], &[u8], Vec<u8>)> = vec![(b"0", b"", Vec::new())];
    entries.extend((0..count).map(|_| (&b"a"[..], &b"two"[..], Vec::new())));
    entries.extend((0..count).map(|_| (&b"a"[..], &b"one."[..], Vec::new())));
    entries.push((b"a", b"two", Vec::new()));
    let mut bytes = zip_with_fields(&entries);
    let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    // The copies are not listed.
    bytes.drain(begin + 47..begin + 47 * (count + 1));
    let end = bytes.len() - 22;
    for at in [8, 10] {
        bytes[end + at..end + at + 2].copy_from_slice(&(count as u16 + 2).to_le_bytes());
    }
    let size = (47 * (count + 2)) as u32;
    bytes[end + 12..end + 16].copy_from_slice(&size.to_le_bytes());
    let started = std::time::Instant::now();
    assert!(crate::archive::open_checked(Cursor::new(&bytes), &mut Default::default()).is_err());
    assert!(started.elapsed().as_secs() < 10);
}

#[test]
fn a_check_goes_by_the_packed_size_of_packed_data() {
    use std::io::{Cursor, Write};
    // An archive kept as it is, one of whose entries stands where the entry before it would
    // end if it were not packed.
    let packed = |gap: usize| {
        let inner = zip_with_fields(&[(b"Hidden.class", b"three", Vec::new())]);
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(
            "a.txt",
            options.compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(&[b'a'; 1000]).unwrap();
        zip.start_file(
            "b.zip",
            options.compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(&vec![b' '; gap]).unwrap();
        zip.write_all(&inner).unwrap();
        zip.finish().unwrap().into_inner()
    };
    let at = |bytes: &[u8]| {
        bytes
            .windows(12)
            .position(|w| w == b"Hidden.class")
            .unwrap()
            - 30
    };
    let gap = 30 + 5 + 1000 - at(&packed(0));
    let bytes = packed(gap);
    assert_eq!(at(&bytes), 30 + 5 + 1000);
    let zip = crate::archive::open_checked(Cursor::new(&bytes), &mut Default::default()).unwrap();
    assert_eq!(zip.len(), 2);
}

/// A ZIP64 field with `numbers`.
fn wide_field(numbers: &[u64]) -> Vec<u8> {
    let mut field = vec![1, 0];
    field.extend((numbers.len() as u16 * 8).to_le_bytes());
    field.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    field
}

/// `bytes`, an archive of one entry with a name of one letter, with `extra` in its own
/// header and `packed` and `size` as its sizes there.
fn own_header(bytes: &[u8], extra: &[u8], packed: u32, size: u32) -> Vec<u8> {
    let mut out = bytes.to_vec();
    out[18..22].copy_from_slice(&packed.to_le_bytes());
    out[22..26].copy_from_slice(&size.to_le_bytes());
    out[28..30].copy_from_slice(&(extra.len() as u16).to_le_bytes());
    let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let end = out.len() - 22 + 16;
    out[end..end + 4].copy_from_slice(&((begin + extra.len()) as u32).to_le_bytes());
    out.splice(31..31, extra.iter().copied());
    out
}

#[test]
fn numbers_of_an_entry_in_two_wide_fields_are_refused_by_every_open() {
    use crate::archive::open;
    let archive = |fields: &[&[u64]]| {
        let extra = fields.iter().flat_map(|f| wide_field(f)).collect();
        let mut bytes = zip_with_fields(&[(b"a", b"one", Vec::new()), (b"b", b"two", extra)]);
        // The place of the second is in the field.
        let header = bytes.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        bytes[header + 42..header + 46].fill(0xff);
        open(std::io::Cursor::new(bytes)).map(|z| z.len()).ok()
    };
    let place = 30 + 1 + 3;
    assert_eq!(archive(&[&[place]]), Some(2));
    assert_eq!(archive(&[&[0], &[place]]), None);
    assert_eq!(archive(&[&[place], &[0]]), None);
    assert_eq!(archive(&[&[place], &[place]]), None);
}

#[test]
fn a_check_takes_an_entry_s_own_sizes_as_java_does() {
    use crate::archive::{open, open_checked};
    use std::io::Cursor;
    let opens = |bytes: &[u8]| open(Cursor::new(bytes)).map(|z| z.len()).ok();
    let checked = |bytes: &[u8]| {
        open_checked(Cursor::new(bytes), &mut Default::default())
            .map(|z| z.len())
            .ok()
    };
    let plain = zip_with_fields(&[(b"a", b"one", Vec::new())]);
    let full = u32::MAX;
    for (packed, size) in [(full, full), (3, full), (full, 3)] {
        let fields = wide_field(&[3, 3]);
        assert_eq!(checked(&own_header(&plain, &fields, packed, size)), Some(1));
        // Longer for a reader that goes by the field.
        let longer = own_header(&plain, &wide_field(&[9, 9]), packed, size);
        assert_eq!(opens(&longer), Some(1));
        assert_eq!(checked(&longer), None);
        // One size in it, none, or two fields.
        for fields in [
            wide_field(&[3]),
            Vec::new(),
            [wide_field(&[9, 9]), wide_field(&[3, 3])].concat(),
            [wide_field(&[3, 3]), wide_field(&[9, 9])].concat(),
        ] {
            let bytes = own_header(&plain, &fields, packed, size);
            assert_eq!(opens(&bytes), Some(1));
            assert_eq!(checked(&bytes), None);
        }
    }
    // The sizes in the field show the way to an entry behind the data.
    let hidden = zip_with_fields(&[(b"Hidden.class", b"three", Vec::new())]);
    let hidden = &hidden[..30 + 12 + 5];
    let mut bytes = own_header(&plain, &wide_field(&[3, 3]), 1, full);
    assert_eq!(checked(&bytes), Some(1));
    let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let end = bytes.len() - 22 + 16;
    bytes[end..end + 4].copy_from_slice(&((begin + hidden.len()) as u32).to_le_bytes());
    bytes.splice(begin..begin, hidden.iter().copied());
    assert_eq!(opens(&bytes), Some(1));
    assert_eq!(checked(&bytes), None);
}

#[test]
fn a_check_refuses_an_archive_behind_another_and_headers_that_overlap() {
    use crate::archive::{open, open_checked};
    use std::io::Cursor;
    let plain = zip_with_fields(&[(b"a", b"one", Vec::new())]);
    let other = zip_with_fields(&[(b"a", b"two", Vec::new())]);
    let behind = [&other[..30 + 1 + 3], b"spare", &plain].concat();
    assert_eq!(open(Cursor::new(&behind)).unwrap().len(), 1);
    assert!(open_checked(Cursor::new(&behind), &mut Default::default()).is_err());
    // The second entry's header lies in the fields of the first.
    let inner = zip_with_fields(&[(b"b", b"two", Vec::new())]);
    let inner = &inner[..30 + 1 + 3];
    let mut over = zip_with_fields(&[(b"a", b"", Vec::new()), (b"b", b"two", Vec::new())]);
    over[28..30].copy_from_slice(&(inner.len() as u16).to_le_bytes());
    assert_eq!(&over[31..31 + inner.len()], inner);
    assert_eq!(open(Cursor::new(&over)).unwrap().len(), 2);
    assert!(open_checked(Cursor::new(&over), &mut Default::default()).is_err());
}

#[test]
fn a_check_finds_an_entry_wherever_it_lies_in_a_large_archive() {
    let hidden = zip_with_fields(&[(b"Hidden.class", b"three", Vec::new())]);
    let hidden = &hidden[..30 + 12 + 5];
    // Around the end of what is read at a time.
    for size in (65_536 - 120..65_536 + 40).chain([200_000]) {
        let data = vec![b'P'; size];
        let bytes = zip_with_fields(&[(b"a.txt", &data, Vec::new())]);
        let opens = |bytes: &[u8]| {
            crate::archive::open_checked(std::io::Cursor::new(bytes), &mut Default::default())
                .is_ok()
        };
        assert!(opens(&bytes));
        let begin = 30 + 5 + size;
        let mut other = bytes.clone();
        let end = other.len() - 22 + 16;
        other[end..end + 4].copy_from_slice(&((begin + hidden.len()) as u32).to_le_bytes());
        other.splice(begin..begin, hidden.iter().copied());
        assert!(!opens(&other), "{size}");
    }
}

#[test]
fn repeats_with_the_two_letters_in_another_field_open() {
    let time = vec![b'U', b'T', 5, 0, 3, b'u', b'p', 3, 4];
    let entries: Vec<(&[u8], &[u8], Vec<u8>)> = vec![
        (b"a", b"one", time.clone()),
        (b"a", b"one", time.clone()),
        (b"b", b"two", time),
    ];
    let bytes = zip_with_fields(&entries);
    assert_eq!(
        crate::archive::open(std::io::Cursor::new(bytes))
            .map(|z| z.len())
            .ok(),
        Some(2)
    );
}

#[test]
fn a_name_repeated_thousands_of_times_is_read_at_once() {
    // Two lists that differ, then thousands of headers that name one or the other.
    let list = &b"META-INF/fml_cache_annotation.json"[..];
    let padded = |text: &str| {
        let mut bytes = text.as_bytes().to_vec();
        bytes.resize(1 << 20, b' ');
        bytes
    };
    let (one, two) = (padded("{}"), padded("[]"));
    let base = zip_with_fields(&[(list, &one, Vec::new()), (list, &two, Vec::new())]);
    let begin = base.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let header = 46 + list.len();
    let second = base[begin + header..begin + 2 * header].to_vec();
    let many = |n: usize| {
        let mut bytes = base[..begin + header].to_vec();
        for _ in 0..n {
            bytes.extend(&second);
        }
        let mut end = base[begin + 2 * header..].to_vec();
        let count = (n as u16 + 1).to_le_bytes();
        end[8..10].copy_from_slice(&count);
        end[10..12].copy_from_slice(&count);
        end[12..16].copy_from_slice(&(((n + 1) * header) as u32).to_le_bytes());
        bytes.extend(end);
        crate::archive::open(std::io::Cursor::new(bytes)).is_ok()
    };
    assert!(many(100));
    let started = std::time::Instant::now();
    // Past what one archive's repeats may cost.
    assert!(!many(30_000));
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn forge_lists_may_differ_while_they_are_json() {
    let pair = |name: &str, a: &[u8], b: &[u8]| {
        // The names are as long as each other, so one is written over the other.
        let other = name.replace("fml", "fmk").replace("fabric", "fabrik");
        assert_ne!(name, other);
        let mut bytes = zip_of(&[(name, a), (&other, b)]);
        for i in 0..bytes.len() - other.len() {
            if &bytes[i..i + other.len()] == other.as_bytes() {
                bytes[i..i + other.len()].copy_from_slice(name.as_bytes());
            }
        }
        crate::archive::open(std::io::Cursor::new(bytes)).is_ok()
    };
    let list = "META-INF/fml_cache_annotation.json";
    assert!(pair(list, br#"{"a": 1}"#, b"{}"));
    assert!(pair(
        "META-INF/fml_cache_class_versions.json",
        b"{}",
        br#"{"a": 1}"#
    ));
    // Not JSON in one of the copies, whichever it is.
    assert!(!pair(list, b"{}", b"\xCA\xFE\xBA\xBE"));
    assert!(!pair(list, b"MZ\x90\0", b"{}"));
    assert!(!pair(list, b"{}", b"{} and more"));
    // Any other file has to be the same.
    assert!(!pair("fabric.mod.json", br#"{"a": 1}"#, b"{}"));
    assert!(!pair(
        "a/META-INF/fml_cache_annotation.json",
        br#"{"a": 1}"#,
        b"{}"
    ));
}

#[test]
fn a_zip64_archive_opens() {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    // More entries than the plain end record can count.
    for i in 0..70_000 {
        writer.start_file(format!("{i}.txt"), options).unwrap();
        writer.write_all(b"a").unwrap();
    }
    let bytes = writer.finish().unwrap().into_inner();
    assert!(bytes.windows(4).any(|w| w == b"PK\x06\x06"));
    assert_eq!(
        crate::archive::open(std::io::Cursor::new(&bytes))
            .unwrap()
            .len(),
        70_000
    );
    // The two end records must state the same directory, or the short one that it is in
    // the other.
    let end = bytes.len() - 22;
    for (field, saturated) in [(10, 2), (12, 4), (16, 4)] {
        let mut other = bytes.clone();
        other[end + field..end + field + saturated].fill(0xFF);
        assert!(crate::archive::open(std::io::Cursor::new(&other)).is_ok());
        other[end + field..end + field + saturated].fill(1);
        assert!(crate::archive::open(std::io::Cursor::new(&other)).is_err());
    }
}

#[test]
fn a_descriptor_naming_one_need_over_and_over_is_read_at_once() {
    // Near the cap of distinct needs, then one need repeated: each repeat is a
    // lookup, so the whole jar with its nested copies reads in well under the time
    // a pass over the list for each repeat would take.
    let mut depends: Vec<serde_json::Value> = (0..4094).map(|i| json!(format!("m{i}"))).collect();
    depends.extend(std::iter::repeat_n(json!("same"), 60_000));
    let quilt = |nested: Vec<&str>| {
        json!({"schema_version": 1, "quilt_loader": {
            "id": "big", "version": "1.0", "depends": depends, "jars": nested,
        }})
        .to_string()
    };
    let inner_text = quilt(Vec::new());
    let inner = zip_of(&[("quilt.mod.json", inner_text.as_bytes())]);
    let names: Vec<String> = (0..8).map(|i| format!("META-INF/jars/n{i}.jar")).collect();
    let outer_text = quilt(names.iter().map(String::as_str).collect());
    let mut entries: Vec<(&str, &[u8])> = vec![("quilt.mod.json", outer_text.as_bytes())];
    for name in &names {
        entries.push((name, &inner));
    }
    let jar = zip_of(&entries);
    let started = std::time::Instant::now();
    let manifests = read_bytes(&jar);
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    assert_eq!(manifests[0].needs.len(), 4095);
}

#[test]
fn a_jar_list_is_read_the_way_the_loaders_read_it() {
    use crate::nested::{jar_path, listed_jars};
    let forge = "META-INF/jarjar/metadata.json";
    let read = |name: &str, list: &[u8]| {
        let mut zip = crate::archive::open(std::io::Cursor::new(zip_of(&[(name, list)]))).unwrap();
        let listed = listed_jars(&mut zip);
        (listed.names.contains("a/lib.dat"), listed.unread)
    };
    // One path, however it is written, by the list or by the entry.
    for path in ["A/lib.dat", "/a//./lib.dat", "a\\lib.dat", "b/../a/lib.dat"] {
        assert_eq!(jar_path(path), "a/lib.dat");
    }
    assert_eq!(jar_path("../a"), "a");
    // An entry for one version of Java stands in for the plain one.
    assert_eq!(jar_path("META-INF/versions/9/a/lib.dat"), "a/lib.dat");
    assert_eq!(jar_path("meta-inf/Versions/21//a/lib.dat"), "a/lib.dat");
    for path in ["meta-inf/versions/x/a", "meta-inf/versions/9"] {
        assert_eq!(jar_path(path), path);
    }
    let plain = br#"{"jars":[{"path":"a/lib.dat"}]}"#;
    let marked = [&b"\xEF\xBB\xBF"[..], plain].concat();
    for name in [
        forge,
        "/META-INF//jarjar/metadata.json",
        "META-INF\\jarjar\\metadata.json",
    ] {
        assert_eq!(read(name, plain), (true, false), "{name}");
    }
    assert_eq!(read(forge, &marked), (true, false));
    // What Forge's reader takes and a strict one does not, or takes another way.
    for list in [
        r#"{'jars':[{'path':'a/lib.dat'}]}"#,
        r#"{"jars":[{"path":'a/lib.dat'}]}"#,
        r#"{jars:[{path:a/lib.dat}]}"#,
        "{\"jars\":[{\"path\":\"a/\u{444}.dat\"}]}",
        r#"{"jars":[{"path":"b/../a/lib.dat"}]}"#,
        r#"{"jars":[{"path":"b/\u002e./a/lib.dat"}]}"#,
        r#"{"jars":[{"path":"b\\..\\a/lib.dat"}]}"#,
        r#"{"jars":[{"path":123}]}"#,
        r#"{"jars":[{"path":true}]}"#,
        r#"{"jars":[{"path":["a/lib.dat"]}]}"#,
        r#"{"jars":[{"path":"a/lib.dat","path":7}]}"#,
        r#"{"jars":[{"path":"a/lib.dat"}],"jars":[{"path":7}]}"#,
        r#"{"jars":[{"isObfuscated":false}]}"#,
    ] {
        assert!(read(forge, list.as_bytes()).1, "{list}");
    }
    // A path counts however long it is written.
    let long = format!(
        r#"{{"jars":[{{"path":"{}a/lib.dat"}}]}}"#,
        "./".repeat(9000)
    );
    for name in [forge, "fabric.mod.json", "quilt.mod.json"] {
        assert_eq!(read(name, long.as_bytes()), (true, false), "{name}");
    }
    // A mod's own description is written by hand, in any words.
    let by_hand = "{\"description\":\"\u{444}\n..\",\"jars\":[{\"file\":\"b/../a/lib.dat\"}]}";
    assert_eq!(read("fabric.mod.json", by_hand.as_bytes()), (true, false));
    let by_hand =
        "\u{feff}{\"a\": [-1.5e+3, 0, true, false, null,],\r\n\t\"b\": \"// 'c' \\u0041\\/\\n\"}";
    assert_eq!(read("fabric.mod.json", by_hand.as_bytes()), (false, false));
    // Written so that a reader may find other strings than these: not read.
    for list in [
        r#"{"file":'a/lib.dat'}"#,
        "{// \"\n\"file\":\"a/lib.dat\"}",
        "{/* \" */\"file\":\"a/lib.dat\"}",
        "{# \"\n\"file\":\"a/lib.dat\"}",
        r#"{"file":"\x61/lib.dat"}"#,
        r#"{"file":"\u+061/lib.dat"}"#,
        "{\"file\":\"a/\\\nlib.dat\"}",
        r#"{"file":a/lib.dat}"#,
        r#"{file:"b"}"#,
        r#"{"file":lib}"#,
        r#"{"file":"a/lib.dat"#,
        "{\"file\":\u{a0}\"b\"}",
    ] {
        for name in ["fabric.mod.json", "quilt.mod.json"] {
            assert!(read(name, list.as_bytes()).1, "{name}: {list}");
        }
    }
    let large = vec![b' '; (1 << 20) + 1];
    assert!(read("fabric.mod.json", &large).1);
}

#[test]
fn a_mod_s_picture_is_the_png_its_descriptor_names() {
    let png: &[u8] = b"\x89PNG\r\n\x1a\nrest";
    let jar = |files: &[(&str, &[u8])]| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, bytes).unwrap();
        }
        zip.finish().unwrap()
    };
    let icon = |files: &[(&str, &[u8])]| crate::icon(jar(files));
    let own = Some(png.to_vec());
    let fabric = |icon: &str| format!(r#"{{"id":"a","icon":{icon}}}"#);
    let named = fabric(r#""assets/a.png""#);
    assert_eq!(
        icon(&[("fabric.mod.json", named.as_bytes()), ("assets/a.png", png)]),
        own
    );
    let sizes = fabric(r#"{"16":"s.png","64":"m.png","512":"l.png"}"#);
    assert_eq!(
        icon(&[("fabric.mod.json", sizes.as_bytes()), ("m.png", png)]),
        own
    );
    let toml: &[u8] = b"[[mods]]\nmodId=\"a\"\nlogoFile=\"logo.png\"\n";
    assert_eq!(
        icon(&[("META-INF/mods.toml", toml), ("logo.png", png)]),
        own
    );
    let info: &[u8] = br#"[{"modid":"a","logoFile":"/logo.png"}]"#;
    assert_eq!(icon(&[("mcmod.info", info), ("logo.png", png)]), own);
    // Not a PNG, not there, or not named: none.
    assert_eq!(
        icon(&[
            ("fabric.mod.json", named.as_bytes()),
            ("assets/a.png", b"GIF89a")
        ]),
        None
    );
    assert_eq!(icon(&[("fabric.mod.json", named.as_bytes())]), None);
    assert_eq!(icon(&[("fabric.mod.json", br#"{"id":"a"}"#)]), None);
    let huge = [png, &vec![0; crate::MAX_ICON as usize]].concat();
    assert_eq!(
        icon(&[
            ("fabric.mod.json", named.as_bytes()),
            ("assets/a.png", &huge)
        ]),
        None
    );
}
