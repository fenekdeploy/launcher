#![allow(clippy::unwrap_used)]
use serde_json::json;

use super::*;

#[test]
fn the_built_in_list_reads_within_its_bounds() {
    let list = built_in();
    assert!(!list.builds.is_empty());
    let build = &list.builds[0];
    assert!(build.game("1.21.4").is_some());
    assert!(build.patches.iter().any(|p| p.method == "executeUpdater"));
    assert!(!list.addons.is_empty());
    // The security review's word: loaders of other code never load.
    for held in ["labyfabric", "labyforge", "voicechat", "globalchat"] {
        let addon = list.addons.iter().find(|a| a.namespace == held).unwrap();
        assert_eq!(addon.flag, Some(Flag::Blocked), "{held}");
    }
    let gpt = list
        .addons
        .iter()
        .find(|a| a.namespace == "labygpt")
        .unwrap();
    assert_eq!(gpt.flag, Some(Flag::NoParental));
}

fn value() -> Value {
    serde_json::from_str(BUILT_IN).unwrap()
}

#[test]
fn a_list_out_of_bounds_is_refused_whole() {
    let mut v = value();
    v["builds"][0]["core"]["sha256"] = json!("not a sum");
    assert!(read(&v).is_none());

    let mut v = value();
    v["builds"][0]["patches"] = json!([]);
    assert!(
        read(&v).is_none(),
        "a build without patch points never starts"
    );

    let mut v = value();
    v["builds"][0]["parental_patches"] = json!([]);
    assert!(
        read(&v).is_none(),
        "LabyConnect always has its patch points"
    );

    let mut v = value();
    v["builds"][0]["patches"][0]["descriptor"] = json!("()V; rm -rf");
    assert!(read(&v).is_none());

    let mut v = value();
    v["builds"][0]["libraries"][0]["path"] = json!("../../evil.jar");
    assert!(read(&v).is_none());

    let mut v = value();
    v["addons"][0]["libraries"] = json!(["not/listed/x.jar"]);
    assert!(read(&v).is_none(), "an addon names only pinned libraries");

    let mut v = value();
    v["addons"][0]["flag"] = json!("allowed-anyway");
    assert!(read(&v).is_none());

    let mut v = value();
    v["systems"] = json!(["dos"]);
    assert!(read(&v).is_none(), "only the launcher's words for systems");

    let mut v = value();
    v["surprise"] = json!(1);
    assert!(read(&v).is_none());
}

#[test]
fn only_pinned_names_go_into_labymods_folder() {
    let list = built_in();
    let build = &list.builds[0];
    let asset = build.assets.keys().next().unwrap();
    assert!(placed_name(&format!("assets/{asset}.jar")));
    assert!(!placed_name("assets/unknown.jar"));
    let isolated = &build.isolated[0].path;
    assert!(placed_name(&format!("libraries/{isolated}")));
    assert!(!placed_name("libraries/org/evil/evil.jar"));
    assert!(!placed_name("updater-production.jar"));
}

#[test]
fn natives_are_only_for_this_computer() {
    assert!(here("org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar"));
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "aarch64" => "-arm64",
        "x86_64" => "",
        _ => "-other",
    };
    assert!(here(&format!(
        "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-{os}{arch}.jar"
    )));
    let elsewhere = if os == "windows" { "linux" } else { "windows" };
    assert!(!here(&format!(
        "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-{elsewhere}.jar"
    )));
    assert!(!here("org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-plan9.jar"));
}

fn profile(jvm: Value, game: Value) -> Value {
    json!({ "arguments": { "jvm": jvm, "game": game } })
}

#[test]
fn only_labymods_own_arguments_are_taken() {
    let (jvm, game) = extra_arguments(
        &profile(
            json!([
                "-Dnet.labymod.running-version=1.21.4",
                "--add-opens=java.base/java.net=ALL-UNNAMED",
                "-Djava.library.path=${natives_directory}",
                { "rules": [], "value": "-XstartOnFirstThread" }
            ]),
            json!([
                "--username",
                "${auth_player_name}",
                "--dummyMinecraftClass",
                "net.minecraft.client.main.Main"
            ]),
        ),
        "1.21.4",
    )
    .unwrap();
    assert_eq!(
        jvm,
        vec![
            json!("-Dnet.labymod.running-version=1.21.4"),
            json!("--add-opens=java.base/java.net=ALL-UNNAMED")
        ]
    );
    assert_eq!(
        game,
        vec![
            json!("--dummyMinecraftClass"),
            json!("net.minecraft.client.main.Main")
        ]
    );
}

