use super::*;

fn line(sum: char, size: u64, name: &str) -> String {
    format!("{} {size} {name}\n", sum.to_string().repeat(64))
}

fn table(release: &str) -> String {
    let mut text = format!("# pinned\nrelease {release}\n");
    for (i, name) in NAMES.iter().enumerate() {
        text.push_str(&line(char::from(b'a' + i as u8), 10 + i as u64, name));
    }
    text
}

#[test]
fn the_built_in_release_is_complete() {
    let pinned = pinned().expect("data/compat-mesa.txt holds every file with its sum");
    assert!(release_ok(&pinned.release));
    assert_eq!(pinned.files.len(), NAMES.len());
}

#[test]
fn a_table_is_taken_only_whole_and_plain() {
    let good = parse(&table("26.3.0-1")).unwrap();
    assert_eq!(good.release, "26.3.0-1");
    assert_eq!(good.files[0].sha256, "a".repeat(64));
    // A name missing, twice, unknown; a placeholder sum, a zero or huge size; junk.
    let missing = table("26.3.0-1").replace(&line('a', 10, NAMES[0]), "");
    let twice = table("26.3.0-1") + &line('f', 9, NAMES[1]);
    let unknown = table("26.3.0-1").replace(NAMES[0], "../opengl32.dll");
    let zero_sum = table("26.3.0-1").replace(&"a".repeat(64), &"0".repeat(64));
    let upper = table("26.3.0-1").replace(&"a".repeat(64), &"A".repeat(64));
    let empty = table("26.3.0-1").replace(" 10 ", " 0 ");
    let huge = table("26.3.0-1").replace(" 10 ", " 999999999999 ");
    let extra = table("26.3.0-1").replace(" 10 ", " 10 x ");
    for bad in [
        missing,
        twice,
        unknown,
        zero_sum,
        upper,
        empty,
        huge,
        extra,
        table("26.3.0"),
        table("../1.2.3-1"),
        table("26.3.0-1") + "release 26.3.0-2\n",
        table("26.3.0-1").replace("release 26.3.0-1\n", ""),
        "\u{0}\u{1}junk".to_owned(),
        String::new(),
    ] {
        assert!(parse(&bad).is_none(), "{bad}");
    }
}

#[test]
fn the_java_decides_the_processor_and_the_driver_the_file() {
    let pinned = parse(&table("26.3.0-1")).unwrap();
    let want = wanted(&pinned, TargetArch::Aarch64, Driver::Fast).unwrap();
    assert_eq!(want.file.name, "d3d12-arm64-opengl32.dll");
    assert_eq!(
        want.url,
        "https://upd.lapi.sh/compat-mesa/26.3.0-1/d3d12-arm64-opengl32.dll"
    );
    assert_eq!(
        want.managed,
        "shared/compat-mesa/26.3.0-1/arm64/d3d12/opengl32.dll"
    );
    let want = wanted(&pinned, TargetArch::X64, Driver::Software).unwrap();
    assert_eq!(want.file.name, "llvmpipe-x64-opengl32.dll");
    assert!(want.managed.ends_with("/x64/llvmpipe/opengl32.dll"));
    // Our update server only, never the mirror.
    assert!(SourcePolicy::SkinsMod.check(&want.url).is_ok());
}

#[test]
fn only_the_pinned_bytes_pass() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("opengl32.dll");
    std::fs::write(&path, b"mesa").unwrap();
    let file = File {
        name: NAMES[0].to_owned(),
        sha256: hex::encode(Sha256Hasher::digest(b"mesa")),
        size: 4,
    };
    assert!(verified(&path, &file));
    std::fs::write(&path, b"masa").unwrap();
    assert!(!verified(&path, &file));
    std::fs::write(&path, b"mesa!").unwrap();
    assert!(!verified(&path, &file));
    assert!(!verified(&temp.path().join("none.dll"), &file));
    #[cfg(unix)]
    {
        let real = temp.path().join("real.dll");
        std::fs::write(&real, b"mesa").unwrap();
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        assert!(!verified(&path, &file), "a link is never taken");
    }
}

