//! Cleanroom's installer read as data: a whole profile, its natives in
//! Mojang's older form, and Java 25.

use std::collections::HashMap;
use std::io::{Cursor, Write as _};

use serde_json::{Value, json};
use sha2::Digest as _;

use super::*;

const VERSION: &str = "0.7.14-alpha";
const UNIVERSAL: &str =
    "com/cleanroommc/cleanroom/0.7.14-alpha/cleanroom-0.7.14-alpha-universal.jar";
const MAVEN: &str = "https://repo.maven.apache.org/maven2/";

/// Serves fixed bodies by URL; anything else is offline.
struct Files(HashMap<String, Vec<u8>>);

impl Fetch for Files {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        _etag: Option<&'a str>,
        _last_modified: Option<&'a str>,
        _max_bytes: usize,
    ) -> crate::catalog::source::FetchFuture<'a> {
        Box::pin(async move {
            let body = self
                .0
                .get(url)
                .cloned()
                .ok_or_else(|| LauncherError::new(ErrorCode::NetworkError, NOT_HERE))?;
            Ok(crate::catalog::source::Fetched {
                not_modified: false,
                etag: None,
                last_modified: None,
                body,
            })
        })
    }
}

fn native(artifact: &str, os: &str, arch: &str, classifier: &str) -> Value {
    let path = format!("org/lwjgl/{artifact}/3.4.3/{artifact}-3.4.3-{classifier}.jar");
    json!({
        "name": format!("org.lwjgl:{artifact}:3.4.3"),
        "downloads": {"classifiers": {classifier: {
            "url": format!("{MAVEN}{path}"),
            "sha1": "2800e134537db1a175eba41c430b1018eddc48f0",
            "size": 137_717
        }}},
        "natives": {os: classifier},
        "extract": {"exclude": ["META-INF/"]},
        "rules": [{"action": "allow", "os": {"name": os, "arch": arch}}]
    })
}

fn profile(universal: &[u8]) -> Value {
    json!({
        "id": format!("Cleanroom-{VERSION}"),
        "mainClass": "top.outlands.foundation.boot.Foundation",
        "minecraftArguments": "--username ${auth_player_name} --tweakClass net.minecraftforge.fml.common.launcher.FMLTweaker --versionType Cleanroom",
        "javaVersion": {"component": "java-runtime-epsilon", "majorVersion": 25},
        "libraries": [
            {"name": format!("com.cleanroommc:cleanroom:{VERSION}:universal"), "downloads": {"artifact": {
                "path": UNIVERSAL, "url": "",
                "sha1": hex::encode(sha1::Sha1::digest(universal)), "size": universal.len()
            }}},
            {"name": "org.lwjgl:lwjgl:3.4.3", "downloads": {"artifact": {
                "path": "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar",
                "url": format!("{MAVEN}org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar"),
                "sha1": "7ab5265a73d8a959ed62332d546536ae6be2f0d5", "size": 1_255_440
            }}},
            native("lwjgl", "linux", "x64", "natives-linux"),
            native("lwjgl", "osx", "arm64", "natives-macos-arm64"),
            native("lwjgl", "freebsd", "x64", "natives-freebsd"),
            native("lwjgl", "linux", "riscv64", "natives-linux-riscv64"),
            native("lwjgl", "windows", "x86", "natives-windows-x86"),
            {"name": "io.netty:netty-transport-native-epoll:4.2.16.Final:linux-riscv64",
             "downloads": {"artifact": {
                "path": "io/netty/netty-transport-native-epoll/4.2.16.Final/netty-transport-native-epoll-4.2.16.Final-linux-riscv64.jar",
                "url": format!("{MAVEN}io/netty/netty-transport-native-epoll/4.2.16.Final/netty-transport-native-epoll-4.2.16.Final-linux-riscv64.jar"),
                "sha1": "1111111111111111111111111111111111111111", "size": 10
             }},
             "rules": [{"action": "allow", "os": {"name": "linux", "arch": "riscv64"}}]}
        ]
    })
}

fn installer_with(version_profile: &Value, universal: &[u8]) -> Vec<u8> {
    installer_for("1.12.2", version_profile, universal)
}

fn installer_for(game: &str, version_profile: &Value, universal: &[u8]) -> Vec<u8> {
    installer_doing(game, version_profile, universal, json!([]))
}

fn installer_doing(
    game: &str,
    version_profile: &Value,
    universal: &[u8],
    processors: Value,
) -> Vec<u8> {
    installer_listing(game, version_profile, universal, processors, &[])
}

