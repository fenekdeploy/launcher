use std::collections::HashSet;

use serde_json::json;
use sha1::{Digest, Sha1 as Sha1Hasher};

use super::*;

const V1_21_1: &[u8] = include_bytes!("../../../../tests/fixtures/mojang/1.21.1.json");
const V26_3: &[u8] = include_bytes!("../../../../tests/fixtures/mojang/26.3.json");
const SMALL_INDEX: &[u8] =
    include_bytes!("../../../../tests/fixtures/mojang/asset-index-small.json");
const SHA_1_21_1: &str = "499680d659b7a0ccb2fa9a809c345c5baf2ace7d";
const SHA_26_3: &str = "11f1aefe473eefba0af62e3286c33b692807b2eb";

fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(Sha1Hasher::digest(bytes))
}

fn ctx(os: MetaOs, arch: &'static str) -> RuleContext {
    RuleContext::with_default_features(os, arch, Some("10.0".into()))
}

fn plan(bytes: &[u8], version: &str, sha: &str, os: MetaOs, arch: &'static str) -> GamePlan {
    plan_game(
        bytes,
        &format!("https://piston-meta.mojang.com/v1/packages/{sha}/{version}.json"),
        &Sha1::parse(sha).unwrap(),
        version,
        &ctx(os, arch),
    )
    .unwrap()
}

#[test]
fn fixtures_are_the_catalog_descriptors() {
    assert_eq!(sha1_hex(V1_21_1), SHA_1_21_1);
    assert_eq!(sha1_hex(V26_3), SHA_26_3);
}

/// Expected counts were computed independently (Python script in
/// P05) and match document 10 for Windows x64.
#[test]
fn library_selection_matches_the_independent_reference() {
    let cases = [
        (
            V1_21_1,
            "1.21.1",
            SHA_1_21_1,
            MetaOs::Windows,
            "x86_64",
            70,
            66_739_500_u64,
        ),
        (
            V1_21_1,
            "1.21.1",
            SHA_1_21_1,
            MetaOs::Linux,
            "x86_64",
            56,
            61_944_833,
        ),
        (
            V1_21_1,
            "1.21.1",
            SHA_1_21_1,
            MetaOs::Osx,
            "x86_64",
            63,
            64_939_887,
        ),
        (
            V1_21_1,
            "1.21.1",
            SHA_1_21_1,
            MetaOs::Osx,
            "arm64",
            63,
            64_939_887,
        ),
        (
            V26_3,
            "26.3",
            SHA_26_3,
            MetaOs::Windows,
            "x86_64",
            74,
            87_763_720,
        ),
        (
            V26_3,
            "26.3",
            SHA_26_3,
            MetaOs::Linux,
            "x86_64",
            66,
            83_353_549,
        ),
        (
            V26_3,
            "26.3",
            SHA_26_3,
            MetaOs::Osx,
            "x86_64",
            80,
            91_265_044,
        ),
        (
            V26_3,
            "26.3",
            SHA_26_3,
            MetaOs::Osx,
            "arm64",
            80,
            91_265_044,
        ),
    ];
    for (bytes, version, sha, os, arch, count, total) in cases {
        let plan = plan(bytes, version, sha, os, arch);
        assert_eq!(plan.libraries.len(), count, "{version} {os:?} {arch}");
        assert_eq!(plan.libraries.iter().map(|l| l.size).sum::<u64>(), total);
        assert_eq!(plan.classpath.len(), count + 1);
    }
}

#[test]
fn java_major_comes_from_metadata() {
    assert_eq!(
        plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "x86_64")
            .runtime
            .major,
        21
    );
    let p = plan(V26_3, "26.3", SHA_26_3, MetaOs::Osx, "arm64");
    assert_eq!(p.runtime.major, 25);
    assert_eq!(p.runtime.os, TargetOs::Mac);
    assert_eq!(p.runtime.arch, TargetArch::Aarch64);
}

#[test]
fn foreign_os_libraries_are_excluded() {
    for (os, foreign) in [
        (MetaOs::Linux, ["natives-windows", "natives-macos"]),
        (MetaOs::Windows, ["natives-linux", "natives-macos"]),
        (MetaOs::Osx, ["natives-windows", "natives-linux"]),
    ] {
        for (bytes, version, sha) in [(V1_21_1, "1.21.1", SHA_1_21_1), (V26_3, "26.3", SHA_26_3)] {
            let p = plan(bytes, version, sha, os, "x86_64");
            for library in &p.libraries {
                let name = library.provenance.as_deref().unwrap();
                for marker in foreign {
                    assert!(!name.contains(marker), "{version} {os:?}: {name}");
                }
            }
            // OS-allowed native JARs (including other architectures) are kept.
            let own = match os {
                MetaOs::Linux => "natives-linux",
                MetaOs::Windows => "natives-windows",
                MetaOs::Osx => "natives-macos",
            };
            assert!(
                p.libraries
                    .iter()
                    .any(|l| l.provenance.as_deref().unwrap().contains(own))
            );
        }
    }
}

#[test]
fn classpath_is_ordered_canonical_and_ends_with_the_client() {
    let p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Windows, "x86_64");
    assert_eq!(p.classpath.last(), Some(&p.client.path));
    assert_eq!(
        p.client.path,
        "shared/clients/30c73b1c5da787909b2f73340419fdf13b9def88/client.jar"
    );
    assert_eq!(p.client.size, 26_836_906);
    let unique: HashSet<_> = p.classpath.iter().collect();
    assert_eq!(unique.len(), p.classpath.len());
    for (entry, library) in p.classpath.iter().zip(&p.libraries) {
        assert_eq!(entry, &library.path, "classpath follows descriptor order");
        assert_eq!(
            entry,
            &format!("shared/libraries/{}/artifact.jar", library.sha1)
        );
    }
    assert_eq!(
        p.libraries.first().unwrap().provenance.as_deref(),
        Some("com.github.oshi:oshi-core:6.4.10")
    );
}

#[test]
fn arguments_follow_rules_per_os() {
    let mac = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Osx, "arm64");
    assert_eq!(
        mac.jvm_arguments.first().map(String::as_str),
        Some("-XstartOnFirstThread")
    );
    let win = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Windows, "x86_64");
    assert!(
        win.jvm_arguments
            .iter()
            .any(|a| a.starts_with("-XX:HeapDumpPath="))
    );
    assert!(
        !win.jvm_arguments
            .iter()
            .any(|a| a == "-XstartOnFirstThread")
    );
    for p in [&mac, &win] {
        assert!(
            !p.jvm_arguments.iter().any(|a| a == "-Xss1M"),
            "x86 rule never matches"
        );
        let cp = p.jvm_arguments.iter().position(|a| a == "-cp").unwrap();
        assert_eq!(p.jvm_arguments[cp + 1], "${classpath}");
        assert!(
            p.game_arguments
                .windows(2)
                .any(|w| w == ["--width", "${resolution_width}"])
        );
        assert!(
            !p.game_arguments
                .iter()
                .any(|a| a == "--demo" || a.starts_with("--quickPlay"))
        );
    }
    let new = plan(V26_3, "26.3", SHA_26_3, MetaOs::Linux, "x86_64");
    for suffix in ["java", "jna", "lwjgl", "netty"] {
        assert!(
            new.jvm_arguments
                .iter()
                .any(|a| a.ends_with(&format!("${{natives_directory}}/{suffix}")))
        );
    }
    assert!(new.game_arguments.iter().any(|a| a == "${auth_xuid}"));
    assert!(
        !new.game_arguments.iter().any(|a| a == "--userType"),
        "26.3 dropped userType"
    );
}

#[test]
fn logging_and_asset_index_are_planned() {
    let p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "x86_64");
    let logging = p.logging.as_ref().unwrap();
    assert_eq!(logging.id.as_str(), "client-1.12.xml");
    assert_eq!(logging.argument, "-Dlog4j.configurationFile=${path}");
    assert_eq!(
        logging.artifact.path,
        "shared/log-configs/bd65e7d2e3c237be76cfbef4c2405033d7f91521/client-1.12.xml"
    );
    assert_eq!(p.asset_index.id.as_str(), "17");
    assert_eq!(
        p.asset_index.artifact.sha1.as_str(),
        "15200809663f45954c2c9a33ce88849e61aaaecc"
    );
    assert_eq!(p.asset_index.artifact.size, 449_557);
    assert_eq!(
        p.asset_index.artifact.path,
        "metadata/asset-indexes/15200809663f45954c2c9a33ce88849e61aaaecc.json"
    );
}

#[test]
fn every_url_is_on_the_source_allowlist() {
    for (bytes, version, sha) in [(V1_21_1, "1.21.1", SHA_1_21_1), (V26_3, "26.3", SHA_26_3)] {
        let p = plan(bytes, version, sha, MetaOs::Windows, "x86_64");
        for a in p.artifacts() {
            let policy = if a.role == ArtifactRole::AssetIndex {
                SourcePolicy::MojangMetadata
            } else {
                SourcePolicy::MojangArtifacts
            };
            assert!(policy.check(&a.url).is_ok(), "{}", a.url);
        }
    }
}