#[tokio::test]
async fn a_file_is_taken_without_a_download_when_it_is_in_place() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
    let want = Want {
        file: File {
            name: NAMES[1].to_owned(),
            sha256: hex::encode(Sha256Hasher::digest(b"gl")),
            size: 2,
        },
        url: format!("{BASE}26.3.0-1/{}", NAMES[1]),
        managed: format!("{MANAGED_DIR}/26.3.0-1/x64/llvmpipe/opengl32.dll"),
    };
    let cancel = CancelToken::new();
    // Missing and no way to download: nothing, and the game starts as it would.
    assert!(have(&root, None, &want, &cancel).await.is_none());
    let path = resolve_managed_path(&root, &want.managed).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"gl").unwrap();
    assert_eq!(have(&root, None, &want, &cancel).await, Some(path.clone()));
    std::fs::write(&path, b"GL").unwrap();
    assert!(have(&root, None, &want, &cancel).await.is_none());
}

#[test]
fn the_agent_jar_is_written_once_and_kept() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
    let path = agent_jar(&root).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), AGENT_JAR);
    assert!(path.starts_with(root.path()));
    std::fs::write(&path, b"changed").unwrap();
    assert_eq!(agent_jar(&root).unwrap(), path);
    assert_eq!(std::fs::read(&path).unwrap(), AGENT_JAR);
}

#[test]
fn the_agent_prints_the_words_the_launcher_reads() {
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/Agent.java");
    assert!(source.contains(&format!("\"{AGENT_LOADED}\"")));
    assert!(source.contains(&format!("\"{AGENT_FAILED}: \"")));
}

/// A signed jar from before a part of the agent was added must not take the built-in
/// one's place: every part that `Agent.java` starts is one the launcher asks for.
#[test]
fn a_signed_agent_holds_every_part_the_built_in_one_starts() {
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/Agent.java");
    let mut parts = 0;
    for line in source.lines().map(str::trim) {
        let Some((part, _)) = line
            .split_once(".install(")
            .or_else(|| line.split_once(".turnOff("))
        else {
            continue;
        };
        parts += 1;
        let class = format!("to/fenek/compat/{part}.class");
        assert!(AGENT_CLASSES.contains(&class.as_str()), "{class}");
    }
    assert!(parts >= 14, "{parts}");
}

#[test]
fn the_closed_servers_go_through_the_agent() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
    let file = temp.path().join("runs").join("r 1").join("closed-servers");
    let option = closed_servers_option(&root, &file).unwrap();
    let jar = agent_jar(&root).unwrap();
    assert_eq!(
        option,
        format!("-javaagent:{}=servers={}", jar.display(), file.display())
    );
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/ClosedServers.java");
    assert!(source.contains("\"[launcher-compat] closed servers: ours\""));
    assert!(source.contains("OPTION = \"servers=\";"));
}

#[test]
fn what_a_phones_game_gets_goes_through_the_agent() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
    let jar = agent_jar(&root).unwrap();
    assert_eq!(
        spawn_chunks_option(&root, 0, false).unwrap(),
        format!("-javaagent:{}=spawn=0", jar.display())
    );
    assert_eq!(
        spawn_chunks_option(&root, 1, true).unwrap(),
        format!("-javaagent:{}=spawn=1,keep-rule", jar.display())
    );
    // The game's own 2, or anything past it, needs no agent.
    assert_eq!(spawn_chunks_option(&root, 2, false), None);
    assert_eq!(spawn_chunks_option(&root, 9, false), None);
    assert_eq!(
        catch_up_option(&root, 100).unwrap(),
        format!("-javaagent:{}=ticks=100,say", jar.display())
    );
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/CatchUp.java");
    assert!(source.contains("OPTION = \"ticks=\";"));
    assert!(source.contains("MAX_MS = 500;"));
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/SpawnChunks.java");
    assert!(source.contains("OPTION = \"spawn=\";"));
    assert!(source.contains("RULE = \"spawnChunkRadius\";"));
    assert!(source.contains("KEEP_RULE = \",keep-rule\";"));
    assert_eq!(
        flywheel_option(&root).unwrap(),
        format!("-javaagent:{}=flywheel", jar.display())
    );
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/FlywheelLevel.java");
    assert!(source.contains("OPTION = \"flywheel\";"));
}

