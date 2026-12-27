use std::io::Write as _;

use serde_json::{Value, json};

use super::*;

const VERSION: &str = "3.1.0";

fn artifact(name: &str, url: &str) -> Value {
    json!({
        "name": name,
        "downloads": { "artifact": {
            "sha1": "2800e134537db1a175eba41c430b1018eddc48f0",
            "size": 137717,
            "url": url,
        }},
    })
}

/// A profile in the shape of 3.1.0's, with a few of its libraries.
fn profile() -> Value {
    let mut jvm = vec![
        json!({ "rules": [{ "action": "allow", "os": { "name": "windows" } }],
            "value": "-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump" }),
        json!({ "rules": [{ "action": "allow", "os": { "arch": "x86" } }], "value": "-Xss1M" }),
        json!({ "rules": [{ "action": "allow", "os": { "name": "osx" } }],
            "value": ["-XstartOnFirstThread"] }),
    ];
    for arg in [
        "-Djava.library.path=${natives_directory}",
        "-cp",
        "${classpath}",
        "-Dfile.encoding=UTF-8",
        "-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoader",
        "--enable-native-access",
        "ALL-UNNAMED",
        "--add-opens",
        "java.base/java.lang=ALL-UNNAMED",
        "--add-opens",
        "jdk.naming.dns/com.sun.jndi.dns=ALL-UNNAMED,java.naming",
    ] {
        jvm.push(Value::from(arg));
    }
    let mut game: Vec<Value> = GAME_ARGUMENTS.iter().map(|a| Value::from(*a)).collect();
    game.push(
        json!({ "rules": [{ "action": "allow", "features": { "is_demo_user": true } }],
        "value": "--demo" }),
    );
    game.push(
        json!({ "rules": [{ "action": "allow", "features": { "has_custom_resolution": true } }],
        "value": ["--width", "${resolution_width}", "--height", "${resolution_height}"] }),
    );
    let mut freebsd = artifact(
        "org.lwjgl:lwjgl-natives-freebsd:3.4.3",
        "https://repo1.maven.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-freebsd.jar",
    );
    freebsd["rules"] = json!([{ "action": "allow", "os": { "name": "freebsd" } }]);
    let mut linux = artifact(
        "org.lwjgl:lwjgl-natives-linux:3.4.3",
        "https://repo1.maven.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar",
    );
    linux["rules"] = json!([{ "action": "allow", "os": { "name": "linux" } }]);
    json!({
        "id": "1.7.10-Forge10.13.4.1614-1.7.10-lwjgl3ify-3.1.0",
        "mainClass": "com.gtnewhorizons.retrofuturabootstrap.MainStartOnFirstThread",
        "assets": "1.7.10",
        "assetIndex": { "id": "1.7.10" },
        "javaVersion": { "component": "java-runtime-epsilon", "majorVersion": 25 },
        "arguments": { "game": game, "jvm": jvm },
        "libraries": [
            artifact(
                "com.mojang:authlib:1.5.21",
                "https://libraries.minecraft.net/com/mojang/authlib/1.5.21/authlib-1.5.21.jar",
            ),
            artifact(
                "org.lwjgl:lwjgl:3.4.3",
                "https://repo1.maven.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar",
            ),
            linux,
            freebsd,
            artifact(
                "com.github.GTNewHorizons:lwjgl3ify:3.1.0:forgePatches",
                "https://nexus.gtnewhorizons.com/repository/public/com/github/GTNewHorizons/lwjgl3ify/3.1.0/lwjgl3ify-3.1.0-forgePatches.jar",
            ),
            {
                "name": "net.java.jinput:jinput-platform:2.0.5",
                "natives": { "linux": "natives-linux" },
                "extract": { "exclude": ["META-INF/"] },
                "downloads": { "classifiers": { "natives-linux": {
                    "path": "net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-linux.jar",
                    "sha1": "7ff832a6eb9ab6a767f1ade2b548092d0fa64795",
                    "size": 10362,
                    "url": "https://libraries.minecraft.net/net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-linux.jar",
                }}},
            },
        ],
    })
}

fn names(read: &Profile) -> Vec<&str> {
    read.libraries
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect()
}