fn installer_listing(
    game: &str,
    version_profile: &Value,
    universal: &[u8],
    processors: Value,
    tools: &[Value],
) -> Vec<u8> {
    let mut install = json!({
        "spec": 1,
        "profile": "Cleanroom",
        "version": format!("Cleanroom-{VERSION}"),
        "minecraft": game,
        "json": "/version.json",
        "path": format!("com.cleanroommc:cleanroom:{VERSION}:universal"),
        "logo": "/cleanroom.png",
        "libraries": [{"name": format!("com.cleanroommc:cleanroom:{VERSION}:universal"),
            "downloads": {"artifact": {"path": UNIVERSAL, "url": "",
                "sha1": hex::encode(sha1::Sha1::digest(universal)), "size": universal.len()}}}],
        "processors": processors,
        "data": {}
    });
    install["libraries"]
        .as_array_mut()
        .unwrap()
        .extend(tools.iter().cloned());
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("install_profile.json", options).unwrap();
    zip.write_all(install.to_string().as_bytes()).unwrap();
    zip.start_file("version.json", options).unwrap();
    zip.write_all(version_profile.to_string().as_bytes())
        .unwrap();
    zip.start_file(format!("maven/{UNIVERSAL}"), options)
        .unwrap();
    zip.write_all(universal).unwrap();
    zip.finish().unwrap().into_inner()
}

fn installer_url() -> String {
    installer_location(LoaderKind::Cleanroom, "1.12.2", VERSION)
        .unwrap()
        .0
}

/// The repository serving this installer, with its `.sha1` and `.sha256`.
fn repository(installer: &[u8], sha256: Option<String>) -> Files {
    let url = installer_url();
    let sha256 = sha256.unwrap_or_else(|| hex::encode(sha2::Sha256::digest(installer)));
    Files(HashMap::from([
        (url.clone(), installer.to_vec()),
        (
            format!("{url}.sha1"),
            hex::encode(sha1::Sha1::digest(installer)).into_bytes(),
        ),
        (format!("{url}.sha256"), sha256.into_bytes()),
    ]))
}

async fn resolve(files: &Files) -> LauncherResult<LoaderManifest> {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let resolver = Resolver {
        loaders: files,
        mojang: files,
        optifine: None,
        root: &root,
    };
    let choice = LoaderChoice {
        kind: LoaderKind::Cleanroom,
        version: VERSION.into(),
    };
    resolver.resolve(&choice, "1.12.2").await.map(|(m, _)| m)
}

#[test]
fn the_installer_lives_on_cleanroom_s_repository() {
    let (url, path) = installer_location(LoaderKind::Cleanroom, "1.12.2", VERSION).unwrap();
    assert_eq!(
        url,
        "https://repo.cleanroommc.com/releases/com/cleanroommc/cleanroom/0.7.14-alpha/cleanroom-0.7.14-alpha-installer.jar"
    );
    assert!(url.ends_with(&path));
    crate::net::SourcePolicy::for_artifact(&url).unwrap();
    // Every build from 0.3.16, only 1.12.2, nothing that is not a version.
    assert!(installer_location(LoaderKind::Cleanroom, "1.12.2", "0.3.16-alpha").is_ok());
    for (game, version) in [
        ("1.12.1", VERSION),
        ("1.7.10", VERSION),
        ("1.12.2", "0.2.9"),
        ("1.12.2", "../0.7.0"),
        ("1.12.2", "0.7.0-alpha/../../x"),
    ] {
        assert!(
            installer_location(LoaderKind::Cleanroom, game, version).is_err(),
            "{game} {version}"
        );
    }
}

/// What a file the test does not hold answers (not a UI text, so kept out of the catalogs).
const NOT_HERE: &str = "offline";

/// Cleanroom 0.6 lists MCP data on a host of its own among its installer's
/// libraries; with no processor to run nothing reads it, so it is not fetched.
#[tokio::test]
async fn an_installer_library_no_processor_reads_is_not_fetched() {
    let universal = b"universal jar";
    let mcp = json!({"name": "de.oceanlabs.mcp:mcp_config:1.12.2-20260220.202731@zip",
        "downloads": {"artifact": {
            "path": "de/oceanlabs/mcp/mcp_config/1.12.2-20260220.202731/mcp_config-1.12.2-20260220.202731.zip",
            "url": "https://maven.example.invalid/releases/de/oceanlabs/mcp/mcp_config/1.12.2-20260220.202731/mcp_config-1.12.2-20260220.202731.zip",
            "sha1": "41d39fe53f395260d1b3a11b1650b8e2b5c5f54b", "size": 10}}});
    let installer = installer_listing("1.12.2", &profile(universal), universal, json!([]), &[mcp]);
    let manifest = resolve(&repository(&installer, None)).await.unwrap();
    let tools: Vec<&str> = manifest
        .installer
        .as_ref()
        .unwrap()
        .libraries
        .iter()
        .map(|l| l.name.as_str())
        .collect();
    assert_eq!(tools, ["com.cleanroommc:cleanroom:0.7.14-alpha:universal"]);
}