#[test]
fn plans_are_deterministic_and_serializable() {
    let a = plan(V26_3, "26.3", SHA_26_3, MetaOs::Linux, "x86_64");
    let b = plan(V26_3, "26.3", SHA_26_3, MetaOs::Linux, "x86_64");
    assert_eq!(a, b);
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(serde_json::from_str::<GamePlan>(&json).unwrap(), a);
}

#[test]
fn asset_objects_are_deduplicated_by_hash_and_names_are_not_paths() {
    let mut p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "x86_64");
    plan_assets(&mut p, SMALL_INDEX).unwrap();
    assert_eq!(p.assets.len(), 4, "five names, four unique hashes");
    let evil = p
        .assets
        .iter()
        .find(|a| a.provenance.as_deref() == Some("../../evil/path"))
        .unwrap();
    assert_eq!(
        evil.path,
        "shared/assets/objects/ab/ab00000000000000000000000000000000000002"
    );
    assert!(
        p.assets.windows(2).all(|w| w[0].sha1 < w[1].sha1),
        "sorted by hash"
    );
    for a in &p.assets {
        assert!(SourcePolicy::MojangArtifacts.check(&a.url).is_ok());
    }
    let total = p.total_bytes();
    assert_eq!(
        total,
        p.client.size
            + p.libraries.iter().map(|l| l.size).sum::<u64>()
            + 449_557
            + 888
            + 3665
            + 5362
            + 10
            + 20
    );
}

#[test]
fn asset_index_problems_are_rejected() {
    let mut p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "x86_64");
    let conflict = json!({"objects": {"a": {"hash": "0000000000000000000000000000000000000001", "size": 1},
                                       "b": {"hash": "0000000000000000000000000000000000000001", "size": 2}}});
    assert_eq!(
        plan_assets(&mut p, conflict.to_string().as_bytes())
            .unwrap_err()
            .code,
        ErrorCode::MetadataConflict
    );
    for bad in [
        json!({"virtual": true, "objects": {"../escape": {"hash": "0000000000000000000000000000000000000001", "size": 1}}}),
        json!({"objects": {"a": {"hash": "xyz", "size": 1}}}),
        json!({"objects": {"a": {"hash": "0000000000000000000000000000000000000001"}}}),
        json!({}),
    ] {
        assert_eq!(
            plan_assets(&mut p, bad.to_string().as_bytes())
                .unwrap_err()
                .code,
            ErrorCode::UnsupportedVersionMetadata,
            "{bad}"
        );
    }
}

fn mutate(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(V1_21_1).unwrap();
    edit(&mut value);
    serde_json::to_vec(&value).unwrap()
}

/// Index of the first library without rules, i.e. applicable on every target.
fn uni() -> usize {
    let v: Value = serde_json::from_slice(V1_21_1).unwrap();
    v["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .position(|l| l.get("rules").is_none())
        .unwrap()
}

fn try_plan(bytes: &[u8]) -> LauncherResult<GamePlan> {
    plan_game(
        bytes,
        "https://piston-meta.mojang.com/x.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.21.1",
        &ctx(MetaOs::Linux, "x86_64"),
    )
}

type Edit = Box<dyn FnOnce(&mut Value)>;

#[test]
fn unsupported_formats_and_unsafe_metadata_are_rejected() {
    let cases: Vec<Edit> = vec![
        Box::new(|v| v["inheritsFrom"] = json!("1.21")),
        Box::new(|v| v["type"] = json!("experiment")),
        Box::new(|v| {
            v.as_object_mut().unwrap().remove("arguments");
        }),
        Box::new(|v| {
            v.as_object_mut().unwrap().remove("arguments");
            v["minecraftArguments"] = json!("--username ${auth_player_name} ${unknown}");
        }),
        Box::new(|v| v["id"] = json!("1.21.2")),
        Box::new(|v| {
            v["downloads"]
                .as_object_mut()
                .unwrap()
                .remove("client")
                .map(|_| ())
                .unwrap()
        }),
        Box::new(|v| v["mainClass"] = json!("net.minecraft;rm -rf")),
        Box::new(|v| v["libraries"][uni()]["natives"] = json!({"linux": "natives-linux"})),
        Box::new(|v| v["libraries"][uni()]["downloads"]["classifiers"] = json!({})),
        Box::new(|v| {
            v["libraries"][uni()]["downloads"]["artifact"]["path"] = json!("../../evil.jar")
        }),
        Box::new(|v| {
            v["libraries"][uni()]["downloads"]["artifact"]["url"] =
                json!("https://evil.example/a.jar")
        }),
        Box::new(|v| {
            v["libraries"][uni()]["downloads"]["artifact"]["url"] =
                json!("http://libraries.minecraft.net/a.jar")
        }),
        Box::new(|v| v["libraries"][uni()]["downloads"]["artifact"]["sha1"] = json!("nothex")),
        Box::new(|v| v["downloads"]["client"]["url"] = json!("https://cdn.example/client.jar")),
        Box::new(|v| {
            v["arguments"]["jvm"]
                .as_array_mut()
                .unwrap()
                .push(json!("-p ${launcher_secret_dir}"))
        }),
        Box::new(|v| {
            v["arguments"]["game"]
                .as_array_mut()
                .unwrap()
                .push(json!("${unknown_value}"))
        }),
        Box::new(|v| {
            v["libraries"][uni()]["rules"] = json!([{"action": "allow", "os": {"distro": "x"}}])
        }),
        Box::new(|v| v["assetIndex"]["id"] = json!("../x")),
        Box::new(|v| v["logging"]["client"]["file"]["id"] = json!("../log.xml")),
    ];
    for (i, edit) in cases.into_iter().enumerate() {
        let error = try_plan(&mutate(edit)).unwrap_err();
        assert_eq!(
            error.code,
            ErrorCode::UnsupportedVersionMetadata,
            "case {i}"
        );
    }
    assert!(try_plan(b"{not json").is_err());
}

#[test]
fn feature_gated_placeholders_need_no_implementation() {
    // quickPlay placeholders exist in the descriptors but are excluded by features.
    let p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "x86_64");
    for argument in p.jvm_arguments.iter().chain(&p.game_arguments) {
        assert!(check_placeholders(argument).is_ok(), "{argument}");
    }
}

/// MV03: same Maven coordinate, different digests stay distinct.
#[test]
fn same_coordinate_with_different_digests_is_distinct_content() {
    let bytes = mutate(|v| {
        let mut copy = v["libraries"][uni()].clone();
        copy["downloads"]["artifact"]["sha1"] = json!("1111111111111111111111111111111111111111");
        v["libraries"].as_array_mut().unwrap().push(copy);
    });
    let p = try_plan(&bytes).unwrap();
    let name = p.libraries[0].provenance.clone();
    let same_name: Vec<_> = p
        .libraries
        .iter()
        .filter(|l| l.provenance == name)
        .collect();
    assert_eq!(same_name.len(), 2);
    assert_ne!(same_name[0].path, same_name[1].path);
}

/// MV04: different coordinates with identical digest and size are one object; a
/// conflicting size for that digest is METADATA_CONFLICT.
#[test]
fn identical_digest_is_reused_and_conflicting_size_is_rejected() {
    let base = try_plan(V1_21_1).unwrap();
    let bytes = mutate(|v| {
        let mut copy = v["libraries"][uni()].clone();
        copy["name"] = json!("com.example:renamed:1.0");
        copy["downloads"]["artifact"]["path"] = json!("com/example/renamed/1.0/renamed-1.0.jar");
        copy["downloads"]["artifact"]["url"] =
            json!("https://libraries.minecraft.net/com/example/renamed-1.0.jar");
        v["libraries"].as_array_mut().unwrap().push(copy);
    });
    let p = try_plan(&bytes).unwrap();
    assert_eq!(p.libraries.len(), base.libraries.len());
    assert_eq!(p.classpath, base.classpath);

    let conflict = mutate(|v| {
        let mut copy = v["libraries"][uni()].clone();
        copy["name"] = json!("com.example:renamed:1.0");
        copy["downloads"]["artifact"]["size"] = json!(1);
        v["libraries"].as_array_mut().unwrap().push(copy);
    });
    assert_eq!(
        try_plan(&conflict).unwrap_err().code,
        ErrorCode::MetadataConflict
    );
}

