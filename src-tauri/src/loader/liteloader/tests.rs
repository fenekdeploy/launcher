use super::*;

#[test]
fn the_pinned_list_is_complete_and_https_only() {
    let list = list();
    assert_eq!(list.main_class, "net.minecraft.launchwrapper.Launch");
    assert_eq!(
        list.tweak_class,
        "com.mumfrey.liteloader.launch.LiteLoaderTweaker"
    );
    assert_eq!(game_versions().len(), 16);
    let mut seen = std::collections::BTreeSet::new();
    let all = builds();
    for build in &all {
        assert!(valid_version(&build.game) && valid_version(&build.version));
        assert!(
            seen.insert((&build.game, &build.version)),
            "{}",
            build.version
        );
        assert!(build.version.starts_with(&build.game), "{}", build.version);
        assert_eq!(build.snapshot, build.version.ends_with("-SNAPSHOT"));
        let host = if build.snapshot {
            "https://repo.mumfrey.com/content/repositories/snapshots/com/mumfrey/liteloader/"
        } else {
            "https://dl.liteloader.com/versions/com/mumfrey/liteloader/"
        };
        assert!(build.url.starts_with(host), "{}", build.url);
        assert_eq!(build.sha1.len(), 40);
        assert_eq!(build.sha256.len(), 64);
        assert!(build.size > 0);
        for name in &build.libraries {
            assert!(list.libraries.contains_key(name), "{name}");
        }
    }
    for (name, library) in &list.libraries {
        Coordinate::parse(name).unwrap();
        assert!(library.url.starts_with("https://"), "{name}");
        assert_eq!(library.sha256.len(), 64);
        Sha1::parse(&library.sha1).unwrap();
    }
    // Every listed URL is one the launcher may fetch.
    for url in all
        .iter()
        .map(|b| b.url.as_str())
        .chain(list.libraries.values().map(|l| l.url.as_str()))
    {
        crate::net::SourcePolicy::for_artifact(url).unwrap();
    }
}

#[test]
fn the_1_8_9_build_is_the_one_versions_json_names() {
    // Build 11 of 1.8.9-SNAPSHOT appeared in 2026 in a repository frozen since
    // 2017; the pinned one is build 10, whose md5 versions.json gives.
    let build = build("1.8.9", "1.8.9-SNAPSHOT").unwrap();
    assert!(
        build
            .url
            .ends_with("liteloader-1.8.9-20160414.153538-10-release.jar")
    );
    assert_eq!(
        build.sha256,
        "63a5ee3e0bb633176458bcc7ba014df9f72ea185c86a23dfb81723ad29cc4b03"
    );
}

#[test]
fn a_release_is_recommended_over_a_snapshot() {
    let versions = loader_versions("1.10.2").unwrap();
    assert_eq!(versions[0].id, "1.10.2");
    assert!(versions[0].stable && versions[0].recommended);
    assert_eq!(versions[1].id, "1.10.2-SNAPSHOT");
    assert!(!versions[1].stable && !versions[1].recommended);

    let only_snapshot = loader_versions("1.12.2").unwrap();
    assert_eq!(only_snapshot.len(), 1);
    assert!(only_snapshot[0].stable && only_snapshot[0].recommended);

    assert!(loader_versions("1.13.2").unwrap().is_empty());
    assert!(loader_versions("../x").is_err());
}

#[test]
fn a_build_resolves_to_launchwrapper_with_the_tweaker() {
    let manifest = resolve("1.12.2", "1.12.2-SNAPSHOT").unwrap();
    assert_eq!(manifest.kind, LoaderKind::LiteLoader);
    assert_eq!(manifest.profile_id, "1.12.2-LiteLoader1.12.2");
    assert_eq!(manifest.main_class, "net.minecraft.launchwrapper.Launch");
    assert_eq!(
        manifest.game_arguments,
        vec![
            serde_json::json!("--tweakClass"),
            serde_json::json!("com.mumfrey.liteloader.launch.LiteLoaderTweaker")
        ]
    );
    let names: Vec<&str> = manifest.libraries.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "com.mumfrey:liteloader:1.12.2-SNAPSHOT",
            "net.minecraft:launchwrapper:1.12",
            "org.ow2.asm:asm-all:5.2"
        ]
    );
    let jar = &manifest.libraries[0];
    // The timestamped snapshot file is kept under the plain Maven path.
    assert_eq!(
        jar.path,
        "com/mumfrey/liteloader/1.12.2-SNAPSHOT/liteloader-1.12.2-SNAPSHOT.jar"
    );
    assert!(
        jar.url
            .ends_with("liteloader-1.12.2-20171128.144431-4-release.jar")
    );
    assert!(
        manifest
            .libraries
            .iter()
            .all(|l| l.sha1.is_some() && l.size.is_some())
    );
    assert_eq!(
        manifest.libraries[2].url,
        "https://repo.maven.apache.org/maven2/org/ow2/asm/asm-all/5.2/asm-all-5.2.jar"
    );
}