#[tokio::test]
async fn a_cleanroom_installer_gives_a_whole_profile_on_java_25() {
    let universal = b"universal jar";
    let installer = installer_with(&profile(universal), universal);
    let manifest = resolve(&repository(&installer, None)).await.unwrap();
    assert!(manifest.whole_profile);
    assert_eq!(
        manifest.java,
        Some(LoaderJava {
            major: 25,
            component: Some("java-runtime-epsilon".into())
        })
    );
    assert_eq!(manifest.profile_id, "Cleanroom-0.7.14-alpha");
    assert_eq!(
        manifest.main_class,
        "top.outlands.foundation.boot.Foundation"
    );
    assert!(
        manifest
            .minecraft_arguments
            .as_deref()
            .unwrap()
            .contains("FMLTweaker")
    );
    assert_eq!(
        manifest.jvm_arguments[0]["value"][0], "-XstartOnFirstThread",
        "{:?}",
        manifest.jvm_arguments
    );
    let names: Vec<&str> = manifest.libraries.iter().map(|l| l.name.as_str()).collect();
    // FreeBSD, RISC-V and 32-bit builds are left out, not pinned.
    assert_eq!(
        names,
        [
            "com.cleanroommc:cleanroom:0.7.14-alpha:universal",
            "org.lwjgl:lwjgl:3.4.3",
            "org.lwjgl:lwjgl:3.4.3:natives-linux",
            "org.lwjgl:lwjgl:3.4.3:natives-macos-arm64",
        ]
    );
    let linux = &manifest.libraries[2];
    assert_eq!(
        linux.path,
        "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar"
    );
    assert_eq!(
        linux.natives.as_deref(),
        Some(&["META-INF/".to_owned()][..])
    );
    // `x64` is the launcher's `x86_64`.
    assert_eq!(linux.rules.as_ref().unwrap()[0]["os"]["arch"], "x86_64");
    assert_eq!(linux.size, Some(137_717));
    // The universal jar comes from the installer itself.
    assert!(manifest.libraries[0].url.is_empty());
    let installer_record = manifest.installer.as_ref().unwrap();
    assert!(installer_record.processors.is_empty());
    assert!(
        installer_record
            .embedded
            .iter()
            .any(|e| e.path == UNIVERSAL)
    );
}