#[test]
fn a_release_profile_is_read_into_the_launchers_terms() {
    let read = profile_of(&profile(), VERSION).unwrap();
    assert_eq!(read.id, "1.7.10-Forge10.13.4.1614-1.7.10-lwjgl3ify-3.1.0");
    assert_eq!(
        read.main_class,
        "com.gtnewhorizons.retrofuturabootstrap.MainStartOnFirstThread"
    );
    assert_eq!(read.java.major, 25);
    assert_eq!(read.java.component.as_deref(), Some("java-runtime-epsilon"));
    // FreeBSD runs nothing of the launcher's, and jinput's old natives are left out.
    assert_eq!(
        names(&read),
        [
            "com.mojang:authlib:1.5.21",
            "org.lwjgl:lwjgl:3.4.3",
            "org.lwjgl:lwjgl-natives-linux:3.4.3",
            "com.github.GTNewHorizons:lwjgl3ify:3.1.0:forgePatches",
        ]
    );
    // Maven Central by the name the launcher reaches it at, each file at its path
    // there.
    assert_eq!(
        read.libraries[1]["downloads"]["artifact"]["url"],
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar"
    );
    assert_eq!(
        read.libraries[2]["downloads"]["artifact"]["path"],
        "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar"
    );
    assert_eq!(read.minecraft_arguments, GAME_ARGUMENTS.join(" "));
    // What the launcher gives itself is dropped; lwjgl3ify's own options stay in order.
    let strings: Vec<&str> = read
        .jvm_arguments
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        strings,
        [
            "-Dfile.encoding=UTF-8",
            "-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoader",
            "--enable-native-access",
            "ALL-UNNAMED",
            "--add-opens",
            "java.base/java.lang=ALL-UNNAMED",
            "--add-opens",
            "jdk.naming.dns/com.sun.jndi.dns=ALL-UNNAMED,java.naming",
        ]
    );
    let rules: Vec<&Value> = read
        .jvm_arguments
        .iter()
        .filter(|v| v.is_object())
        .collect();
    assert_eq!(rules, [&first_thread()]);
}

#[test]
fn only_releases_from_3_0_28_before_4_are_installed() {
    for good in ["3.0.28", "3.0.42", "3.1.0", "3.12.100"] {
        assert!(supported(good), "{good}");
    }
    for bad in [
        "3.0.26",
        "3.0.27",
        "3.0.19",
        "2.1.18",
        "4.0.0",
        "3.0.0-beta.11",
        "3.1",
        "3.1.0.1",
        "3.1.0+x",
        "3..1",
        "",
        "../3.1.0",
        "3.1.0/../../x",
        "3.1.9999999",
    ] {
        assert!(!supported(bad), "{bad}");
    }
}

#[test]
fn the_release_list_keeps_only_releases_it_installs() {
    let xml = br#"<?xml version="1.0"?><metadata><versioning><versions>
        <version>2.1.18</version><version>3.0.0-beta.1</version>
        <version>3.0.26</version><version>3.0.27</version><version>3.0.28</version><version> 3.1.0 </version><version>3.1.0</version>
        <version>../../evil</version><version>3.2.0<x/></version>
        <version>3.0.42"><script></version><version>3.0.20"""#;
    assert_eq!(versions(xml), ["3.0.28", "3.1.0"]);
    assert!(versions(b"").is_empty());
    assert!(versions(&[0xff, 0xfe, b'<']).is_empty());
}