#[test]
fn junk_arguments_refuse_the_profile() {
    let ok_jvm = json!(["-Dnet.labymod.running-version=1.21.4"]);
    for jvm in [
        json!([
            "-Dnet.labymod.running-version=1.21.4",
            "-Dnet.labymod.x=$(id)"
        ]),
        json!([
            "-Dnet.labymod.running-version=1.21.4",
            "-Dnet.labymod.dev-environment=true"
        ]),
        json!([
            "-Dnet.labymod.running-version=1.21.4",
            "-Dnet.labymod.obfuscated-jar-path=x"
        ]),
        json!([
            "-Dnet.labymod.running-version=1.21.4",
            "--add-opens=java.base/java.net=evil"
        ]),
        json!(["-Dnet.labymod.running-version=1.20.1"]),
    ] {
        assert!(extra_arguments(&profile(jvm, json!([])), "1.21.4").is_err());
    }
    assert!(
        extra_arguments(
            &profile(
                ok_jvm.clone(),
                json!(["--dummyMinecraftClass", "evil;class"])
            ),
            "1.21.4"
        )
        .is_err()
    );
    assert!(extra_arguments(&json!({}), "1.21.4").is_err());
}

#[test]
fn the_guard_list_names_every_verified_jar_and_only_allowed_addons() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join(FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    let list = built_in();
    let build = &list.builds[0];
    let core = temp.path().join("core.jar");
    let code: Vec<std::path::PathBuf> = (0..5)
        .map(|i| temp.path().join(format!("lib{i}.jar")))
        .chain([core.clone(), temp.path().join("agent.jar")])
        .collect();
    let run = |parental| GuardRun {
        build,
        game: "1.21.4",
        folder: &folder,
        core: &core,
        laby: vec![core.clone()],
        code: code.clone(),
        parental,
    };
    let text = guard_list(&run(false), &list).unwrap();
    for jar in &code {
        assert!(
            text.contains(&format!("code\t{}\n", jar.display())),
            "{}",
            jar.display()
        );
    }
    assert!(text.contains(&format!("root\t{}\n", folder.display())));
    assert!(text.contains(&format!(
        "core\t{}\t{}\n",
        core.display(),
        build.core.sha256
    )));
    assert_eq!(
        text.lines().filter(|l| l.starts_with("stub\t")).count(),
        build.patches.len()
    );
    let sum = |name: &str| {
        list.addons
            .iter()
            .find(|a| a.namespace == name)
            .unwrap()
            .sha256
            .clone()
    };
    assert!(!text.contains(&sum("labyfabric")), "blocked never loads");
    assert!(text.contains(&sum("labygpt")));
    assert!(text.contains(&sum("keystrokes")));
    let parental = guard_list(&run(true), &list).unwrap();
    assert!(
        !parental.contains(&sum("labygpt")),
        "not under the parental control"
    );
    assert!(parental.contains(&sum("keystrokes")));
    // LabyConnect, LabyMod's chat with anyone, is off only under the parental control.
    let connect = "stub\tnet/labymod/core/labyconnect/DefaultLabyConnect\tconnect\t";
    assert!(!text.contains(connect));
    assert!(parental.contains(connect));
    // Its notifications and the LabyMedia tokens a sign-in kept on disk are off there too.
    for point in [
        "DefaultNotificationController\tpush\t",
        "DefaultNotificationController\taddNotification\t",
        "DefaultTokenStorage\tgetToken\t",
        // The LabyConnect library's own way in, past every caller.
        "net/laby/lib/labyconnect/LabyConnectService\tconnect\t",
        "net/laby/lib/labyconnect/LabyConnectService\topen\t",
    ] {
        assert!(!text.contains(point), "{point}");
        assert!(parental.contains(point), "{point}");
    }
    assert_eq!(
        parental.lines().filter(|l| l.starts_with("stub\t")).count(),
        build.patches.len() + build.parental_patches.len()
    );
    // Never: its error reports, the official launcher's folder, accounts and process, or
    // the LibVLC a server's media canvas would have it download and load, in a build that
    // still has the canvas (LabyMod 51.6 dropped it with its LibVLC library).
    let media = build
        .patches
        .iter()
        .any(|p| p.class.ends_with("/VlcNativeDownloader"));
    let vlc = [
        "VlcNativeDownloader\tprepareNatives\t",
        "VlcNativeLoader\tloadVLC\t",
    ];
    for point in vlc {
        assert_eq!(text.contains(point), media, "{point}");
    }
    assert!(
        media
            || !build
                .libraries
                .iter()
                .any(|l| l.path.starts_with("uk/co/caprica/vlcj")),
        "the media player's library without its patch points"
    );
    for point in [
        "DefaultSentryService\tinitialize\t",
        "DefaultSentryService\tcapture\t",
        "DefaultMinecraftLauncherFactory\tcreate\t",
        "MojangMinecraftLauncher\tkill\t",
        "AccountManager\tregisterMinecraftStorages\t",
        "MemoryUpgradeActivity\tupdateLauncherProfile\t",
    ] {
        assert!(text.contains(point), "{point}");
    }

    // A path that would break a line is refused.
    let odd = temp.path().join("a\tb.jar");
    let mut bad = run(false);
    bad.code.push(odd);
    assert!(guard_list(&bad, &list).is_err());
}