#[test]
fn a_game_with_glfw_keeps_low_file_numbers_for_its_window_on_linux() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
    let library = |name: &str| crate::install::plan::PlannedArtifact {
        role: crate::storage::models::ArtifactRole::Library,
        path: "shared/libraries/a/artifact.jar".to_owned(),
        url: "https://libraries.minecraft.net/x.jar".to_owned(),
        sha1: crate::storage::paths::Sha1::parse(&"0".repeat(40)).unwrap(),
        size: 1,
        provenance: Some(name.to_owned()),
    };
    // LWJGL 2 and SDL have no GLFW.
    for name in ["org.lwjgl.lwjgl:lwjgl:2.9.4", "org.lwjgl:lwjgl-sdl:3.4.1"] {
        assert_eq!(low_files_option(&root, &[library(name)]), None);
    }
    let option = low_files_option(
        &root,
        &[
            library("org.lwjgl:lwjgl:3.3.1"),
            library("org.lwjgl:lwjgl-glfw:3.3.1"),
        ],
    );
    if cfg!(target_os = "linux") {
        let jar = agent_jar(&root).unwrap();
        assert_eq!(
            option.unwrap(),
            format!("-javaagent:{}=low-files", jar.display())
        );
    } else {
        assert_eq!(option, None);
    }
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/LowFiles.java");
    assert!(source.contains("OPTION = \"low-files\";"));
}

#[test]
fn an_old_game_on_a_mac_makes_its_window_calls_on_the_main_thread() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
    let library = |name: &str| crate::install::plan::PlannedArtifact {
        role: crate::storage::models::ArtifactRole::Library,
        path: "shared/libraries/a/artifact.jar".to_owned(),
        url: "https://libraries.minecraft.net/x.jar".to_owned(),
        sha1: crate::storage::paths::Sha1::parse(&"0".repeat(40)).unwrap(),
        size: 1,
        provenance: Some(name.to_owned()),
    };
    assert_eq!(
        main_thread_option(&root, &[library("org.lwjgl:lwjgl:3.3.1")], [].iter()),
        None
    );
    let option = main_thread_option(
        &root,
        &[library("org.lwjgl.lwjgl:lwjgl:2.9.2-nightly-20140822")],
        ["-Xmx2G".to_owned()].iter(),
    );
    // A player's own argument already has the game on the main thread.
    assert_eq!(
        main_thread_option(
            &root,
            &[library("org.lwjgl.lwjgl:lwjgl:2.9.2-nightly-20140822")],
            ["-XstartOnFirstThread".to_owned()].iter(),
        ),
        None
    );
    if cfg!(target_os = "macos") {
        let jar = agent_jar(&root).unwrap();
        assert_eq!(
            option.unwrap(),
            format!("-javaagent:{}=main-thread", jar.display())
        );
    } else {
        assert_eq!(option, None);
    }
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/MainThread.java");
    assert!(source.contains("OPTION = \"main-thread\";"));
}

#[test]
fn the_low_write_check_goes_through_the_agent_only_in_the_windows_sandbox() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
    let off = crate::sandbox::Record::default();
    let on = crate::sandbox::Record {
        on: true,
        offline: false,
    };
    assert_eq!(low_writes_option(&root, off), None);
    if cfg!(windows) {
        let jar = agent_jar(&root).unwrap();
        assert_eq!(
            low_writes_option(&root, on),
            Some(format!("-javaagent:{}=low", jar.display()))
        );
    } else {
        // Linux and macOS close the game in without lowering it.
        assert_eq!(low_writes_option(&root, on), None);
    }
    // The agent acts only where the sandbox's low stage sets its variable.
    let source = include_str!("../../../java/compat-agent/src/to/fenek/compat/LowWrites.java");
    assert!(source.contains("OPTION = \"low\";"));
    assert!(source.contains(&format!(
        "VARIABLE = \"{}\";",
        game_sandbox::accounts::LOW_GAME_VARIABLE
    )));
    let stage = include_str!("../../../crates/game-sandbox/src/windows.rs");
    assert!(stage.contains("std::env::set_var(LOW_GAME_VARIABLE, \"1\");"));
}

