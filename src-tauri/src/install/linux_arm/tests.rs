use serde_json::json;

use super::*;

fn built_in() -> Value {
    serde_json::from_str(BUILT_IN).unwrap()
}

#[test]
fn the_built_in_list_reads_and_covers_every_lwjgl_3_release() {
    let list = parse(&built_in()).expect("the built-in list reads");
    for release in ["3.3.1", "3.3.2", "3.3.3", "3.4.1", "3.4.3-mojang"] {
        let stand_ins = list
            .natives(&format!("org.lwjgl:lwjgl:{release}:natives-linux"))
            .unwrap_or_else(|| panic!("{release}"));
        assert_eq!(stand_ins.len(), 1);
        let (name, jar) = stand_ins[0];
        assert!(name.ends_with(":natives-linux-arm64"), "{name}");
        assert!(jar.download.url.starts_with(MAVEN), "{}", jar.download.url);
        assert!(
            !name.contains("mojang"),
            "Mojang's builds take LWJGL's own release"
        );
    }
    let (name, jar) = list.library("org.lwjgl:lwjgl-glfw:3.2.2").unwrap();
    assert_eq!(name, "org.lwjgl:lwjgl-glfw:3.3.3");
    assert_eq!(
        jar.download.url,
        "https://repo.maven.apache.org/maven2/org/lwjgl/lwjgl-glfw/3.3.3/lwjgl-glfw-3.3.3.jar"
    );
    assert_eq!(
        list.natives("com.mojang:jtracy:1.0.29:natives-linux"),
        Some(Vec::new())
    );
    // LWJGL 2: our own build from the update server, unpacked into the natives folder.
    for release in ["2.9.0", "2.9.1", "2.9.4-nightly-20150209"] {
        let stand_ins = list
            .natives(&format!("org.lwjgl.lwjgl:lwjgl-platform:{release}"))
            .unwrap_or_else(|| panic!("{release}"));
        assert_eq!(stand_ins.len(), 1);
        let (name, jar) = stand_ins[0];
        assert!(unpacked(name), "{name}");
        assert!(
            jar.download.url.starts_with(OWN_URL),
            "{}",
            jar.download.url
        );
    }
    assert_eq!(
        list.natives("net.java.jinput:jinput-platform:2.0.5"),
        Some(Vec::new())
    );
}

#[test]
fn our_build_comes_from_the_update_server_only() {
    let file = json!({"size": 10, "sha1": "a".repeat(40), "sha256": "b".repeat(64)});
    let name = "to.fenek:lwjgl2-natives:2.9.4-1:natives-linux-arm64";
    let ok = json!({
        "files": {name: file},
        "natives": {"org.lwjgl.lwjgl:lwjgl-platform:2.9.4": [name]},
        "libraries": {},
    });
    let list = parse(&ok).expect("our build reads");
    let (_, jar) = list
        .natives("org.lwjgl.lwjgl:lwjgl-platform:2.9.4")
        .unwrap()[0];
    assert_eq!(
        jar.download.url,
        "https://upd.lapi.sh/linux-arm/2.9.4-1/lwjgl2-natives-linux-arm64.jar"
    );
    for other in [
        "to.fenek:lwjgl2-natives:2.9.4:natives-linux-arm64",
        "to.fenek:lwjgl2-natives:2.9.4-1:natives-linux",
        "to.fenek:lwjgl2-natives:2.9.4-1a:natives-linux-arm64",
        "to.fenek:lwjgl2-natives:2.9.4-1",
        "to.fenek:other:2.9.4-1:natives-linux-arm64",
        "com.example:lwjgl2-natives:2.9.4-1:natives-linux-arm64",
    ] {
        let mut bad = ok.clone();
        bad["files"] = json!({other: file});
        bad["natives"] = json!({"org.lwjgl.lwjgl:lwjgl-platform:2.9.4": [other]});
        assert!(parse(&bad).is_none(), "{other}");
    }
}

#[test]
fn junk_refuses_the_whole_list() {
    let file = json!({"size": 10, "sha1": "a".repeat(40), "sha256": "b".repeat(64)});
    let ok = json!({
        "_comment": ["x"],
        "files": {"org.lwjgl:lwjgl:3.3.3": file, "org.lwjgl:lwjgl:3.3.3:natives-linux-arm64": file},
        "natives": {"org.lwjgl:lwjgl:3.2.2": ["org.lwjgl:lwjgl:3.3.3:natives-linux-arm64"]},
        "libraries": {"org.lwjgl:lwjgl:3.2.2": "org.lwjgl:lwjgl:3.3.3"},
    });
    assert!(parse(&ok).is_some());
    let changed = |pointer: &str, value: Value| {
        let mut data = ok.clone();
        *data.pointer_mut(pointer).unwrap() = value;
        data
    };
    let mut foreign = ok.clone();
    foreign["files"]["com.example:evil:1"] = file.clone();
    let mut traversal = ok.clone();
    traversal["files"]["org.lwjgl:..:1"] = file.clone();
    let mut extra = ok.clone();
    extra["urls"] = json!({});
    let mut field = ok.clone();
    field["files"]["org.lwjgl:lwjgl:3.3.3"]["url"] = json!("https://example.com/x.jar");
    let mut renamed = ok.clone();
    renamed["libraries"]["com.mojang:text2speech:1"] = json!("org.lwjgl:lwjgl:3.3.3");
    for bad in [
        foreign,
        traversal,
        extra,
        field,
        renamed,
        changed("/files", json!({})),
        changed("/files/org.lwjgl:lwjgl:3.3.3/size", json!(0)),
        changed(
            "/files/org.lwjgl:lwjgl:3.3.3/size",
            json!(MAX_FILE_BYTES + 1),
        ),
        changed("/files/org.lwjgl:lwjgl:3.3.3/sha1", json!("0".repeat(40))),
        changed("/files/org.lwjgl:lwjgl:3.3.3/sha256", json!("B".repeat(64))),
        changed(
            "/natives/org.lwjgl:lwjgl:3.2.2",
            json!(["org.lwjgl:lwjgl:9:x"]),
        ),
        changed(
            "/natives/org.lwjgl:lwjgl:3.2.2",
            json!(["org.lwjgl:lwjgl:3.3.3", "org.lwjgl:lwjgl:3.3.3"]),
        ),
        changed(
            "/natives/org.lwjgl:lwjgl:3.2.2",
            json!("org.lwjgl:lwjgl:3.3.3"),
        ),
        changed(
            "/libraries/org.lwjgl:lwjgl:3.2.2",
            json!(["org.lwjgl:lwjgl:3.3.3"]),
        ),
        changed(
            "/libraries/org.lwjgl:lwjgl:3.2.2",
            json!("org.lwjgl:lwjgl:9"),
        ),
        json!([]),
    ] {
        assert!(parse(&bad).is_none(), "{bad}");
    }
}

#[test]
fn it_applies_to_linux_on_arm_only() {
    let at = |os, arch| RuleContext::with_default_features(os, arch, None);
    assert!(applies(&at(MetaOs::Linux, "arm64")));
    assert!(!applies(&at(MetaOs::Linux, "x86_64")));
    assert!(!applies(&at(MetaOs::Osx, "arm64")));
    assert!(!applies(&at(MetaOs::Windows, "arm64")));
}