#[test]
fn assets_of_another_build_go_and_nothing_behind_a_link_does() {
    let list = built_in();
    let build = list.builds.first().unwrap();
    let asset = build.assets.keys().next().unwrap();
    let game = tempfile::tempdir().unwrap();
    let assets = game.path().join(FOLDER).join("assets");
    std::fs::create_dir_all(assets.join("shader")).unwrap();
    let kept = assets.join(format!("{asset}.jar"));
    std::fs::write(&kept, b"pinned").unwrap();
    std::fs::write(assets.join("an-older-asset.jar"), b"old").unwrap();
    clear_other_assets(game.path(), build);
    assert!(kept.is_file());
    assert!(!assets.join("an-older-asset.jar").exists());
    assert!(assets.join("shader").is_dir());

    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("mine.txt"), b"mine").unwrap();
        std::fs::remove_dir_all(&assets).unwrap();
        std::os::unix::fs::symlink(outside.path(), &assets).unwrap();
        clear_other_assets(game.path(), build);
        assert!(outside.path().join("mine.txt").is_file());
    }
}

#[test]
fn bundled_addons_and_their_libraries_are_placed_unless_blocked() {
    let list = built_in();
    let (addons, libraries) = list.bundled();
    assert!(addons.iter().any(|a| a.namespace == "keystrokes"));
    assert!(
        !addons.iter().any(|a| a.namespace == "voicechat"),
        "blocked"
    );
    assert!(placed_name("addons/bundled/keystrokes.jar"));
    assert!(!placed_name("addons/bundled/voicechat.jar"));
    assert!(
        !placed_name("addons/keystrokes.jar"),
        "a player's own addons are LabyMod's"
    );
    for library in libraries {
        assert!(placed_name(&format!("libraries/{}", library.path)));
        assert!(
            ADDON_REPOSITORIES
                .iter()
                .any(|r| library.url.starts_with(r))
        );
    }
}