#[test]
fn paths_with_separators_are_not_passed() {
    assert_eq!(agent_text(Path::new("/a b/c.dll")), Some("/a b/c.dll"));
    assert_eq!(agent_text(Path::new("/a|b/c.dll")), None);
    assert_eq!(agent_text(Path::new("/a=b/c.dll")), None);
}

#[test]
fn linux_takes_zink_only_with_a_vulkan_driver() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().join("data")).unwrap();
    let icd = temp.path().join("icd.d");
    std::fs::create_dir_all(&icd).unwrap();
    assert!(!linux_vulkan(&[&icd, Path::new("/nonexistent/x")]));
    std::fs::write(icd.join("lvp_icd.x86_64.json"), "{}").unwrap();
    assert!(
        !linux_vulkan(&[&icd]),
        "Mesa's own software Vulkan is not one"
    );
    std::fs::write(icd.join("radeon_icd.x86_64.json"), "{}").unwrap();
    assert!(linux_vulkan(&[&icd]));

    let zink = prepare_linux(&root, Driver::Fast, true);
    assert_eq!(zink.words, "compat zink");
    assert!(zink.jvm.is_empty());
    assert!(
        zink.env
            .contains(&("MESA_LOADER_DRIVER_OVERRIDE", "zink".to_owned()))
    );
    assert!(
        zink.env
            .contains(&("__GLX_VENDOR_LIBRARY_NAME", "mesa".to_owned()))
    );
    let cache = zink
        .env
        .iter()
        .find(|(k, _)| *k == "MESA_SHADER_CACHE_DIR")
        .unwrap();
    assert!(Path::new(&cache.1).starts_with(root.path()));
    for soft in [
        prepare_linux(&root, Driver::Fast, false),
        prepare_linux(&root, Driver::Software, true),
    ] {
        assert_eq!(soft.words, "compat llvmpipe");
        assert!(
            soft.env
                .contains(&("LIBGL_ALWAYS_SOFTWARE", "1".to_owned()))
        );
        assert!(
            soft.env
                .contains(&("GALLIUM_DRIVER", "llvmpipe".to_owned()))
        );
    }
}

#[test]
fn only_the_fast_driver_falls_back_and_only_for_graphics() {
    let on = Record::turned_on();
    assert!(falls_back(&on, true));
    assert!(!falls_back(&on, false));
    let soft = Record {
        driver: Driver::Software,
        ..on
    };
    assert!(!falls_back(&soft, true));
    assert!(!falls_back(&Record::default(), true));
}

#[test]
fn an_installation_writes_nothing_while_off() {
    assert_eq!(serde_json::to_string(&Record::default()).unwrap(), "{}");
    assert!(Record::default().is_off());
    let on = Record {
        on: true,
        driver: Driver::Software,
        by: By::Check,
        chosen: false,
    };
    let text = serde_json::to_string(&on).unwrap();
    assert_eq!(text, r#"{"on":true,"driver":"software","by":"check"}"#);
    assert_eq!(
        serde_json::to_string(&Record::turned_off()).unwrap(),
        r#"{"chosen":true}"#
    );
    assert_eq!(serde_json::from_str::<Record>(&text).unwrap(), on);
    assert!(serde_json::from_str::<Record>(r#"{"on":true,"driver":"zink"}"#).is_err());
}

#[test]
fn the_licenses_go_beside_the_files() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("LICENSES.txt");
    write_licenses(&path, LICENSES).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for part in ["Mesa 3D", "LLVM Exceptions", "DirectX-Headers", "NCSA"] {
        assert!(text.contains(part), "{part}");
    }
    write_licenses(&path, LICENSES).unwrap();
}