/// Cleanroom before 0.5.16 names the game's profile and no Java: it is
/// read like a whole profile, keeps the game's libraries, and takes the Java its
/// classes are for.
#[tokio::test]
async fn an_older_cleanroom_names_the_game_and_takes_its_java() {
    let universal = b"universal jar";
    let mut inheriting = profile(universal);
    inheriting["inheritsFrom"] = "1.12.2".into();
    inheriting.as_object_mut().unwrap().remove("javaVersion");
    let installer = installer_with(&inheriting, universal);
    let manifest = resolve(&repository(&installer, None)).await.unwrap();
    assert!(!manifest.whole_profile);
    assert_eq!(manifest.java.as_ref().unwrap().major, 25);
    assert_eq!(
        manifest.jvm_arguments[0]["value"][0],
        "-XstartOnFirstThread"
    );
    let names: Vec<&str> = manifest.libraries.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names.len(), 4, "{names:?}");

    // Its classes: Java 21 up to 0.4, Java 25 from 0.5.
    for (version, major, component) in [
        ("0.3.16-alpha", 21, "java-runtime-delta"),
        ("0.4.0", 21, "java-runtime-delta"),
        ("0.4.4-alpha", 21, "java-runtime-delta"),
        ("0.5.0-alpha", 25, "java-runtime-epsilon"),
        ("0.5.15-alpha", 25, "java-runtime-epsilon"),
    ] {
        assert_eq!(
            cleanroom_java(version).unwrap(),
            LoaderJava {
                major,
                component: Some(component.to_owned())
            },
            "{version}"
        );
    }

    // Another game named, or the game named in another shape, is refused.
    for bad in [json!("1.12.1"), json!(["1.12.2"]), json!(1122)] {
        let mut other = profile(universal);
        other["inheritsFrom"] = bad.clone();
        let installer = installer_with(&other, universal);
        assert!(
            resolve(&repository(&installer, None)).await.is_err(),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn a_cleanroom_installer_must_match_both_sums() {
    let universal = b"universal jar";
    let installer = installer_with(&profile(universal), universal);
    let wrong = "0".repeat(64);
    let error = resolve(&repository(&installer, Some(wrong)))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::HashMismatch);
    // Junk where the sum should be.
    for junk in ["", "zz", "<html>", &"a".repeat(63)] {
        assert!(
            resolve(&repository(&installer, Some(junk.to_owned())))
                .await
                .is_err(),
            "{junk}"
        );
    }
}

/// A change made to a good profile, by name.
type Spoil = (&'static str, Box<dyn Fn(&mut Value)>);

#[tokio::test]
async fn an_odd_cleanroom_profile_is_refused() {
    let universal = b"universal jar";
    let cases: Vec<Spoil> = vec![
        (
            "inherits another game",
            Box::new(|p| p["inheritsFrom"] = "1.12.1".into()),
        ),
        (
            "jvm arguments",
            Box::new(|p| p["arguments"] = json!({"jvm": ["-Dfoo=bar"]})),
        ),
        (
            "no java",
            Box::new(|p| {
                p.as_object_mut()
                    .unwrap()
                    .remove("javaVersion")
                    .map(drop)
                    .unwrap_or(())
            }),
        ),
        (
            "java 7",
            Box::new(|p| p["javaVersion"]["majorVersion"] = 7.into()),
        ),
        (
            "java junk",
            Box::new(|p| p["javaVersion"]["component"] = "../x".into()),
        ),
        (
            "path",
            Box::new(|p| p["libraries"][1]["downloads"]["artifact"]["path"] = "../../x.jar".into()),
        ),
        (
            "host",
            Box::new(|p| {
                p["libraries"][1]["downloads"]["artifact"]["url"] =
                    "https://cdn.example/x.jar".into()
            }),
        ),
        (
            "native url",
            Box::new(|p| {
                p["libraries"][2]["downloads"]["classifiers"]["natives-linux"]["url"] =
                    format!("{MAVEN}org/lwjgl/lwjgl/3.4.3/other.jar").into();
            }),
        ),
        (
            "native sha1",
            Box::new(|p| {
                p["libraries"][2]["downloads"]["classifiers"]["natives-linux"]["sha1"] =
                    "nope".into();
            }),
        ),
        (
            "two natives",
            Box::new(|p| {
                p["libraries"][2]["natives"]["windows"] = "natives-windows".into();
            }),
        ),
        (
            "classifier",
            Box::new(|p| p["libraries"][2]["natives"]["linux"] = "../../x".into()),
        ),
        (
            "no rules",
            Box::new(|p| {
                p["libraries"][2]
                    .as_object_mut()
                    .unwrap()
                    .remove("rules")
                    .map(drop)
                    .unwrap_or(())
            }),
        ),
        (
            "rule key",
            Box::new(|p| p["libraries"][2]["rules"][0]["when"] = "always".into()),
        ),
    ];
    for (name, change) in cases {
        let mut version_profile = profile(universal);
        change(&mut version_profile);
        let installer = installer_with(&version_profile, universal);
        assert!(
            resolve(&repository(&installer, None)).await.is_err(),
            "{name}"
        );
    }
    // An installer made for another game version.
    let other = installer_for("1.12.1", &profile(universal), universal);
    assert!(resolve(&repository(&other, None)).await.is_err());
}

#[tokio::test]
async fn a_cleanroom_installer_with_steps_to_run_is_refused() {
    let universal = b"universal jar";
    let installer = installer_doing(
        "1.12.2",
        &profile(universal),
        universal,
        json!([{"jar": "net.minecraftforge:binarypatcher:1.0", "classpath": [], "args": []}]),
    );
    let refused = resolve(&repository(&installer, None)).await.unwrap_err();
    assert_eq!(
        refused.code,
        ErrorCode::UnsupportedVersionMetadata,
        "{refused:?}"
    );
}

#[tokio::test]
async fn cleanroom_has_no_server_here() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let files = Files(HashMap::new());
    let resolver = Resolver {
        loaders: &files,
        mojang: &files,
        optifine: None,
        root: &root,
    };
    let choice = LoaderChoice {
        kind: LoaderKind::Cleanroom,
        version: VERSION.into(),
    };
    assert!(resolver.resolve_server(&choice, "1.12.2").await.is_err());
}