/// Linux on ARM: the x64 natives give way to LWJGL's arm64 builds from Maven
/// Central, LWJGL 2's from our own build on the update server, Java from Adoptium.
#[test]
fn linux_on_arm_runs_lwjgl_3_games_with_lwjgls_arm_natives() {
    // A phone brings its own natives.
    if crate::smooth::PHONE {
        return;
    }
    let p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "arm64");
    assert_eq!(p.runtime.os, TargetOs::Linux);
    assert_eq!(p.runtime.arch, TargetArch::Aarch64);
    let named = |name: &str| {
        p.libraries
            .iter()
            .find(|l| l.provenance.as_deref() == Some(name))
    };
    let core = named("org.lwjgl:lwjgl:3.3.3:natives-linux-arm64").expect("arm64 core natives");
    assert_eq!(
        core.url,
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux-arm64.jar"
    );
    assert!(p.classpath.contains(&core.path));
    assert!(
        named("org.lwjgl:lwjgl:3.3.3").is_some(),
        "the game's own LWJGL jar stays"
    );
    // Nothing of x64 is left, and Tracy's natives have no ARM build.
    assert!(!p.libraries.iter().any(|l| {
        l.provenance.as_deref().is_some_and(|n| {
            n.ends_with(":natives-linux") || n.contains("jtracy:") && n.contains("natives")
        })
    }));
    assert!(p.natives.is_empty());
    let x64 = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "x86_64");
    assert_eq!(
        p.libraries.len(),
        x64.libraries.len(),
        "one stand-in for each native"
    );

    // LWJGL 3.2 (1.14 to 1.18) runs on LWJGL 3.3.3, jar and natives.
    let old = mutate(|v| {
        let libraries = v["libraries"].as_array_mut().unwrap();
        libraries.retain(|l| !l["name"].as_str().unwrap().starts_with("org.lwjgl:lwjgl:"));
        libraries.push(json!({
            "name": "org.lwjgl:lwjgl:3.2.2",
            "downloads": {
                "artifact": {
                    "path": "org/lwjgl/lwjgl/3.2.2/lwjgl-3.2.2.jar",
                    "sha1": "8ad6294407e15780b43e84929c40e4c5e997972e",
                    "size": 321900,
                    "url": "https://libraries.minecraft.net/org/lwjgl/lwjgl/3.2.2/lwjgl-3.2.2.jar"
                },
                "classifiers": {
                    "natives-linux": {
                        "path": "org/lwjgl/lwjgl/3.2.2/lwjgl-3.2.2-natives-linux.jar",
                        "sha1": "ae7976827ca2a3741f6b9a843a89bacd637af350",
                        "size": 124776,
                        "url": "https://libraries.minecraft.net/org/lwjgl/lwjgl/3.2.2/lwjgl-3.2.2-natives-linux.jar"
                    }
                }
            },
            "natives": {"linux": "natives-linux"}
        }));
    });
    let p = plan_game(
        &old,
        "https://piston-meta.mojang.com/x.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.21.1",
        &ctx(MetaOs::Linux, "arm64"),
    )
    .unwrap();
    let names: Vec<&str> = p
        .libraries
        .iter()
        .filter_map(|l| l.provenance.as_deref())
        .collect();
    assert!(names.contains(&"org.lwjgl:lwjgl:3.3.3"));
    assert!(names.contains(&"org.lwjgl:lwjgl:3.3.3:natives-linux-arm64"));
    assert!(!names.iter().any(|n| n.contains("3.2.2")));
    assert!(
        p.natives.is_empty(),
        "LWJGL 3.3 finds its natives on the class path"
    );

    // 1.19 to 1.19.4 name LWJGL 3.3.1 in the split layout: the jar moves to 3.3.3 (as the
    // 22w16a-22w19a snapshots' old layout does), and its natives must follow it.
    let split = mutate(|v| {
        for library in v["libraries"].as_array_mut().unwrap() {
            let name = library["name"].as_str().unwrap().to_owned();
            if let Some(rest) = name.strip_prefix("org.lwjgl:lwjgl:3.3.3") {
                library["name"] = json!(format!("org.lwjgl:lwjgl:3.3.1{rest}"));
            }
        }
    });
    let p = plan_game(
        &split,
        "https://piston-meta.mojang.com/x.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.21.1",
        &ctx(MetaOs::Linux, "arm64"),
    )
    .unwrap();
    let names: Vec<&str> = p
        .libraries
        .iter()
        .filter_map(|l| l.provenance.as_deref())
        .filter(|n| n.starts_with("org.lwjgl:lwjgl:"))
        .collect();
    assert!(names.contains(&"org.lwjgl:lwjgl:3.3.3"), "{names:?}");
    assert!(
        names.contains(&"org.lwjgl:lwjgl:3.3.3:natives-linux-arm64"),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n.contains("3.3.1")), "{names:?}");

    // LWJGL 2 (1.12.2 and older): our build, unpacked into the natives folder.
    let lwjgl2 = mutate(|v| {
        let libraries = v["libraries"].as_array_mut().unwrap();
        libraries.retain(|l| !l["name"].as_str().unwrap().starts_with("org.lwjgl:"));
        libraries.push(json!({
            "name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-nightly-20150209",
            "downloads": {
                "classifiers": {
                    "natives-linux": {
                        "path": "org/lwjgl/lwjgl/lwjgl-platform/2.9.4-nightly-20150209/lwjgl-platform-2.9.4-nightly-20150209-natives-linux.jar",
                        "sha1": "931074f46c795d2f7b30ed6395df5715cfd7675b",
                        "size": 578680,
                        "url": "https://libraries.minecraft.net/org/lwjgl/lwjgl/lwjgl-platform/2.9.4-nightly-20150209/lwjgl-platform-2.9.4-nightly-20150209-natives-linux.jar"
                    }
                }
            },
            "extract": {"exclude": ["META-INF/"]},
            "natives": {"linux": "natives-linux"}
        }));
    });
    let p = plan_game(
        &lwjgl2,
        "https://piston-meta.mojang.com/x.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.21.1",
        &ctx(MetaOs::Linux, "arm64"),
    )
    .unwrap();
    let ours = p
        .libraries
        .iter()
        .find(|l| {
            l.provenance.as_deref() == Some("to.fenek:lwjgl2-natives:2.9.4-1:natives-linux-arm64")
        })
        .expect("our LWJGL 2 build");
    assert_eq!(
        ours.url,
        "https://upd.lapi.sh/linux-arm/2.9.4-1/lwjgl2-natives-linux-arm64.jar"
    );
    assert!(!p.classpath.contains(&ours.path));
    assert_eq!(p.natives.len(), 1);
    assert_eq!(p.natives[0].path, ours.path);
    assert_eq!(p.natives[0].exclude, vec!["META-INF/".to_owned()]);
    assert!(!p.libraries.iter().any(|l| l.url.contains("lwjgl-platform")));

    // A native the list does not know cannot run on Linux on ARM.
    let unknown = mutate(|v| {
        let libraries = v["libraries"].as_array_mut().unwrap();
        let native = libraries
            .iter_mut()
            .find(|l| l["name"] == "org.lwjgl:lwjgl:3.3.3:natives-linux")
            .unwrap();
        native["name"] = json!("org.lwjgl:lwjgl:9.9.9:natives-linux");
    });
    assert_eq!(
        plan_game(
            &unknown,
            "https://piston-meta.mojang.com/x.json",
            &Sha1::parse(SHA_1_21_1).unwrap(),
            "1.21.1",
            &ctx(MetaOs::Linux, "arm64"),
        )
        .unwrap_err()
        .code,
        ErrorCode::UnsupportedPlatform
    );
}

#[test]
fn windows_on_arm_runs_new_versions_natively_and_old_ones_with_x64_java() {
    let p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Windows, "arm64");
    assert_eq!(p.runtime.os, TargetOs::Windows);
    assert_eq!(p.runtime.arch, TargetArch::Aarch64);
    assert!(
        p.libraries
            .iter()
            .any(|l| l.provenance.as_deref() == Some("org.lwjgl:lwjgl:3.3.3:natives-windows-arm64")),
        "LWJGL picks its ARM natives from the classpath"
    );

    let legacy = plan_legacy(MetaOs::Windows, "arm64").unwrap();
    assert_eq!(legacy.runtime.arch, TargetArch::X64);
    assert!(legacy.natives[0].path.contains("6666"), "the x64 natives");
}

/// A pre-1.13 descriptor in the legacy shape: `minecraftArguments`, native
/// classifier jars with `${arch}`, no `javaVersion`.
fn legacy_descriptor() -> Vec<u8> {
    let lib = |sha: &str| json!({"url": format!("https://libraries.minecraft.net/{sha}.jar"), "sha1": sha, "size": 10, "path": format!("x/{sha}.jar")});
    json!({
        "id": "1.12.2", "type": "release", "mainClass": "net.minecraft.client.main.Main",
        "minecraftArguments": "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${assets_root} --assetIndex ${assets_index_name} --uuid ${auth_uuid} --accessToken ${auth_access_token} --userType ${user_type} --versionType ${version_type}",
        "downloads": {"client": {"url": "https://piston-data.mojang.com/c.jar", "sha1": "1111111111111111111111111111111111111111", "size": 5}},
        "assetIndex": {"id": "1.12", "url": "https://piston-meta.mojang.com/i.json", "sha1": "2222222222222222222222222222222222222222", "size": 3, "totalSize": 4},
        "libraries": [
            {"name": "org.lwjgl.lwjgl:lwjgl:2.9.4", "downloads": {"artifact": lib("3333333333333333333333333333333333333333")}},
            {"name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.4",
             "natives": {"linux": "natives-linux", "osx": "natives-osx", "windows": "natives-windows-${arch}"},
             "extract": {"exclude": ["META-INF/"]},
             "downloads": {"classifiers": {
                 "natives-linux": lib("4444444444444444444444444444444444444444"),
                 "natives-osx": lib("5555555555555555555555555555555555555555"),
                 "natives-windows-64": lib("6666666666666666666666666666666666666666")}}}
        ]
    })
    .to_string()
    .into_bytes()
}