#[test]
fn an_unknown_build_or_game_is_refused() {
    assert!(resolve("1.12.2", "1.12.2").is_err());
    assert!(resolve("1.13", "1.13-SNAPSHOT").is_err());
    assert!(resolve("1.7.10", "1.12.2-SNAPSHOT").is_err());
    assert!(has_game("1.5.2") && has_game("1.12.2") && !has_game("1.13.2"));
}

#[test]
fn forge_takes_liteloader_from_1_7_10_on() {
    let version = |game: &str| with_forge(game).map(|b| b.version);
    assert_eq!(version("1.12.2").as_deref(), Some("1.12.2-SNAPSHOT"));
    assert_eq!(version("1.10.2").as_deref(), Some("1.10.2"));
    assert_eq!(version("1.7.10").as_deref(), Some("1.7.10_04"));
    for game in ["1.7.2", "1.6.4", "1.5.2", "1.13.2", "26.1", "", "1.x"] {
        assert_eq!(version(game), None, "{game}");
    }
}

#[test]
fn only_the_launchers_own_liteloader_jars_are_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join("mods");
    std::fs::create_dir_all(mods.join("liteloader-1.10.2-fenek.jar")).unwrap();
    for name in [
        "liteloader-1.12.2-SNAPSHOT-fenek.jar",
        "liteloader-1.7.10_04-fenek.jar.disabled",
        "liteloader-custom.jar",
        "VoxelMap.litemod",
    ] {
        std::fs::write(mods.join(name), b"x").unwrap();
    }
    let wanted = build("1.7.10", "1.7.10_04").unwrap();
    place(&mods, Some((&wanted, b"jar"))).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&mods)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "VoxelMap.litemod",
            "liteloader-1.10.2-fenek.jar",
            "liteloader-1.7.10_04-fenek.jar",
            "liteloader-custom.jar"
        ]
    );
    assert_eq!(
        std::fs::read(mods.join("liteloader-1.7.10_04-fenek.jar")).unwrap(),
        b"jar"
    );

    place(&mods, None).unwrap();
    assert!(!mods.join("liteloader-1.7.10_04-fenek.jar").exists());
    assert!(mods.join("liteloader-custom.jar").exists());
    assert!(mods.join("liteloader-1.10.2-fenek.jar").is_dir());
    // A missing folder is fine when nothing is wanted.
    place(&dir.path().join("none"), None).unwrap();
}

#[test]
fn a_players_liteloader_stays_and_loads_once() {
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().to_path_buf();
    let wanted = build("1.12.2", "1.12.2-SNAPSHOT").unwrap();
    let theirs = mods.join("liteloader-1.10.2.jar");
    std::fs::write(&theirs, b"a pack's own build").unwrap();
    // Off: the official file is the player's, whatever it holds.
    place(&mods, None).unwrap();
    assert!(theirs.exists());
    // On: a file that only has an official name is still theirs.
    place(&mods, Some((&wanted, b"jar"))).unwrap();
    assert!(theirs.exists());
    assert!(mods.join("liteloader-1.12.2-SNAPSHOT-fenek.jar").exists());
    let official: std::collections::HashSet<String> = builds().iter().map(official_name).collect();
    assert!(builds().iter().all(|b| !official.contains(&mods_name(b))));
}

#[test]
fn signed_liteloader_validates_strictly() {
    let good: serde_json::Value = serde_json::from_str(LIST).unwrap();
    assert!(parse_signed(&good).is_some());
    let mut bad = good.clone();
    bad["mainClass"] = "evil.Main".into();
    assert!(parse_signed(&bad).is_none());
    let mut bad = good.clone();
    bad["builds"][0]["url"] = "https://evil.example/liteloader.jar".into();
    assert!(parse_signed(&bad).is_none());
    let mut bad = good;
    bad["builds"][0]["libraries"] = serde_json::json!(["unpinned:lib:1.0"]);
    assert!(parse_signed(&bad).is_none());
}

#[cfg(unix)]
#[test]
fn a_linked_mods_folder_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("liteloader-1.12.2-SNAPSHOT.jar"), b"theirs").unwrap();
    let mods = dir.path().join("mods");
    std::os::unix::fs::symlink(&outside, &mods).unwrap();
    let wanted = build("1.7.10", "1.7.10_04").unwrap();
    assert!(place(&mods, Some((&wanted, b"jar"))).is_err());
    // No LiteLoader to put there: the player's own link stays and the game starts.
    assert!(place(&mods, None).is_ok());
    let names: Vec<_> = std::fs::read_dir(&outside).unwrap().collect();
    assert_eq!(names.len(), 1);
    assert_eq!(
        std::fs::read(outside.join("liteloader-1.12.2-SNAPSHOT.jar")).unwrap(),
        b"theirs"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_pipe_or_a_huge_file_under_the_jars_name_is_replaced_unread() {
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    let wanted = build("1.7.10", "1.7.10_04").unwrap();
    let target = mods.join(mods_name(&wanted));
    crate::test_script::fifo(&target);
    place(&mods, Some((&wanted, b"jar"))).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"jar");
    // A sparse file of 1 GiB: replaced without being read whole.
    std::fs::File::create(&target)
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    place(&mods, Some((&wanted, b"jar"))).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"jar");
}