#[test]
fn a_profile_in_another_shape_is_refused() {
    let refused = |change: &dyn Fn(&mut Value)| {
        let mut p = profile();
        change(&mut p);
        profile_of(&p, VERSION).is_err()
    };
    let jvm = |p: &mut Value| p["arguments"]["jvm"].as_array_mut().unwrap().clone();
    assert!(refused(&|p| p["inheritsFrom"] = "1.7.10".into()));
    assert!(refused(&|p| p["assets"] = "1.12".into()));
    assert!(refused(&|p| p["assetIndex"]["id"] = "1.12".into()));
    assert!(refused(
        &|p| p["mainClass"] = "net.minecraft.launchwrapper.Launch".into()
    ));
    assert!(refused(&|p| p["mainClass"] = Value::Null));
    assert!(refused(&|p| p["id"] = "1.7.10-lwjgl3ify-3.0.42".into()));
    assert!(refused(&|p| p["id"] = "../1.7.10-lwjgl3ify-3.1.0".into()));
    assert!(refused(
        &|p| p["id"] = "1.7.10-x/../../lwjgl3ify-3.1.0".into()
    ));
    assert!(refused(&|p| p["javaVersion"]["majorVersion"] = 8.into()));
    assert!(refused(&|p| p["javaVersion"]["majorVersion"] = 99.into()));
    assert!(refused(
        &|p| p["javaVersion"]["component"] = "../java".into()
    ));
    // An option that is not on the list, or a list value with more in it.
    for bad in [
        "-javaagent:evil.jar",
        "-Djava.security.manager=allow",
        "-Dlog4j2.formatMsgNoLookups=false",
        "-XX:OnOutOfMemoryError=calc",
    ] {
        assert!(
            refused(&|p| {
                let mut list = jvm(p);
                list.push(bad.into());
                p["arguments"]["jvm"] = Value::Array(list);
            }),
            "{bad}"
        );
    }
    for bad in [
        "java.base/java.lang=ALL-UNNAMED -javaagent:x.jar",
        "java.base/java.lang",
        "java.base=ALL-UNNAMED",
        "java.base/java.lang=",
        "java.base/../x=ALL-UNNAMED",
        "java.base/java.lang=ALL-UNNAMED,",
        "-javaagent:x/y=ALL-UNNAMED",
    ] {
        assert!(
            refused(&|p| {
                let mut list = jvm(p);
                list.extend(["--add-opens".into(), bad.into()]);
                p["arguments"]["jvm"] = Value::Array(list);
            }),
            "{bad}"
        );
    }
    assert!(refused(&|p| {
        let mut list = jvm(p);
        list.push("--add-opens".into());
        p["arguments"]["jvm"] = Value::Array(list);
    }));
    assert!(refused(&|p| {
        let mut list = jvm(p);
        list.extend(["--enable-native-access".into(), "java.base".into()]);
        p["arguments"]["jvm"] = Value::Array(list);
    }));
    assert!(refused(&|p| {
        let mut list = jvm(p);
        list.push(json!({ "rules": [], "value": "-javaagent:evil.jar" }));
        p["arguments"]["jvm"] = Value::Array(list);
    }));
    assert!(refused(&|p| {
        let mut list = jvm(p);
        list.extend(
            (0..=MAX_OPENS)
                .flat_map(|_| ["--add-opens", "java.base/java.lang=ALL-UNNAMED"].map(Value::from)),
        );
        p["arguments"]["jvm"] = Value::Array(list);
    }));
    assert!(refused(&|p| p["arguments"]["jvm"] = "-cp".into()));
    // Game arguments other than Forge 1.7.10's.
    assert!(refused(&|p| {
        p["arguments"]["game"]
            .as_array_mut()
            .unwrap()
            .extend(["--tweakClass".into(), "evil.Tweaker".into()]);
    }));
    assert!(refused(
        &|p| p["arguments"]["game"][19] = "evil.Tweaker".into()
    ));
    assert!(refused(&|p| {
        p["arguments"]["game"].as_array_mut().unwrap().remove(0);
    }));
    assert!(refused(&|p| {
        let demo = p["arguments"]["game"][20].clone();
        p["arguments"]["game"].as_array_mut().unwrap().push(demo);
    }));
    // Libraries without their pins, at other paths, or in other forms.
    let library = |p: &mut Value| p["libraries"][1].clone();
    assert!(refused(&|p| {
        p["libraries"][1]["downloads"]["artifact"]
            .as_object_mut()
            .unwrap()
            .remove("sha1");
    }));
    assert!(refused(&|p| {
        p["libraries"][1]["downloads"]["artifact"]
            .as_object_mut()
            .unwrap()
            .remove("size");
    }));
    for bad in [
        json!("2800e134537db1a175eba41c430b1018eddc48f"),
        json!("2800e134537db1a175eba41c430b1018eddc48f00"),
        json!("zz00e134537db1a175eba41c430b1018eddc48f0"),
        json!(""),
        json!(7),
    ] {
        assert!(
            refused(&|p| p["libraries"][1]["downloads"]["artifact"]["sha1"] = bad.clone()),
            "{bad}"
        );
    }
    assert!(refused(&|p| {
        p["libraries"][1]["downloads"]["artifact"]["size"] = json!("137717");
    }));
    for bad in [
        "https://evil.example/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar",
        "http://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar",
        "https://repo.maven.apache.org/maven2/../../../evil.jar",
        "https://repo.maven.apache.org/maven2//etc/evil.jar",
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.exe",
        "https://repo.maven.apache.org.evil.example/maven2/org/x.jar",
        "https://repo.maven.apache.org/maven2/",
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar?x=.jar",
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl%2F3.4.3.jar",
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl#3.4.3.jar",
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl/3.4.3/lwjgl 3.4.3.jar",
        "https://repo.maven.apache.org/maven2/org\\lwjgl\\lwjgl-3.4.3.jar",
    ] {
        assert!(
            refused(&|p| p["libraries"][1]["downloads"]["artifact"]["url"] = bad.into()),
            "{bad}"
        );
    }
    assert!(refused(&|p| {
        p["libraries"][1]["downloads"]["artifact"]["path"] = "../../evil.jar".into();
    }));
    assert!(refused(&|p| {
        p["libraries"][1]["url"] = "https://evil.example/".into();
    }));
    assert!(refused(&|p| {
        p["libraries"][1]["downloads"]["classifiers"] = json!({});
    }));
    assert!(refused(&|p| {
        let mut native = library(p);
        native["name"] = "org.lwjgl:lwjgl-platform:2.9.1".into();
        native["natives"] = json!({ "linux": "natives-linux" });
        p["libraries"].as_array_mut().unwrap().push(native);
    }));
    assert!(refused(&|p| {
        p["libraries"][5]["downloads"]["artifact"] =
            p["libraries"][1]["downloads"]["artifact"].clone();
    }));
    assert!(refused(&|p| {
        p["libraries"].as_array_mut().unwrap().remove(4);
    }));
    assert!(refused(&|p| p["libraries"] = json!([])));
    assert!(refused(&|p| {
        let one = library(p);
        p["libraries"] = Value::Array(vec![one; MAX_LIBRARIES + 1]);
    }));
    // The profile of another release.
    let mut p = profile();
    p["id"] = "1.7.10-Forge10.13.4.1614-1.7.10-lwjgl3ify-3.0.42".into();
    assert!(profile_of(&p, "3.0.42").is_err());
}