fn plan_legacy(os: MetaOs, arch: &'static str) -> LauncherResult<GamePlan> {
    plan_game(
        &legacy_descriptor(),
        "https://piston-meta.mojang.com/1.12.2.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.12.2",
        &ctx(os, arch),
    )
}

#[test]
fn legacy_descriptors_plan_natives_and_launcher_jvm_arguments() {
    let linux = plan_legacy(MetaOs::Linux, "x86_64").unwrap();
    assert_eq!(linux.runtime.major, 8, "no javaVersion means Java 8");
    assert_eq!(linux.natives.len(), 1);
    assert_eq!(
        linux.natives[0].path,
        "shared/libraries/4444444444444444444444444444444444444444/artifact.jar"
    );
    assert_eq!(linux.natives[0].exclude, ["META-INF/"]);
    // Native jars are downloaded but never on the classpath.
    assert!(
        linux
            .libraries
            .iter()
            .any(|l| l.path == linux.natives[0].path)
    );
    assert!(!linux.classpath.contains(&linux.natives[0].path));
    assert_eq!(linux.classpath.len(), 2, "lwjgl jar and client");
    assert_eq!(linux.game_arguments[0], "--username");
    assert_eq!(linux.game_arguments[1], "${auth_player_name}");
    let cp = linux.jvm_arguments.iter().position(|a| a == "-cp").unwrap();
    assert_eq!(linux.jvm_arguments[cp + 1], "${classpath}");
    assert!(
        linux
            .jvm_arguments
            .contains(&"-Djava.library.path=${natives_directory}".to_owned())
    );

    let windows = plan_legacy(MetaOs::Windows, "x86_64").unwrap();
    assert!(
        windows.natives[0].path.contains("6666"),
        "the arch template resolves to 64"
    );
    assert!(windows.jvm_arguments[0].starts_with("-XX:HeapDumpPath="));
    let mac = plan_legacy(MetaOs::Osx, "x86_64").unwrap();
    assert!(mac.natives[0].path.contains("5555"));

    // On Apple silicon, versions with Intel-only natives run x86_64 Java through Rosetta 2.
    let mac_arm64 = plan_legacy(MetaOs::Osx, "arm64").unwrap();
    assert_eq!(mac_arm64.runtime.os, crate::storage::paths::TargetOs::Mac);
    assert_eq!(
        mac_arm64.runtime.arch,
        crate::storage::paths::TargetArch::X64
    );
    assert!(mac_arm64.natives[0].path.contains("5555"));

    // Modern 1.19+ descriptors with native macOS arm64 natives stay native Aarch64.
    let modern_mac = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Osx, "arm64");
    assert_eq!(
        modern_mac.runtime.arch,
        crate::storage::paths::TargetArch::Aarch64
    );
}

#[test]
fn snapshots_and_old_versions_are_accepted_and_java_16_runs_on_17() {
    for version_type in ["snapshot", "old_beta", "old_alpha"] {
        let p = try_plan(&mutate(|v| v["type"] = json!(version_type))).unwrap();
        assert_eq!(p.version_type, version_type);
    }
    let p = try_plan(&mutate(|v| v["javaVersion"]["majorVersion"] = json!(16))).unwrap();
    assert_eq!(p.runtime.major, 17);
}