fn jar_with_native(path: &std::path::Path, native: &[u8]) {
    use std::io::Write as _;
    let mut writer = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    writer
        .start_file("natives/x.so", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(native).unwrap();
    writer.finish().unwrap();
}

#[test]
fn natives_come_only_from_pinned_jars_and_blocked_addons_bring_no_library() {
    use sha2::Digest as _;
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join(FOLDER);
    std::fs::create_dir_all(folder.join("addons")).unwrap();
    let list = built_in();
    let build = &list.builds[0];
    let core = temp.path().join("core.jar");
    // A jar anyone dropped into addons/, with a native inside.
    let dropped = folder.join("addons").join("dropped.jar");
    jar_with_native(&dropped, b"dropped native");
    let dropped_sum = hex::encode(sha2::Sha256::digest(std::fs::read(&dropped).unwrap()));
    let dropped_native = hex::encode(sha2::Sha256::digest(b"dropped native"));
    // A jar on the verified class path, with its own native.
    let verified = temp.path().join("verified.jar");
    jar_with_native(&verified, b"verified native");
    let verified_native = hex::encode(sha2::Sha256::digest(b"verified native"));
    let run = GuardRun {
        build,
        game: "1.21.4",
        folder: &folder,
        core: &core,
        laby: vec![core.clone()],
        code: vec![verified.clone(), core.clone()],
        parental: false,
    };
    let text = guard_list(&run, &list).unwrap();
    assert!(!text.contains(&dropped_sum));
    assert!(
        !text.contains(&dropped_native),
        "an unpinned jar adds no native"
    );
    assert!(text.contains(&format!("native\t{verified_native}\n")));

    // A library only blocked addons name is never allowed.
    let named_by = |path: &str, allowed: bool| {
        list.addons
            .iter()
            .any(|a| a.allowed(false) == allowed && a.libraries.iter().any(|l| l == path))
    };
    let blocked_only: Vec<_> = list
        .addon_libraries
        .iter()
        .filter(|l| named_by(&l.path, false) && !named_by(&l.path, true))
        .collect();
    assert!(!blocked_only.is_empty());
    for library in blocked_only {
        assert!(!text.contains(&library.sha256), "{}", library.path);
    }
}

#[test]
fn libraries_of_store_addons_are_placed_but_not_of_blocked_ones() {
    let list = built_in();
    let (_, libraries) = list.bundled();
    let named = |path: &str, allowed: bool| {
        list.addons
            .iter()
            .any(|a| a.allowed(false) == allowed && a.libraries.iter().any(|l| l == path))
    };
    // A library of an addon that is not bundled but may load, from the store.
    assert!(libraries.iter().any(|l| {
        list.addons
            .iter()
            .any(|a| !a.bundled && a.allowed(false) && a.libraries.iter().any(|p| p == &l.path))
    }));
    for library in &list.addon_libraries {
        let placed = libraries.iter().any(|l| l.path == library.path);
        assert_eq!(placed, named(&library.path, true), "{}", library.path);
        assert_eq!(
            placed_name(&format!("libraries/{}", library.path)),
            placed
                || list
                    .builds
                    .iter()
                    .any(|b| b.isolated.iter().any(|i| i.path == library.path)),
            "{}",
            library.path
        );
    }
}

#[test]
fn labymod_is_offered_only_on_the_systems_the_list_names() {
    // Linux was checked in the cloud (Xvfb) and Windows on the Game test machine; macOS
    // waits for its own run before the list names it.
    let list = built_in();
    assert_eq!(list.systems, ["linux", "windows"]);
    let here = list.systems.iter().any(|s| s == std::env::consts::OS);
    assert_eq!(!game_versions().is_empty(), here);
    // Nor does a build install or start there, however the installation got there.
    let version = list.builds[0].version.clone();
    assert_eq!(build_in(&list, "1.21.4", &version).is_ok(), here);
    let mut nowhere = (*list).clone();
    nowhere.systems.clear();
    assert!(build_in(&nowhere, "1.21.4", &version).is_err());
    let mut elsewhere = (*list).clone();
    elsewhere.systems = vec![
        if std::env::consts::OS == "macos" {
            "linux"
        } else {
            "macos"
        }
        .to_owned(),
    ];
    assert!(build_in(&elsewhere, "1.21.4", &version).is_err());
}

#[test]
fn an_installation_moves_on_when_its_build_is_no_longer_pinned() {
    let list = built_in();
    if !list.systems.iter().any(|s| s == std::env::consts::OS) {
        return;
    }
    let game = "26.3";
    let newest = list
        .builds
        .iter()
        .find(|b| b.game(game).is_some())
        .expect("a build for 26.3")
        .version
        .clone();
    // An installation made with a build the list dropped since (51.2 before 51.5).
    let moved = build_in(&list, game, "51.2").expect("the newest build for its game");
    assert_eq!(moved.version, newest);
    // A game no pinned build has still says so.
    assert!(build_in(&list, "1.2.5", "51.2").is_err());
}