fn jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut out);
    for (name, body) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body).unwrap();
    }
    zip.finish().unwrap();
    out.into_inner()
}

#[test]
fn the_profile_is_read_from_the_jar_with_bounds() {
    let body = serde_json::to_vec(&profile()).unwrap();
    let read = read(&jar(&[(PROFILE_ENTRY, &body)]), VERSION).unwrap();
    assert_eq!(read.id, "1.7.10-Forge10.13.4.1614-1.7.10-lwjgl3ify-3.1.0");
    assert!(super::read(&jar(&[("version.json", &body)]), VERSION).is_err());
    assert!(super::read(&jar(&[(PROFILE_ENTRY, b"{")]), VERSION).is_err());
    assert!(super::read(&jar(&[(PROFILE_ENTRY, b"[]")]), VERSION).is_err());
    let large = vec![b' '; MAX_PROFILE as usize + 1];
    assert!(super::read(&jar(&[(PROFILE_ENTRY, &large)]), VERSION).is_err());
    assert!(super::read(b"not a jar", VERSION).is_err());
    assert!(super::read(&jar(&[(PROFILE_ENTRY, &body)]), "3.0.0").is_err());
}

#[test]
fn the_jar_goes_to_mods_and_nowhere_else() {
    let name = format!("mods/{}", mod_file(VERSION));
    assert!(crate::loader::manifest::validate_game_file(&name).is_ok());
    assert_eq!(
        jar_url(VERSION),
        "https://nexus.gtnewhorizons.com/repository/public/com/github/GTNewHorizons/lwjgl3ify/3.1.0/lwjgl3ify-3.1.0.jar"
    );
    for bad in [
        "mods/other.jar",
        "mods/lwjgl3ify-3.1.0.zip",
        "mods/1.7.10/lwjgl3ify-3.1.0.jar",
        "mods/../lwjgl3ify-3.1.0.jar",
        "saves/lwjgl3ify-3.1.0.jar",
        "lwjgl3ify-3.1.0.jar",
    ] {
        assert!(
            crate::loader::manifest::validate_game_file(bad).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn the_pinned_mods_it_needs_are_read_whole() {
    let list = companions();
    let families: Vec<&str> = list.iter().map(|c| c.family).collect();
    assert_eq!(families, ["unimixins", "gtnhlib"]);
    for companion in list {
        assert!(companion.url.starts_with(&format!("{MAVEN}/")));
        assert_eq!(companion.url, format!("{MAVEN}/{}", companion.path));
        assert!(companion.path.ends_with(&format!("/{}", companion.file)));
        let name = format!("mods/{}", companion.file);
        assert!(crate::loader::manifest::validate_game_file(&name).is_ok());
    }
}

#[test]
fn a_pinned_mod_in_another_shape_is_left_out() {
    let good = json!({
        "family": "gtnhlib",
        "url": format!("{MAVEN}/com/github/GTNewHorizons/GTNHLib/0.12.4/GTNHLib-0.12.4.jar"),
        "size": 1453079,
        "sha1": "8b95f788833f73b3b45f3aa84ca5a89d3ff1140a",
        "sha256": "806c7c4e207bd7113cfa3302080be3b3ef4b2971addbc1de0579bf1fa15dc1d9",
    });
    let one = |m: Value| companions_of(&json!({ "mods": [m] }).to_string()).len();
    assert_eq!(one(good.clone()), 1);
    let with = |key: &str, value: Value| {
        let mut m = good.clone();
        m[key] = value;
        m
    };
    for bad in [
        with("family", json!("unimixins")),
        with("family", json!("forge")),
        with("family", json!(null)),
        with("url", json!("https://example.com/GTNHLib-0.12.4.jar")),
        with("url", json!(format!("{MAVEN}GTNHLib-0.12.4.jar"))),
        with(
            "url",
            json!(format!("{MAVEN}/../GTNHLib/0.12.4/GTNHLib-0.12.4.jar")),
        ),
        with(
            "url",
            json!(format!("{MAVEN}/GTNHLib/0.12.4/GTNHLib-0.12.4.zip")),
        ),
        with(
            "url",
            json!(format!("{MAVEN}/GTNHLib/0.12.4/GTNHLib 0.12.4.jar")),
        ),
        with(
            "url",
            json!(format!("{MAVEN}/GTNHLib/0.12.4/GTNHLib-0.12.4.jar?x=1")),
        ),
        with(
            "url",
            json!(format!("{MAVEN}/GTNHLib/0.12.4/GTNHLib-<script>.jar")),
        ),
        with(
            "url",
            json!(format!("{MAVEN}/GTNHLib/{}/GTNHLib.jar", "a".repeat(300))),
        ),
        with(
            "url",
            json!(format!("{MAVEN}/x/gtnhlib{}.jar", "a".repeat(130))),
        ),
        with("url", json!(format!("{MAVEN}/x/Other-1.0.jar"))),
        with("sha1", json!("8B95F788833F73B3B45F3AA84CA5A89D3FF1140A")),
        with("sha1", json!("8b95f788")),
        with(
            "sha256",
            json!("zz6c7c4e207bd7113cfa3302080be3b3ef4b2971addbc1de0579bf1fa15dc1d9"),
        ),
        with("size", json!(0)),
        with("size", json!(-1)),
        with("size", json!(64 * 1024 * 1024 + 1)),
        with("size", json!("1453079")),
    ] {
        assert_eq!(one(bad.clone()), 0, "{bad}");
    }
    // Junk, and one pinned file of each mod.
    assert!(companions_of("not json").is_empty());
    assert!(companions_of("{\"mods\": 3}").is_empty());
    let many = json!({ "mods": vec![good; 40] }).to_string();
    assert_eq!(companions_of(&many).len(), 1);
}

#[test]
fn a_mod_s_family_is_read_from_its_name() {
    for (name, family) in [
        ("unimixins-0.3.1.jar", Some("unimixins")),
        ("+unimixins-all-1.7.10-0.1.17.jar", Some("unimixins")),
        ("UniMixins-1.7.10.jar", Some("unimixins")),
        ("gtnhmixins-2.1.13.jar", Some("unimixins")),
        ("spongemixins-1.5.0.jar", Some("unimixins")),
        ("GTNHLib-0.12.4.jar", Some("gtnhlib")),
        ("gtnhlib-0.6.0.jar", Some("gtnhlib")),
        ("GTNHLib-0.12.4.jar.disabled", None),
        ("unimixins-0.3.1.zip", None),
        ("lwjgl3ify-3.1.0.jar", None),
        ("mixinbooter-9.1.jar", None),
        ("my-unimixins-0.3.1.jar", None),
    ] {
        assert_eq!(family_of(name), family, "{name}");
    }
}

#[test]
fn the_libraries_gtnh_lib_asks_for_are_pinned_under_the_loader_s_names() {
    let libraries = loader_libraries();
    let files: Vec<&str> = libraries.iter().map(|l| l.file.as_str()).collect();
    assert_eq!(
        files,
        [
            "it.unimi.dsi-fastutil-8.5.18.jar",
            "org.joml-joml-1.10.8.jar",
            "com.mojang-brigadier-1.0.18.jar",
            "xyz.wagyourtail.jvmdowngrader-jvmdowngrader-java-api-1.3.5-downgraded-17.jar",
        ]
    );
    for library in loader_libraries() {
        assert!(library.url.ends_with(&format!("/{}", library.path)));
        let name = format!("{LIBRARY_FOLDER}/{}", library.file);
        assert!(
            crate::loader::manifest::validate_game_file(&name).is_ok(),
            "{name}"
        );
    }
    for bad in [
        "falsepattern/fplib_deploader.jar",
        "falsepattern/other-1.0.jar",
        "falsepattern/it.unimi.dsi-fastutil-8.5.18.jar.sha256",
        "falsepattern/../mods/it.unimi.dsi-fastutil-8.5.18.jar",
        "falsepattern/x/it.unimi.dsi-fastutil-8.5.18.jar",
        "mods/it.unimi.dsi-fastutil-8.5.18.jar",
    ] {
        assert!(
            crate::loader::manifest::validate_game_file(bad).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_pinned_library_in_another_shape_is_left_out() {
    let good = json!({
        "name": "org.joml:joml:1.10.8",
        "url": "https://repo.maven.apache.org/maven2/org/joml/joml/1.10.8/joml-1.10.8.jar",
        "size": 778846,
        "sha1": "fc0a71dad90a2cf41d82a76156a0e700af8e4f8d",
        "sha256": "bf19510145178df82cd3bd37edd514c13f411531ec5545299fd3abcbc98fe7c2",
    });
    let one = |m: Value| loader_libraries_of(&json!({ "libraries": [m] }).to_string()).len();
    assert_eq!(one(good.clone()), 1);
    let with = |key: &str, value: Value| {
        let mut m = good.clone();
        m[key] = value;
        m
    };
    for bad in [
        // The URL must be the coordinate's own file on a named Maven.
        with(
            "url",
            json!("https://maven.wagyourtail.xyz/releases/org/joml/joml/1.10.8/joml-1.10.8.jar"),
        ),
        with(
            "url",
            json!("http://repo.maven.apache.org/maven2/org/joml/joml/1.10.8/joml-1.10.8.jar"),
        ),
        with(
            "url",
            json!("https://repo.maven.apache.org/maven2/org/joml/joml/1.10.7/joml-1.10.8.jar"),
        ),
        with(
            "url",
            json!("https://repo.maven.apache.org/maven2/org/joml/joml/1.10.8/joml-1.10.8.jar?x"),
        ),
        with("name", json!("org.joml:joml")),
        with("name", json!("org.joml:joml:1.10.8:a:b")),
        with("name", json!("org.joml:../joml:1.10.8")),
        with("name", json!("org.joml:joml:1.10.8/x")),
        with("name", json!(".org:joml:1.10.8")),
        with("name", json!(7)),
        with("sha1", json!("FC0A71DAD90A2CF41D82A76156A0E700AF8E4F8D")),
        with("sha256", json!("bf19")),
        with("size", json!(0)),
        with("size", json!(64 * 1024 * 1024 + 1)),
    ] {
        assert_eq!(one(bad.clone()), 0, "{bad}");
    }
    assert!(loader_libraries_of("[]").is_empty());
    let twice = json!({ "libraries": [good.clone(), good] }).to_string();
    assert_eq!(loader_libraries_of(&twice).len(), 1);
}

#[test]
fn signed_lwjgl3ify_mods_validates_whole_list() {
    let good: Value = serde_json::from_str(COMPANIONS).unwrap();
    let (mods, libs) = signed_list_of(&good).expect("built-in lwjgl3ify-mods.json");
    assert_eq!(mods.len(), 2);
    assert!(!libs.is_empty());
    let mut bad = good.clone();
    bad["mods"][0]["url"] = "https://evil.example/unimixins.jar".into();
    assert!(signed_list_of(&bad).is_none());
    let mut bad = good.clone();
    bad["libraries"][0]["url"] = "https://evil.example/fastutil.jar".into();
    assert!(signed_list_of(&bad).is_none());
    let mut bad = good;
    bad["extra"] = 1.into();
    assert!(signed_list_of(&bad).is_none());
}