#[test]
fn legacy_asset_indexes_choose_their_layout() {
    let mut p = plan(V1_21_1, "1.21.1", SHA_1_21_1, MetaOs::Linux, "x86_64");
    let object = json!({"hash": "0000000000000000000000000000000000000001", "size": 1});
    plan_assets(
        &mut p,
        json!({"virtual": true, "objects": {"sound/a.ogg": object}})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    assert_eq!(p.asset_layout, AssetLayout::Virtual);
    plan_assets(
        &mut p,
        json!({"map_to_resources": true, "objects": {"sound/a.ogg": object}})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    assert_eq!(p.asset_layout, AssetLayout::Resources);
    plan_assets(
        &mut p,
        json!({"objects": {"x": object}}).to_string().as_bytes(),
    )
    .unwrap();
    assert_eq!(p.asset_layout, AssetLayout::Modern);
}

fn loader_library(name: &str, url: &str) -> crate::loader::manifest::LoaderLibrary {
    let path = Coordinate::parse(name).unwrap().path();
    crate::loader::manifest::LoaderLibrary {
        name: name.into(),
        url: if url.is_empty() {
            String::new()
        } else {
            format!("{url}{path}")
        },
        path,
        sha1: Some(Sha1::parse(&"c".repeat(40)).unwrap()),
        size: Some(10),
        rules: None,
        natives: None,
    }
}

fn maven_plan() -> GamePlan {
    plan_game_in(
        V1_21_1,
        "https://piston-meta.mojang.com/v1/packages/x/1.21.1.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.21.1",
        &ctx(MetaOs::Linux, "x86_64"),
        LibraryLayout::Maven,
    )
    .unwrap()
}

#[test]
fn maven_layout_keeps_real_library_names() {
    let p = maven_plan();
    assert!(
        p.classpath
            .iter()
            .any(|c| c == "shared/maven/com/mojang/brigadier/1.3.10/brigadier-1.3.10.jar"),
        "{:?}",
        p.classpath
    );
    assert!(
        p.libraries
            .iter()
            .all(|l| l.path.starts_with("shared/maven/"))
    );
    assert!(p.mappings.is_some(), "1.21.1 publishes client mappings");
    assert!(p.loader.is_none() && p.loader_files.is_empty());
}

#[test]
fn a_loader_profile_merges_onto_the_game() {
    use crate::loader::manifest::LoaderManifest;
    let base = maven_plan();
    let manifest = LoaderManifest {
        schema_version: 1,
        kind: LoaderKind::Fabric,
        version: "0.16.14".into(),
        game_version: "1.21.1".into(),
        source: "https://meta.fabricmc.net/v2/x".into(),
        profile_id: "fabric-loader-0.16.14-1.21.1".into(),
        main_class: "net.fabricmc.loader.impl.launch.knot.KnotClient".into(),
        libraries: vec![
            loader_library("org.ow2.asm:asm:9.8", "https://maven.fabricmc.net/"),
            // Replaces the game's gson 2.11.0.
            loader_library(
                "com.google.code.gson:gson:2.99",
                "https://maven.fabricmc.net/",
            ),
            loader_library(
                "net.fabricmc:fabric-loader:0.16.14",
                "https://maven.fabricmc.net/",
            ),
        ],
        jvm_arguments: vec![json!("-DFabricMcEmu= net.minecraft.client.main.Main ")],
        game_arguments: vec![],
        minecraft_arguments: None,
        installer: None,
        server_arguments: None,
        whole_profile: false,
        java: None,
        jar_mods: Vec::new(),
        game_files: Vec::new(),
    };
    let sha = Sha1::parse(&"d".repeat(40)).unwrap();
    let merged =
        apply_loader(base.clone(), &manifest, &sha, &ctx(MetaOs::Linux, "x86_64")).unwrap();
    assert_eq!(merged.main_class, manifest.main_class);
    assert_eq!(merged.game_main_class(), "net.minecraft.client.main.Main");
    assert_eq!(merged.version_name(), "fabric-loader-0.16.14-1.21.1");
    assert_eq!(
        merged.classpath[0],
        "shared/maven/org/ow2/asm/asm/9.8/asm-9.8.jar"
    );
    assert!(
        !merged.classpath.iter().any(|c| c.contains("gson/2.11")),
        "replaced"
    );
    assert!(merged.classpath.iter().any(|c| c.contains("gson/2.99")));
    assert_eq!(
        merged.classpath.last().unwrap(),
        &format!(
            "shared/clients/{}/fabric-loader-0.16.14-1.21.1.jar",
            base.client.sha1
        )
    );
    assert_eq!(merged.client.path, *merged.classpath.last().unwrap());
    assert_eq!(merged.classpath.len(), base.classpath.len() + 2);
    assert_eq!(
        merged.jvm_arguments.last().unwrap(),
        "-DFabricMcEmu= net.minecraft.client.main.Main "
    );
    assert_eq!(merged.game_arguments, base.game_arguments);
    assert!(merged.loader_files.is_empty());
    let loader = merged.loader.as_ref().unwrap();
    assert_eq!(loader.manifest_sha1, sha);
    assert!(loader.provided.is_empty());

    // Another game version, a second loader, or a host off the lists: refused.
    let mut other = manifest.clone();
    other.game_version = "1.20.1".into();
    assert!(apply_loader(base.clone(), &other, &sha, &ctx(MetaOs::Linux, "x86_64")).is_err());
    assert!(apply_loader(merged, &manifest, &sha, &ctx(MetaOs::Linux, "x86_64")).is_err());
    let mut evil = manifest.clone();
    evil.libraries
        .push(loader_library("a.b:c:1", "https://cdn.example/"));
    assert!(apply_loader(base.clone(), &evil, &sha, &ctx(MetaOs::Linux, "x86_64")).is_err());
    // Files only an installer can provide need an installer.
    let mut provided = manifest;
    provided.libraries.push(loader_library("a.b:c:1", ""));
    assert!(apply_loader(base, &provided, &sha, &ctx(MetaOs::Linux, "x86_64")).is_err());
}

/// OptiFine's own patcher, run as an installation runs it: set
/// `OPTIFINE_JAR` (a 1.21.1 build), `CLIENT_JAR` (Mojang's 1.21.1 client) and
/// `JAVA`, then run with `--ignored`.
#[test]
#[ignore = "needs an OptiFine build, the 1.21.1 client and Java"]
fn optifine_builds_its_library_with_its_own_patcher() {
    use crate::loader::optifine::{Release, installer_coordinate, manifest};
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
    let jar = std::fs::read(var("OPTIFINE_JAR")).unwrap();
    let release = Release {
        id: "1.21.1_HD_U_J1".into(),
        game: "1.21.1".into(),
        label: "HD U J1".into(),
        stable: true,
        url: "https://cdn-mods.lapi.sh/f/x".into(),
        sha256: String::new(),
        size: jar.len() as u64,
    };
    let path = crate::loader::coordinate::Coordinate::parse(&installer_coordinate(&release.id))
        .unwrap()
        .path();
    let manifest = manifest(&jar, &release, &path).unwrap();
    let sha = Sha1::parse(&"d".repeat(40)).unwrap();
    let plan = apply_loader(maven_plan(), &manifest, &sha, &ctx(MetaOs::Linux, "x86_64")).unwrap();
    assert_eq!(plan.loader_files.len(), 1);
    assert!(
        plan.game_arguments
            .ends_with(&["--tweakClass".into(), "optifine.OptiFineTweaker".into()])
    );

    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
    let place = |relative: &str, bytes: &[u8]| {
        let file = crate::download::resolve_managed_path(&root, relative).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    place(
        &plan.client.path,
        &std::fs::read(var("CLIENT_JAR")).unwrap(),
    );
    place(&crate::loader::manifest::maven_path(&path), &jar);
    let java = std::path::PathBuf::from(var("JAVA"));
    let lines = std::sync::Mutex::new(Vec::new());
    let log = |line: String| lines.lock().unwrap().push(line);
    let cancel = crate::download::CancelToken::new();
    let generated = crate::loader::processors::prepare(&crate::loader::processors::Inputs {
        root: &root,
        manifest: &manifest,
        plan: &plan,
        java: &java,
        work_dir: dir.path().join("work"),
        cancel: &cancel,
        log: &log,
        quiet_limit: crate::loader::processors::QUIET_LIMIT,
        own_step: true,
    })
    .unwrap_or_else(|e| panic!("{e:?} {:?}", lines.lock().unwrap()));
    let paths: Vec<_> = generated.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "shared/maven/optifine/OptiFine/1.21.1_HD_U_J1/OptiFine-1.21.1_HD_U_J1.jar",
            "shared/maven/optifine/launchwrapper-of/2.3/launchwrapper-of-2.3.jar",
        ]
    );
    assert!(generated[0].size > 1_000_000, "{:?}", generated[0]);
    assert!(crate::loader::processors::verify_generated(
        &root, &generated
    ));
}

#[test]
fn forge_bootstrap_gets_the_library_directory_when_the_profile_leaves_it_out() {
    use crate::loader::manifest::LoaderManifest;
    let manifest = |jvm: Vec<serde_json::Value>| LoaderManifest {
        schema_version: 1,
        kind: LoaderKind::Forge,
        version: "49.0.2".into(),
        game_version: "1.21.1".into(),
        source: "https://maven.minecraftforge.net/x".into(),
        profile_id: "1.20.3-forge-49.0.2".into(),
        main_class: "net.minecraftforge.bootstrap.ForgeBootstrap".into(),
        libraries: vec![],
        jvm_arguments: jvm,
        game_arguments: vec![],
        minecraft_arguments: None,
        installer: None,
        server_arguments: None,
        whole_profile: false,
        java: None,
        jar_mods: Vec::new(),
        game_files: Vec::new(),
    };
    let sha = Sha1::parse(&"d".repeat(40)).unwrap();
    let count = |plan: &GamePlan| {
        plan.jvm_arguments
            .iter()
            .filter(|a| a.starts_with("-DlibraryDirectory="))
            .count()
    };
    let without = manifest(vec![json!("-Djava.net.preferIPv6Addresses=system")]);
    let plan = apply_loader(maven_plan(), &without, &sha, &ctx(MetaOs::Linux, "x86_64")).unwrap();
    assert_eq!(
        plan.jvm_arguments.last().map(String::as_str),
        Some("-DlibraryDirectory=${library_directory}")
    );
    assert_eq!(count(&plan), 1);
    let with = manifest(vec![json!("-DlibraryDirectory=${library_directory}")]);
    let plan = apply_loader(maven_plan(), &with, &sha, &ctx(MetaOs::Linux, "x86_64")).unwrap();
    assert_eq!(count(&plan), 1);
}

#[test]
fn legacy_fabric_replaces_the_game_s_lwjgl_and_its_natives() {
    use crate::loader::manifest::LoaderManifest;
    let base = plan_game_in(
        &legacy_descriptor(),
        "https://piston-meta.mojang.com/1.12.2.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.12.2",
        &ctx(MetaOs::Linux, "x86_64"),
        LibraryLayout::Maven,
    )
    .unwrap();
    let native = |os: &str| {
        let mut library = loader_library(
            &format!("org.lwjgl.lwjgl:lwjgl-platform:2.9.4+legacyfabric.17:natives-{os}"),
            "https://maven.legacyfabric.net/",
        );
        library.rules = Some(json!([{ "action": "allow", "os": { "name": os } }]));
        library.natives = Some(vec!["META-INF/".into()]);
        library
    };
    let manifest = LoaderManifest {
        schema_version: 1,
        kind: LoaderKind::LegacyFabric,
        version: "0.16.14".into(),
        game_version: "1.12.2".into(),
        source: "https://meta.legacyfabric.net/v2/x".into(),
        profile_id: "fabric-loader-0.16.14-1.12.2".into(),
        main_class: "net.fabricmc.loader.impl.launch.knot.KnotClient".into(),
        libraries: vec![
            loader_library(
                "org.lwjgl.lwjgl:lwjgl:2.9.4+legacyfabric.17",
                "https://maven.legacyfabric.net/",
            ),
            native("linux"),
            native("osx"),
            native("windows"),
        ],
        jvm_arguments: vec![],
        game_arguments: vec![],
        minecraft_arguments: None,
        installer: None,
        server_arguments: None,
        whole_profile: false,
        java: None,
        jar_mods: Vec::new(),
        game_files: Vec::new(),
    };
    let sha = Sha1::parse(&"d".repeat(40)).unwrap();
    let merged =
        apply_loader(base.clone(), &manifest, &sha, &ctx(MetaOs::Linux, "x86_64")).unwrap();
    // The game's LWJGL 2.9.4 jar and its Linux natives are gone.
    assert!(
        !merged
            .libraries
            .iter()
            .any(|l| l.sha1.as_str().starts_with("3333"))
    );
    assert!(
        !merged
            .libraries
            .iter()
            .any(|l| l.sha1.as_str().starts_with("4444"))
    );
    assert_eq!(merged.natives.len(), 1, "{:?}", merged.natives);
    assert!(
        merged.natives[0]
            .path
            .ends_with("lwjgl-platform-2.9.4+legacyfabric.17-natives-linux.jar")
    );
    assert_eq!(merged.natives[0].exclude, ["META-INF/"]);
    assert!(
        merged
            .libraries
            .iter()
            .any(|l| l.path == merged.natives[0].path)
    );
    assert!(
        !merged
            .classpath
            .iter()
            .any(|c| c.contains("lwjgl-platform"))
    );
    assert!(merged.classpath[0].ends_with("lwjgl-2.9.4+legacyfabric.17.jar"));

    let windows = plan_game_in(
        &legacy_descriptor(),
        "https://piston-meta.mojang.com/1.12.2.json",
        &Sha1::parse(SHA_1_21_1).unwrap(),
        "1.12.2",
        &ctx(MetaOs::Windows, "x86_64"),
        LibraryLayout::Maven,
    )
    .unwrap();
    let merged = apply_loader(windows, &manifest, &sha, &ctx(MetaOs::Windows, "x86_64")).unwrap();
    assert_eq!(merged.natives.len(), 1);
    assert!(merged.natives[0].path.ends_with("natives-windows.jar"));
    assert!(
        !merged
            .libraries
            .iter()
            .any(|l| l.sha1.as_str().starts_with("6666"))
    );
}

/// Linux on ARM: a loader's own LWJGL 2 natives (Legacy Fabric, Babric) give way
/// to our arm64 build, as the game's do, and its controller natives are left out.
#[test]
fn loaders_lwjgl_2_natives_give_way_to_our_arm_build() {
    use crate::loader::manifest::LoaderManifest;
    if crate::smooth::PHONE {
        return;
    }
    let ours = "to.fenek:lwjgl2-natives:2.9.4-1:natives-linux-arm64";
    let descriptor = String::from_utf8(legacy_descriptor())
        .unwrap()
        .replace(
            "lwjgl-platform:2.9.4\"",
            "lwjgl-platform:2.9.4-nightly-20150209\"",
        )
        .into_bytes();
    for (kind, build) in [
        (LoaderKind::LegacyFabric, "2.9.4+legacyfabric.17"),
        (LoaderKind::Babric, "2.9.4-babric.1"),
    ] {
        let native = |name: &str, os: &str| {
            let mut library = loader_library(name, "https://maven.legacyfabric.net/");
            library.rules = Some(json!([{ "action": "allow", "os": { "name": os } }]));
            library.natives = Some(vec!["META-INF/".into()]);
            library
        };
        let manifest = |libraries| LoaderManifest {
            schema_version: 1,
            kind,
            version: "0.16.14".into(),
            game_version: "1.12.2".into(),
            source: "https://meta.legacyfabric.net/v2/x".into(),
            profile_id: "fabric-loader-0.16.14-1.12.2".into(),
            main_class: "net.fabricmc.loader.impl.launch.knot.KnotClient".into(),
            libraries,
            jvm_arguments: vec![],
            game_arguments: vec![],
            minecraft_arguments: None,
            installer: None,
            server_arguments: None,
            whole_profile: false,
            java: None,
            jar_mods: Vec::new(),
            game_files: Vec::new(),
        };
        let loader = manifest(vec![
            loader_library(
                &format!("org.lwjgl.lwjgl:lwjgl:{build}"),
                "https://maven.legacyfabric.net/",
            ),
            native(
                &format!("org.lwjgl.lwjgl:lwjgl-platform:{build}:natives-linux"),
                "linux",
            ),
            native(
                &format!("org.lwjgl.lwjgl:lwjgl-platform:{build}:natives-windows"),
                "windows",
            ),
            native(
                "net.java.jinput:jinput-platform:2.0.5:natives-linux",
                "linux",
            ),
        ]);
        let sha = Sha1::parse(&"d".repeat(40)).unwrap();
        let at = ctx(MetaOs::Linux, "arm64");
        for layout in [LibraryLayout::Maven, LibraryLayout::Shared] {
            let base = plan_game_in(
                &descriptor,
                "https://piston-meta.mojang.com/1.12.2.json",
                &Sha1::parse(SHA_1_21_1).unwrap(),
                "1.12.2",
                &at,
                layout,
            )
            .unwrap();
            let merged = apply_loader(base, &loader, &sha, &at).unwrap();
            assert_eq!(merged.natives.len(), 1, "{kind:?}: {:?}", merged.natives);
            let jar = merged
                .libraries
                .iter()
                .find(|l| l.path == merged.natives[0].path)
                .unwrap();
            assert_eq!(jar.provenance.as_deref(), Some(ours));
            assert_eq!(
                jar.url,
                "https://upd.lapi.sh/linux-arm/2.9.4-1/lwjgl2-natives-linux-arm64.jar"
            );
            assert!(
                !merged
                    .libraries
                    .iter()
                    .any(|l| l.url.contains("lwjgl-platform") || l.url.contains("jinput")),
                "{kind:?}: the x64 natives are gone"
            );
            assert!(!merged.classpath.contains(&jar.path));
        }
        // A native the list does not know cannot run here.
        let unknown = manifest(vec![native(
            "com.example:evil-platform:1:natives-linux",
            "linux",
        )]);
        let base = plan_game_in(
            &descriptor,
            "https://piston-meta.mojang.com/1.12.2.json",
            &Sha1::parse(SHA_1_21_1).unwrap(),
            "1.12.2",
            &at,
            LibraryLayout::Maven,
        )
        .unwrap();
        assert_eq!(
            apply_loader(base, &unknown, &sha, &at).unwrap_err().code,
            ErrorCode::UnsupportedPlatform
        );
    }
}

#[test]
fn cleanroom_s_whole_profile_replaces_every_game_library() {
    use crate::loader::manifest::{Installer, LoaderJava, LoaderManifest};
    let base = |os, arch, manifest: &LoaderManifest| {
        plan_game_in(
            &legacy_descriptor(),
            "https://piston-meta.mojang.com/1.12.2.json",
            &Sha1::parse(SHA_1_21_1).unwrap(),
            "1.12.2",
            &game_context(&ctx(os, arch), manifest),
            LibraryLayout::Maven,
        )
        .unwrap()
    };
    let native = |os: &str, arch: &str, classifier: &str| {
        let mut library = loader_library(
            &format!("org.lwjgl:lwjgl:3.4.3:{classifier}"),
            "https://repo.maven.apache.org/maven2/",
        );
        library.rules = Some(json!([{ "action": "allow", "os": { "name": os, "arch": arch } }]));
        library.natives = Some(vec!["META-INF/".into()]);
        library
    };
    let mut universal = loader_library("com.cleanroommc:cleanroom:0.7.14-alpha:universal", "");
    universal.sha1 = Some(Sha1::parse(&"e".repeat(40)).unwrap());
    let manifest = LoaderManifest {
        schema_version: 1,
        kind: LoaderKind::Cleanroom,
        version: "0.7.14-alpha".into(),
        game_version: "1.12.2".into(),
        source: "https://repo.cleanroommc.com/releases/x".into(),
        profile_id: "Cleanroom-0.7.14-alpha".into(),
        main_class: "top.outlands.foundation.boot.Foundation".into(),
        libraries: vec![
            universal.clone(),
            loader_library("org.lwjgl:lwjgl:3.4.3", "https://repo.maven.apache.org/maven2/"),
            native("linux", "x86_64", "natives-linux"),
            native("osx", "arm64", "natives-macos-arm64"),
        ],
        jvm_arguments: vec![json!({
            "rules": [{ "action": "allow", "os": { "name": "osx" } }],
            "value": ["-XstartOnFirstThread"],
        })],
        game_arguments: vec![],
        minecraft_arguments: Some(
            "--username ${auth_player_name} --tweakClass net.minecraftforge.fml.common.launcher.FMLTweaker".into(),
        ),
        installer: Some(Installer {
            url: "https://repo.cleanroommc.com/releases/i.jar".into(),
            path: "com/cleanroommc/cleanroom/0.7.14-alpha/cleanroom-0.7.14-alpha-installer.jar"
                .into(),
            sha1: Sha1::parse(&"f".repeat(40)).unwrap(),
            size: 10,
            spec: 1,
            data: std::collections::BTreeMap::new(),
            processors: vec![],
            libraries: vec![],
            embedded: vec![crate::loader::manifest::EmbeddedFile {
                path: universal.path.clone(),
                sha1: universal.sha1.clone().unwrap(),
                size: 10,
                entry: None,
            }],
        }),
        server_arguments: None,
        whole_profile: true,
        java: Some(LoaderJava {
            major: 25,
            component: Some("java-runtime-epsilon".into()),
        }),
        jar_mods: Vec::new(),
        game_files: Vec::new(),
    };
    let sha = Sha1::parse(&"d".repeat(40)).unwrap();
    let linux = base(MetaOs::Linux, "x86_64", &manifest);
    let merged = apply_loader(
        linux.clone(),
        &manifest,
        &sha,
        &ctx(MetaOs::Linux, "x86_64"),
    )
    .unwrap();
    // Nothing of the game's LWJGL 2 is left: not its jar, not its natives.
    assert!(
        !merged
            .libraries
            .iter()
            .any(|l| l.sha1.as_str().starts_with("3333") || l.sha1.as_str().starts_with("4444")),
        "{:?}",
        merged.libraries
    );
    assert_eq!(merged.natives.len(), 1, "{:?}", merged.natives);
    assert!(
        merged.natives[0]
            .path
            .ends_with("lwjgl-3.4.3-natives-linux.jar")
    );
    // The classpath is the profile's, then the game's own client jar.
    assert_eq!(merged.classpath.len(), 3, "{:?}", merged.classpath);
    assert!(merged.classpath[0].ends_with("cleanroom-0.7.14-alpha-universal.jar"));
    assert!(merged.classpath[1].ends_with("lwjgl-3.4.3.jar"));
    assert_eq!(merged.classpath[2], merged.client.path);
    assert!(merged.client.path.ends_with("/Cleanroom-0.7.14-alpha.jar"));
    assert_eq!(merged.asset_index, linux.asset_index);
    assert!(merged.logging.is_none());
    assert_eq!(merged.runtime.major, 25);
    assert_eq!(
        merged.runtime.component.as_deref(),
        Some("java-runtime-epsilon")
    );
    assert_eq!(merged.main_class, "top.outlands.foundation.boot.Foundation");
    assert!(
        merged
            .game_arguments
            .contains(&"net.minecraftforge.fml.common.launcher.FMLTweaker".to_owned())
    );
    assert!(
        !merged
            .jvm_arguments
            .iter()
            .any(|a| a == "-XstartOnFirstThread")
    );
    assert_eq!(merged.loader.as_ref().unwrap().provided.len(), 1);

    // On Apple silicon its own natives run, with the window on the first thread.
    let mac = apply_loader(
        base(MetaOs::Osx, "arm64", &manifest),
        &manifest,
        &sha,
        &ctx(MetaOs::Osx, "arm64"),
    )
    .unwrap();
    assert_eq!(mac.natives.len(), 1);
    assert!(mac.natives[0].path.ends_with("natives-macos-arm64.jar"));
    assert!(
        mac.jvm_arguments
            .iter()
            .any(|a| a == "-XstartOnFirstThread")
    );
    assert_eq!(mac.runtime.arch, crate::storage::paths::TargetArch::Aarch64);
    // Loaders without native LWJGL 3 (e.g. Forge or Legacy Fabric on < 1.19) keep
    // Intel-only natives and fall back to x86_64 via Rosetta 2 on Apple silicon.
    let mut forge = manifest.clone();
    forge.kind = LoaderKind::Forge;
    forge.whole_profile = false;
    forge.libraries.clear();
    assert_eq!(
        game_context(&ctx(MetaOs::Osx, "arm64"), &forge).arch,
        "arm64"
    );
    let forge_mac = apply_loader(
        base(MetaOs::Osx, "arm64", &forge),
        &forge,
        &sha,
        &ctx(MetaOs::Osx, "arm64"),
    )
    .unwrap();
    assert_eq!(
        forge_mac.runtime.arch,
        crate::storage::paths::TargetArch::X64
    );
    assert!(forge_mac.natives[0].path.contains("5555"));

    // Cleanroom before 0.5.16 names the game's profile: the game keeps its
    // other libraries (authlib here), and only its LWJGL 2 and natives give way.
    let mut inheriting = manifest.clone();
    inheriting.whole_profile = false;
    let mut descriptor: Value = serde_json::from_slice(&legacy_descriptor()).unwrap();
    descriptor["libraries"].as_array_mut().unwrap().push(json!({
        "name": "com.mojang:authlib:1.5.25",
        "downloads": {"artifact": {"url": "https://libraries.minecraft.net/a.jar",
            "sha1": "7777777777777777777777777777777777777777", "size": 10, "path": "x/a.jar"}}
    }));
    for (os, arch) in [(MetaOs::Linux, "x86_64"), (MetaOs::Osx, "arm64")] {
        let game = plan_game_in(
            &serde_json::to_vec(&descriptor).unwrap(),
            "https://piston-meta.mojang.com/1.12.2.json",
            &Sha1::parse(SHA_1_21_1).unwrap(),
            "1.12.2",
            &game_context(&ctx(os, arch), &inheriting),
            LibraryLayout::Maven,
        )
        .unwrap();
        let merged = apply_loader(game, &inheriting, &sha, &ctx(os, arch)).unwrap();
        let shas: Vec<&str> = merged.libraries.iter().map(|l| l.sha1.as_str()).collect();
        assert!(shas.iter().any(|s| s.starts_with("7777")), "{shas:?}");
        assert!(
            !shas
                .iter()
                .any(|s| s.starts_with("3333") || s.starts_with("4444") || s.starts_with("5555")),
            "{shas:?}"
        );
        assert_eq!(merged.natives.len(), 1, "{:?}", merged.natives);
        assert!(merged.logging.is_none());
        assert_eq!(merged.runtime.major, 25);
        // Cleanroom's, then the game's authlib, then its client jar.
        assert_eq!(merged.classpath.len(), 4, "{:?}", merged.classpath);
        assert_eq!(merged.classpath[2], "shared/maven/x/a.jar");
        assert_eq!(merged.classpath[3], merged.client.path);
    }
    // Windows on x64 has no native in this profile: none of the game's comes back.
    let windows = apply_loader(
        base(MetaOs::Windows, "x86_64", &manifest),
        &manifest,
        &sha,
        &ctx(MetaOs::Windows, "x86_64"),
    )
    .unwrap();
    assert!(windows.natives.is_empty());
}

/// Forge 1.7.2–1.11 runs the game's Log4j 2.0-beta9, which Log4Shell affects and
/// whose `formatMsgNoLookups` switch came later: Mojang's patched logging setup is the
/// only fix there. The oldest Forge profiles repeat the whole game; read like
/// the later ones, they keep it.
#[test]
fn forge_1_7_keeps_the_games_patched_logging_setup() {
    use crate::loader::manifest::LoaderManifest;
    for (game, forge) in [
        ("1.7.2", "1.7.2-10.12.0.967"),
        ("1.7.10", "1.7.10-10.13.0.1150"),
    ] {
        let mut descriptor: Value = serde_json::from_slice(&legacy_descriptor()).unwrap();
        descriptor["id"] = json!(game);
        descriptor["logging"] = json!({"client": {
            "argument": "-Dlog4j.configurationFile=${path}",
            "file": {"id": "client-1.7.xml", "sha1": "50c9cc4af6d853d9fc137c84bcd153e2bd3a9a82",
                "size": 966,
                "url": "https://piston-data.mojang.com/v1/objects/50c9cc4af6d853d9fc137c84bcd153e2bd3a9a82/client-1.7.xml"},
            "type": "log4j2-xml"}});
        let base = plan_game_in(
            &serde_json::to_vec(&descriptor).unwrap(),
            "https://piston-meta.mojang.com/v.json",
            &Sha1::parse(SHA_1_21_1).unwrap(),
            game,
            &ctx(MetaOs::Linux, "x86_64"),
            LibraryLayout::Maven,
        )
        .unwrap();
        assert!(base.logging.is_some());
        let manifest = LoaderManifest {
            schema_version: 1,
            kind: LoaderKind::Forge,
            version: forge.split_once('-').unwrap().1.into(),
            game_version: game.into(),
            source: "https://maven.minecraftforge.net/x".into(),
            profile_id: format!("{game}-Forge{}", forge.split_once('-').unwrap().1),
            main_class: "net.minecraft.launchwrapper.Launch".into(),
            libraries: vec![
                loader_library(
                    &format!("net.minecraftforge:forge:{forge}"),
                    "https://maven.minecraftforge.net/",
                ),
                loader_library(
                    "net.minecraft:launchwrapper:1.12",
                    "https://libraries.minecraft.net/",
                ),
            ],
            jvm_arguments: vec![],
            game_arguments: vec![],
            minecraft_arguments: Some(
                "--username ${auth_player_name} --tweakClass cpw.mods.fml.common.launcher.FMLTweaker"
                    .into(),
            ),
            installer: None,
            server_arguments: None,
            whole_profile: false,
            java: None,
            jar_mods: Vec::new(),
            game_files: Vec::new(),
        };
        let sha = Sha1::parse(&"d".repeat(40)).unwrap();
        let merged = apply_loader(base, &manifest, &sha, &ctx(MetaOs::Linux, "x86_64")).unwrap();
        let logging = merged.logging.as_ref().expect("the game's logging setup");
        assert_eq!(logging.id.as_str(), "client-1.7.xml", "{game}");
        assert_eq!(logging.argument, "-Dlog4j.configurationFile=${path}");
        assert!(
            merged
                .artifacts()
                .any(|a| a.sha1.as_str() == "50c9cc4af6d853d9fc137c84bcd153e2bd3a9a82"),
            "{game}: the file is installed"
        );
    }
}

// Forge before 1.6 (stage 5): its archive is laid over the game's jar, whose
// main class and arguments stay; FML's libraries are downloaded for the game folder.
#[test]
fn jar_mods_replace_the_client_on_the_classpath_and_keep_the_game_s_start() {
    use crate::loader::manifest::{GameFile, LoaderManifest};
    let base = maven_plan();
    let forge = crate::loader::manifest::LoaderLibrary {
        name: "net.minecraftforge:forge:1.21.1-7.8.1.738:universal@zip".into(),
        path: "net/minecraftforge/forge/1.21.1-7.8.1.738/forge-1.21.1-7.8.1.738-universal.zip"
            .into(),
        url: "https://maven.minecraftforge.net/net/minecraftforge/forge/1.21.1-7.8.1.738/forge-1.21.1-7.8.1.738-universal.zip".into(),
        sha1: Some(Sha1::parse(&"e".repeat(40)).unwrap()),
        size: Some(2_033_732),
        rules: None,
        natives: None,
    };
    let argo = GameFile {
        name: "lib/argo-small-3.2.jar".into(),
        url: "https://files.prismlauncher.org/fmllibs/argo-small-3.2.jar".into(),
        sha1: Sha1::parse("58912ea2858d168c50781f956fa5b59f0f7c6b51").unwrap(),
        size: 91_333,
    };
    let manifest = LoaderManifest {
        schema_version: 1,
        kind: LoaderKind::Forge,
        version: "1.21.1-7.8.1.738".into(),
        game_version: "1.21.1".into(),
        source: forge.url.clone(),
        profile_id: "1.21.1-Forge7.8.1.738".into(),
        main_class: String::new(),
        libraries: Vec::new(),
        jvm_arguments: Vec::new(),
        game_arguments: Vec::new(),
        minecraft_arguments: None,
        installer: None,
        server_arguments: None,
        whole_profile: false,
        java: None,
        jar_mods: vec![forge.clone()],
        game_files: vec![argo.clone()],
    };
    let sha = Sha1::parse(&"d".repeat(40)).unwrap();
    let ctx = ctx(MetaOs::Linux, "x86_64");
    let merged = apply_loader(base.clone(), &manifest, &sha, &ctx).unwrap();
    assert_eq!(merged.main_class, base.main_class);
    assert_eq!(merged.game_main_class(), base.main_class);
    assert_eq!(merged.game_arguments, base.game_arguments);
    assert_eq!(merged.jvm_arguments, base.jvm_arguments);
    let jar = merged.jar_mods.as_ref().unwrap();
    assert_eq!(
        jar.parts,
        [
            merged.client.path.clone(),
            format!("shared/maven/{}", forge.path)
        ]
    );
    assert_eq!(
        jar.path,
        crate::loader::jarmods::built_path(
            &[&base.client.sha1, forge.sha1.as_ref().unwrap()],
            "1.21.1-Forge7.8.1.738"
        )
    );
    // The built jar takes the client's place; the client is still downloaded.
    assert_eq!(merged.classpath.last().unwrap(), &jar.path);
    assert!(!merged.classpath.contains(&merged.client.path));
    assert_eq!(merged.classpath.len(), base.classpath.len());
    let downloads: Vec<&str> = merged
        .loader_files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(
        downloads,
        [
            format!("shared/maven/{}", forge.path).as_str(),
            "shared/game-files/58912ea2858d168c50781f956fa5b59f0f7c6b51/argo-small-3.2.jar",
        ]
    );
    assert_eq!(merged.game_files.len(), 1);
    assert_eq!(merged.game_files[0].name, "lib/argo-small-3.2.jar");
    assert_eq!(merged.game_files[0].path, downloads[1]);

    // Anything but `lib/<file>` in the game folder is refused, and a loader with no
    // main class of its own needs jar mods.
    for bad in [
        "argo.jar",
        "lib/../options.txt",
        "saves/x.jar",
        "lib/a/b.jar",
        "lib/a b.jar",
    ] {
        let mut wrong = manifest.clone();
        wrong.game_files[0].name = bad.into();
        assert!(
            apply_loader(base.clone(), &wrong, &sha, &ctx).is_err(),
            "{bad}"
        );
    }
    let mut wrong = manifest.clone();
    wrong.jar_mods.clear();
    assert!(apply_loader(base.clone(), &wrong, &sha, &ctx).is_err());
    let mut wrong = manifest;
    wrong.jar_mods[0].path = "../x.zip".into();
    assert!(apply_loader(base, &wrong, &sha, &ctx).is_err());
}

#[test]
fn lwjgl3ify_s_whole_profile_keeps_the_games_jar_assets_and_logging() {
    use crate::loader::manifest::{GameFile, LoaderJava, LoaderManifest};
    let mut descriptor: Value = serde_json::from_slice(&legacy_descriptor()).unwrap();
    descriptor["logging"] = json!({ "client": {
        "argument": "-Dlog4j.configurationFile=${path}",
        "type": "log4j2-xml",
        "file": { "id": "client-1.7.xml", "sha1": "50c9cc4af6d853d9fc137c84bcd153e2bd3a9a82",
            "size": 966, "url": "https://piston-data.mojang.com/client-1.7.xml" },
    }});
    let descriptor = serde_json::to_vec(&descriptor).unwrap();
    let mut native = loader_library(
        "org.lwjgl:lwjgl-natives-linux:3.4.3",
        "https://repo.maven.apache.org/maven2/",
    );
    native.rules = Some(json!([{ "action": "allow", "os": { "name": "linux" } }]));
    let sha1 = Sha1::parse(&"a".repeat(40)).unwrap();
    let manifest = LoaderManifest {
        schema_version: 1,
        kind: LoaderKind::Lwjgl3ify,
        version: "3.1.0".into(),
        game_version: "1.12.2".into(),
        source: "https://nexus.gtnewhorizons.com/repository/public/x.jar".into(),
        profile_id: "1.7.10-Forge10.13.4.1614-1.7.10-lwjgl3ify-3.1.0".into(),
        main_class: "com.gtnewhorizons.retrofuturabootstrap.MainStartOnFirstThread".into(),
        libraries: vec![
            loader_library(
                "com.github.GTNewHorizons:lwjgl3ify:3.1.0:forgePatches",
                "https://nexus.gtnewhorizons.com/repository/public/",
            ),
            loader_library("org.lwjgl:lwjgl:3.4.3", "https://repo.maven.apache.org/maven2/"),
            native,
        ],
        jvm_arguments: vec![
            json!("-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoader"),
            json!({ "rules": [{ "action": "allow", "os": { "name": "osx" } }],
                "value": ["-XstartOnFirstThread"] }),
        ],
        game_arguments: vec![],
        minecraft_arguments: Some(
            "--username ${auth_player_name} --tweakClass cpw.mods.fml.common.launcher.FMLTweaker"
                .into(),
        ),
        installer: None,
        server_arguments: None,
        whole_profile: true,
        java: Some(LoaderJava {
            major: 25,
            component: Some("java-runtime-epsilon".into()),
        }),
        jar_mods: Vec::new(),
        game_files: vec![GameFile {
            name: "mods/lwjgl3ify-3.1.0.jar".into(),
            url: "https://nexus.gtnewhorizons.com/repository/public/com/github/GTNewHorizons/lwjgl3ify/3.1.0/lwjgl3ify-3.1.0.jar".into(),
            sha1: sha1.clone(),
            size: 10,
        }],
    };
    let plan_on = |os, arch| {
        let game = plan_game_in(
            &descriptor,
            "https://piston-meta.mojang.com/1.12.2.json",
            &Sha1::parse(SHA_1_21_1).unwrap(),
            "1.12.2",
            &game_context(&ctx(os, arch), &manifest),
            LibraryLayout::Maven,
        )
        .unwrap();
        apply_loader(game, &manifest, &sha1, &ctx(os, arch)).unwrap()
    };
    let linux = plan_on(MetaOs::Linux, "x86_64");
    // Nothing of the game's LWJGL 2 is left, natives included: LWJGL 3 takes its
    // own from the classpath.
    assert!(linux.natives.is_empty(), "{:?}", linux.natives);
    assert_eq!(linux.classpath.len(), 4, "{:?}", linux.classpath);
    assert!(linux.classpath[0].ends_with("lwjgl3ify-3.1.0-forgePatches.jar"));
    assert!(linux.classpath[2].ends_with("lwjgl-natives-linux-3.4.3.jar"));
    assert_eq!(linux.classpath[3], linux.client.path);
    // The game's Log4j stays, and so does its config.
    assert_eq!(
        linux.logging.as_ref().map(|l| l.id.as_str()),
        Some("client-1.7.xml")
    );
    assert_eq!(linux.runtime.major, 25);
    assert_eq!(
        linux.main_class,
        "com.gtnewhorizons.retrofuturabootstrap.MainStartOnFirstThread"
    );
    assert!(
        linux
            .jvm_arguments
            .iter()
            .any(|a| a.contains("RfbSystemClassLoader"))
    );
    assert!(
        !linux
            .jvm_arguments
            .iter()
            .any(|a| a == "-XstartOnFirstThread")
    );
    // The mod's jar goes into the game's `mods/`.
    assert_eq!(linux.game_files.len(), 1);
    assert_eq!(linux.game_files[0].name, "mods/lwjgl3ify-3.1.0.jar");
    // Apple silicon runs it natively, the window on the first thread; the game's
    // Intel-only LWJGL 2 natives are not asked for.
    let mac = plan_on(MetaOs::Osx, "arm64");
    assert!(mac.natives.is_empty());
    assert_eq!(mac.runtime.arch, crate::storage::paths::TargetArch::Aarch64);
    assert!(
        mac.jvm_arguments
            .iter()
            .any(|a| a == "-XstartOnFirstThread")
    );
    assert!(!mac.classpath.iter().any(|p| p.contains("natives-linux")));
}
