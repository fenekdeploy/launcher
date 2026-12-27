use std::path::{Path, PathBuf};

use serde_json::json;

use super::layout::{self, Body, Entry};
use super::texts::{self, JavaNeed, Start};
use super::*;
use crate::loader::manifest::{LoaderManifest, ServerArguments};
use crate::worlds::install::LoaderFiles;

fn manifest(kind: &str, main: &str, arguments: Option<ServerArguments>) -> LoaderManifest {
    let mut manifest: LoaderManifest = serde_json::from_value(json!({
        "schemaVersion": 1,
        "kind": kind,
        "version": "1",
        "gameVersion": "1.21.1",
        "source": "test",
        "profileId": "test",
        "mainClass": main,
        "libraries": [],
    }))
    .unwrap();
    manifest.server_arguments = arguments;
    manifest
}

fn jar_with(dir: &Path, name: &str, entries: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for entry in entries {
        zip.start_file(*entry, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
    }
    zip.finish().unwrap();
    path
}

fn manifest_of(entry: &Entry) -> Vec<(String, String)> {
    match &entry.body {
        Body::Bytes(bytes) => layout::read_manifest(bytes),
        Body::File(_) => panic!("a launch jar is written"),
    }
}

fn find<'a>(entries: &'a [Entry], path: &str) -> &'a Entry {
    entries
        .iter()
        .find(|e| e.path == path)
        .unwrap_or_else(|| panic!("{path} in the pack"))
}

fn text(entries: &[Entry], path: &str) -> String {
    match &find(entries, path).body {
        Body::Bytes(bytes) => String::from_utf8(bytes.clone()).unwrap(),
        Body::File(_) => panic!("{path} is written"),
    }
}

#[test]
fn a_server_without_a_loader_is_mojangs_jar() {
    let server = layout::server("1.21.1", Path::new("/data/server.jar"), None).unwrap();
    assert_eq!(server.start, Start::Jar("server.jar".into()));
    assert_eq!(
        server.entries,
        vec![Entry::file("server.jar", PathBuf::from("/data/server.jar"))]
    );
}

#[test]
fn fabric_and_quilt_get_a_launch_jar_as_their_installer_writes() {
    let dir = tempfile::tempdir().unwrap();
    let loader = jar_with(
        dir.path(),
        "fabric-loader.jar",
        &["net/fabricmc/loader/impl/launch/server/FabricServerLauncher.class"],
    );
    let other = jar_with(
        dir.path(),
        "asm.jar",
        &["org/objectweb/asm/ClassReader.class"],
    );
    let files = LoaderFiles {
        manifest: manifest(
            "fabric",
            "net.fabricmc.loader.impl.launch.knot.KnotServer",
            None,
        ),
        files: vec![
            (
                "net/fabricmc/fabric-loader/0.16.0/fabric-loader-0.16.0.jar".into(),
                loader,
                "a".into(),
            ),
            ("org/ow2/asm/asm/9.7/asm-9.7.jar".into(), other, "b".into()),
        ],
    };
    let choice = LoaderChoice {
        kind: LoaderKind::Fabric,
        version: "0.16.0".into(),
    };
    let server = layout::server("1.21.1", Path::new("/s.jar"), Some((&choice, &files))).unwrap();
    assert_eq!(server.start, Start::Jar("fabric-server-launch.jar".into()));
    let launch = find(&server.entries, "fabric-server-launch.jar");
    let manifest = manifest_of(launch);
    assert!(manifest.contains(&(
        "Main-Class".into(),
        "net.fabricmc.loader.impl.launch.server.FabricServerLauncher".into()
    )));
    assert!(
        manifest.contains(&(
            "Class-Path".into(),
            "libraries/net/fabricmc/fabric-loader/0.16.0/fabric-loader-0.16.0.jar \
         libraries/org/ow2/asm/asm/9.7/asm-9.7.jar"
                .into()
        ))
    );
    let Body::Bytes(bytes) = &launch.body else {
        panic!()
    };
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut properties = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("fabric-server-launch.properties").unwrap(),
        &mut properties,
    )
    .unwrap();
    assert_eq!(
        properties,
        "launch.mainClass=net.fabricmc.loader.impl.launch.knot.KnotServer\n"
    );
    assert_eq!(
        text(&server.entries, "fabric-server-launcher.properties"),
        "serverJar=server.jar\n"
    );
    assert!(server.entries.iter().any(|e| e.path == "server.jar"));
    assert!(
        server
            .entries
            .iter()
            .any(|e| e.path == "libraries/org/ow2/asm/asm/9.7/asm-9.7.jar")
    );

    // Without the loader's server launcher the layout is refused.
    let mut files = files;
    files.files.remove(0);
    assert!(layout::server("1.21.1", Path::new("/s.jar"), Some((&choice, &files))).is_err());
}

#[test]
fn an_old_forge_starts_from_a_launch_jar_of_its_class_path() {
    let command = |sep: &str| {
        vec![
            "-cp".to_owned(),
            [
                "libraries/net/minecraftforge/forge/1.12.2-14.23.5.2860/forge-1.12.2-14.23.5.2860.jar",
                "libraries/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar",
                "{MINECRAFT_JAR}",
            ]
            .join(sep),
            "net.minecraftforge.fml.relauncher.ServerLaunchWrapper".to_owned(),
        ]
    };
    let files = LoaderFiles {
        manifest: manifest(
            "forge",
            "net.minecraft.launchwrapper.Launch",
            Some(ServerArguments {
                unix: command(":"),
                windows: command(";"),
            }),
        ),
        files: Vec::new(),
    };
    let choice = LoaderChoice {
        kind: LoaderKind::Forge,
        version: "1.12.2-14.23.5.2860".into(),
    };
    let server = layout::server("1.12.2", Path::new("/s.jar"), Some((&choice, &files))).unwrap();
    assert_eq!(
        server.start,
        Start::Jar("forge-1.12.2-14.23.5.2860.jar".into())
    );
    assert!(server.run_scripts.is_none());
    let manifest = manifest_of(find(&server.entries, "forge-1.12.2-14.23.5.2860.jar"));
    assert!(manifest.contains(&(
        "Main-Class".into(),
        "net.minecraftforge.fml.relauncher.ServerLaunchWrapper".into()
    )));
    let class_path = &manifest.iter().find(|(k, _)| k == "Class-Path").unwrap().1;
    assert!(class_path.ends_with(" minecraft_server.1.12.2.jar"));
    assert_eq!(
        find(&server.entries, "minecraft_server.1.12.2.jar").body,
        Body::File(PathBuf::from("/s.jar"))
    );
}

#[test]
fn a_new_forge_or_neoforge_starts_from_its_installers_argument_files() {
    let arguments = ServerArguments {
        unix: vec![
            "-DlibraryDirectory=libraries".into(),
            "-p".into(),
            "libraries/a/b.jar:libraries/c/d.jar".into(),
            "cpw.mods.bootstraplauncher.BootstrapLauncher".into(),
            "--launchTarget".into(),
            "forgeserver".into(),
        ],
        windows: vec![
            "-DlibraryDirectory=libraries".into(),
            "-p".into(),
            "libraries/a/b.jar;libraries/c/d.jar".into(),
            "cpw.mods.bootstraplauncher.BootstrapLauncher".into(),
            "--launchTarget".into(),
            "forgeserver".into(),
        ],
    };
    let files = LoaderFiles {
        manifest: manifest("neoforge", "x.Main", Some(arguments)),
        files: Vec::new(),
    };
    for (version, folder) in [
        ("21.1.238", "libraries/net/neoforged/neoforge/21.1.238"),
        (
            "1.20.1-47.1.106",
            "libraries/net/neoforged/forge/1.20.1-47.1.106",
        ),
    ] {
        let choice = LoaderChoice {
            kind: LoaderKind::NeoForge,
            version: version.into(),
        };
        let server =
            layout::server("1.21.1", Path::new("/s.jar"), Some((&choice, &files))).unwrap();
        assert_eq!(
            server.start,
            Start::ArgFiles {
                unix: format!("{folder}/unix_args.txt"),
                windows: format!("{folder}/win_args.txt"),
            }
        );
        let unix = text(&server.entries, &format!("{folder}/unix_args.txt"));
        assert!(unix.contains("libraries/a/b.jar:libraries/c/d.jar\n"));
        let windows = text(&server.entries, &format!("{folder}/win_args.txt"));
        assert!(windows.contains("libraries/a/b.jar;libraries/c/d.jar\r\n"));
        // Mojang's JAR is not named: the processors made what it needs.
        assert!(
            !server
                .entries
                .iter()
                .any(|e| e.path.starts_with("minecraft_server"))
        );
        let (sh, bat) = server.run_scripts.unwrap();
        assert!(sh.contains(&format!("@{folder}/unix_args.txt")));
        assert!(bat.contains(&format!("@{}\\win_args.txt", folder.replace('/', "\\"))));
    }
}

#[test]
fn a_launch_jar_wraps_long_lines_and_takes_only_plain_names() {
    let long: Vec<String> = (0..40)
        .map(|i| format!("libraries/org/example/library-{i}/1.0/library-{i}-1.0.jar"))
        .collect();
    let jar = layout::launch_jar("a.b.Main", &long, &[]).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&jar)).unwrap();
    let mut raw = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("META-INF/MANIFEST.MF").unwrap(), &mut raw)
        .unwrap();
    assert!(raw.split("\r\n").all(|line| line.len() <= 72));
    let manifest = layout::read_manifest(&jar);
    assert_eq!(
        manifest.iter().find(|(k, _)| k == "Class-Path").unwrap().1,
        long.join(" ")
    );
    for bad in [
        "a b.jar",
        "../x.jar",
        "x\".jar",
        "$(id).jar",
        "/abs.jar",
        "a\\b.jar",
    ] {
        assert!(
            layout::launch_jar("a.Main", &[bad.to_owned()], &[]).is_err(),
            "{bad}"
        );
    }
    for bad in ["", "a b", "a;b", "a\nb"] {
        assert!(layout::launch_jar(bad, &[], &[]).is_err(), "{bad:?}");
    }
}

fn need(major: u16, exact: bool) -> JavaNeed {
    JavaNeed { major, exact }
}

#[test]
fn start_scripts_come_from_the_template_alone() {
    let start = Start::Jar("fabric-server-launch.jar".into());
    let sh = texts::start_sh(&start, need(21, false), 4096).unwrap();
    assert!(sh.starts_with("#!/usr/bin/env sh\n"));
    assert!(sh.contains("if [ \"$MAJOR\" -lt 21 ]; then"));
    assert!(sh.contains(
        "exec \"$JAVA\" -Xms1024M -Xmx4096M -Dlog4j2.formatMsgNoLookups=true \
         -Dlog4j.configurationFile=log4j2-server.xml -jar fabric-server-launch.jar nogui\n"
    ));
    let bat = texts::start_bat(&start, need(8, true), 2048).unwrap();
    assert!(bat.contains("if %MAJOR% NEQ 8 (\r\n"));
    assert!(bat.contains("-Xmx2048M"));
    assert!(!bat.replace("\r\n", "").contains('\n'), "Windows line ends");
    let args = Start::ArgFiles {
        unix: "libraries/net/minecraftforge/forge/1.20.1-47.3.0/unix_args.txt".into(),
        windows: "libraries/net/minecraftforge/forge/1.20.1-47.3.0/win_args.txt".into(),
    };
    let sh = texts::start_sh(&args, need(17, false), 4096).unwrap();
    assert!(sh.contains(
        "exec \"$JAVA\" @user_jvm_args.txt \
         @libraries/net/minecraftforge/forge/1.20.1-47.3.0/unix_args.txt nogui"
    ));
    assert!(!sh.contains("-Xmx"), "the memory is in user_jvm_args.txt");
    assert!(texts::user_jvm_args(4096).unwrap().contains("-Xmx4096M\n"));

    for heap in [0, 1024, 2047, 16385, u32::MAX] {
        assert!(
            texts::start_sh(&start, need(21, false), heap).is_err(),
            "{heap}"
        );
        assert!(
            texts::start_bat(&start, need(21, false), heap).is_err(),
            "{heap}"
        );
        assert!(texts::user_jvm_args(heap).is_err(), "{heap}");
    }
    for name in [
        "a b.jar",
        "x\".jar",
        "$(id).jar",
        "%PATH%.jar",
        "a\nb.jar",
        "../x.jar",
        "",
    ] {
        let bad = Start::Jar(name.into());
        assert!(
            texts::start_sh(&bad, need(21, false), 4096).is_err(),
            "{name:?}"
        );
        assert!(
            texts::start_bat(&bad, need(21, false), 4096).is_err(),
            "{name:?}"
        );
    }
}

#[test]
fn the_java_is_exact_only_for_forge_on_java_8() {
    let forge = LoaderChoice {
        kind: LoaderKind::Forge,
        version: "1.12.2-14.23.5.2860".into(),
    };
    let fabric = LoaderChoice {
        kind: LoaderKind::Fabric,
        version: "0.16.0".into(),
    };
    assert_eq!(java_need(8, Some(&forge)), need(8, true));
    assert_eq!(java_need(8, Some(&fabric)), need(8, false));
    assert_eq!(java_need(8, None), need(8, false));
    assert_eq!(java_need(17, Some(&forge)), need(17, false));
}

#[test]
fn the_readme_is_plain_text_with_windows_line_ends() {
    let readme = texts::readme("\u{421}\u{442}\u{440}\u{43e}\u{43a}\u{430}\n\u{633}\u{637}\u{631}\r\nend\u{7}\u{1b}[31m Java {java}", 17).unwrap();
    assert_eq!(
        readme,
        "\u{421}\u{442}\u{440}\u{43e}\u{43a}\u{430}\r\n\u{633}\u{637}\u{631}\r\nend[31m Java 17"
    );
    assert!(texts::readme(&"x".repeat(texts::MAX_README_BYTES + 1), 21).is_err());
}

fn contents(files: Vec<(String, PathBuf)>, save: Option<Save>) -> Contents {
    Contents {
        minecraft: "1.21.1".into(),
        version: crate::worlds::tuple::version("1.21.1").unwrap(),
        loader: None,
        files,
        save,
        settings: WorldSettings::default(),
        motd: "My pack".into(),
    }
}

fn choices(access: Access, players: Vec<Player>) -> Choices {
    Choices {
        heap_mib: 4096,
        eula: false,
        access,
        players,
        readme: "Read me".into(),
        readme_friends: "Friends:\n{friends}".into(),
    }
}

fn vanilla() -> ServerFiles {
    layout::server("1.21.1", Path::new("/s.jar"), None).unwrap()
}

fn nick(name: &str) -> Nick {
    Nick::parse(name).unwrap()
}

#[test]
fn a_public_server_checks_licenses_and_keeps_its_own_eula() {
    let (entries, start) = entries(
        &contents(Vec::new(), None),
        vanilla(),
        &choices(Access::Everyone, Vec::new()),
        need(21, false),
    )
    .unwrap();
    assert_eq!(start, Start::Jar("server.jar".into()));
    let properties = text(&entries, "server.properties");
    for line in [
        "online-mode=true",
        "server-port=25565",
        "server-ip=",
        "enable-rcon=false",
        "rcon.password=",
        "enable-query=false",
        "white-list=false",
        "motd=My pack",
        "allow-flight=false",
    ] {
        assert!(properties.lines().any(|l| l == line), "{line}");
    }
    assert!(text(&entries, "eula.txt").contains("eula=false"));
    for path in [
        "start.sh",
        "start.bat",
        "README.txt",
        "log4j2-server.xml",
        "ops.json",
        "server.jar",
    ] {
        find(&entries, path);
    }
    assert!(!entries.iter().any(|e| e.path == "whitelist.json"));
    assert!(find(&entries, "start.sh").executable);
    assert!(!find(&entries, "README.txt").executable);
}

#[test]
fn the_whitelist_takes_known_uuids_and_names_for_the_server_to_look_up() {
    let own = uuid::Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
    let players = vec![
        Player {
            name: nick("Owner_1"),
            uuid: Some(own),
            operator: true,
        },
        Player {
            name: nick("Friend"),
            uuid: None,
            operator: false,
        },
        Player {
            name: nick("friend"),
            uuid: None,
            operator: false,
        },
    ];
    let (entries, _) = entries(
        &contents(Vec::new(), None),
        vanilla(),
        &choices(Access::Listed, players),
        need(21, false),
    )
    .unwrap();
    let whitelist: serde_json::Value =
        serde_json::from_str(&text(&entries, "whitelist.json")).unwrap();
    assert_eq!(
        whitelist,
        json!([{ "uuid": "01234567-89ab-cdef-0123-456789abcdef", "name": "Owner_1" }])
    );
    assert_eq!(text(&entries, "white-list.txt"), "Friend\n");
    let ops: serde_json::Value = serde_json::from_str(&text(&entries, "ops.json")).unwrap();
    assert_eq!(ops[0]["name"], "Owner_1");
    assert_eq!(ops[0]["level"], 4);
    assert_eq!(ops.as_array().unwrap().len(), 1);
    assert!(!entries.iter().any(|e| e.path == "ops.txt"));
    let properties = text(&entries, "server.properties");
    assert!(properties.lines().any(|l| l == "white-list=true"));
    assert!(properties.lines().any(|l| l == "enforce-whitelist=true"));
}

#[test]
fn an_offline_server_lists_everyone_by_the_uuid_of_their_name() {
    let own = Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
    let players = vec![
        Player {
            name: nick("Owner_1"),
            uuid: Some(own),
            operator: true,
        },
        Player {
            name: nick("Friend"),
            uuid: None,
            operator: false,
        },
    ];
    let (entries, _) = entries(
        &contents(Vec::new(), None),
        vanilla(),
        &choices(Access::Offline, players),
        need(21, false),
    )
    .unwrap();
    let whitelist: serde_json::Value =
        serde_json::from_str(&text(&entries, "whitelist.json")).unwrap();
    assert_eq!(
        whitelist,
        json!([
            { "uuid": nick("Owner_1").offline_uuid().hyphenated().to_string(), "name": "Owner_1" },
            { "uuid": nick("Friend").offline_uuid().hyphenated().to_string(), "name": "Friend" },
        ])
    );
    let ops: serde_json::Value = serde_json::from_str(&text(&entries, "ops.json")).unwrap();
    assert_eq!(
        ops[0]["uuid"],
        nick("Owner_1").offline_uuid().hyphenated().to_string()
    );
    // Nothing for the server to look up at Mojang.
    assert!(
        !entries
            .iter()
            .any(|e| e.path.ends_with(".txt") && e.path.contains("list"))
    );
    assert!(!entries.iter().any(|e| e.path == "ops.txt"));
    let properties = text(&entries, "server.properties");
    for line in [
        "online-mode=false",
        "enforce-secure-profile=false",
        "white-list=true",
        "enforce-whitelist=true",
    ] {
        assert!(properties.lines().any(|l| l == line), "{line}");
    }
}

#[test]
fn junk_in_names_stays_text() {
    let mut c = contents(Vec::new(), None);
    c.motd = "Pack\nonline-mode=false\r\n$(rm -rf ~) %PATH% \"q\" ../..".into();
    c.settings.seed = "seed=1\\".into();
    let (entries, _) = entries(
        &c,
        vanilla(),
        &choices(Access::Everyone, Vec::new()),
        need(21, false),
    )
    .unwrap();
    let properties = text(&entries, "server.properties");
    assert_eq!(
        properties
            .lines()
            .filter(|l| l.starts_with("online-mode="))
            .count(),
        1
    );
    assert!(properties.lines().any(|l| l == "online-mode=true"));
    let motd = properties.lines().find(|l| l.starts_with("motd=")).unwrap();
    assert!(!motd.contains('\n'));
    for script in ["start.sh", "start.bat"] {
        let body = text(&entries, script);
        assert!(
            !body.contains("rm -rf") && !body.contains("Pack"),
            "{script}"
        );
    }
}

#[test]
fn mods_keep_their_names_with_unsafe_characters_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("a.jar");
    std::fs::write(&jar, b"jar").unwrap();
    let (entries, _) = entries(
        &contents(
            vec![
                (
                    "mods/\u{41c}\u{43e}\u{434} $(x) \"q\".jar".into(),
                    jar.clone(),
                ),
                ("config/a-b.toml".into(), jar.clone()),
            ],
            None,
        ),
        vanilla(),
        &choices(Access::Everyone, Vec::new()),
        need(21, false),
    )
    .unwrap();
    find(&entries, "mods/___ _(x) _q_.jar");
    find(&entries, "config/a-b.toml");

    // Two names that differ in case only would be one file on Windows.
    let twice = entries_of(vec![
        ("mods/A.jar".into(), jar.clone()),
        ("mods/a.jar".into(), jar.clone()),
    ]);
    assert!(twice.is_err());
}

fn entries_of(files: Vec<(String, PathBuf)>) -> LauncherResult<(Vec<Entry>, Start)> {
    entries(
        &contents(files, None),
        vanilla(),
        &choices(Access::Everyone, Vec::new()),
        need(21, false),
    )
}

#[test]
fn paths_in_a_pack_are_relative_and_plain() {
    for good in [
        "a",
        "mods/a.jar",
        "world/region/r.0.0.mca",
        "libraries/a/b+c/d.jar",
    ] {
        assert!(layout::valid_path(good), "{good}");
    }
    for bad in [
        "", "/abs", "a/../b", "..", "a//b", "./a", "a\\b", "C:/x", "a\nb", "a/",
    ] {
        assert!(!layout::valid_path(bad), "{bad:?}");
    }
}

#[test]
fn a_world_goes_in_with_its_players_files_renamed() {
    let dir = tempfile::tempdir().unwrap();
    let save = dir.path().join("world");
    let owner = nick("Owner_1");
    let friend = nick("Friend");
    let own = uuid::Uuid::from_u128(7);
    for folder in [
        "playerdata",
        "advancements",
        "players/data",
        "players/advancements",
        "players/stats",
    ] {
        std::fs::create_dir_all(save.join(folder)).unwrap();
    }
    std::fs::create_dir_all(save.join("region")).unwrap();
    std::fs::write(save.join("level.dat"), b"level").unwrap();
    std::fs::write(save.join("session.lock"), b"lock").unwrap();
    std::fs::write(save.join("region/r.0.0.mca"), b"region").unwrap();
    let [
        owner_data,
        owner_adv,
        _,
        owner_new,
        owner_new_adv,
        owner_new_stats,
    ] = player_files(owner.offline_uuid());
    let friend_id = friend.offline_uuid();
    let [friend_data, friend_adv, _, friend_new, ..] = player_files(friend_id);
    for file in [
        &owner_data,
        &owner_adv,
        &friend_data,
        &friend_adv,
        &owner_new,
        &owner_new_adv,
        &owner_new_stats,
        &friend_new,
    ] {
        std::fs::write(save.join(file), b"p").unwrap();
    }
    let players = vec![
        Player {
            name: owner,
            uuid: Some(own),
            operator: true,
        },
        Player {
            name: friend,
            uuid: None,
            operator: false,
        },
    ];
    let renamed = renamed_player_files(None, &players);
    let (entries, _) = entries(
        &contents(Vec::new(), Some(Save { dir: save, renamed })),
        vanilla(),
        &choices(Access::Listed, players),
        need(21, false),
    )
    .unwrap();
    // The read-me lists that friend only: the owner's files have moved.
    let id = friend_id.hyphenated();
    assert_eq!(
        text(&entries, "README.txt"),
        format!("Read me\r\n\r\nFriends:\r\nFriend: {id}")
    );
    let [own_data, own_adv, _, own_new, own_new_adv, own_new_stats] = player_files(own);
    for path in [
        // A 26.1+ world's files go under the license UUID too.
        format!("world/{own_new}"),
        format!("world/{own_new_adv}"),
        format!("world/{own_new_stats}"),
        // A friend without a known license keeps the offline UUID there.
        format!("world/{friend_new}"),
        "world/level.dat".to_owned(),
        "world/region/r.0.0.mca".to_owned(),
        format!("world/{own_data}"),
        format!("world/{own_adv}"),
        "world/players/Friend.dat".to_owned(),
        // The friend's advancements stay under the old UUID: nothing reads them.
        format!("world/{friend_adv}"),
    ] {
        find(&entries, &path);
    }
    assert!(!entries.iter().any(|e| e.path == "world/session.lock"));
    for gone in [&owner_data, &owner_new, &owner_new_adv, &owner_new_stats] {
        assert!(!entries.iter().any(|e| e.path == format!("world/{gone}")));
    }
}

#[test]
fn the_owners_things_go_to_their_license_whatever_their_nick_is() {
    let owner = Owner {
        nick: nick("Fox_Nick"),
        license: nick("Real_Name"),
        uuid: uuid::Uuid::from_u128(7),
    };
    let player = |name: &str, uuid: Option<u128>| Player {
        name: nick(name),
        uuid: uuid.map(uuid::Uuid::from_u128),
        operator: uuid.is_some(),
    };
    let pairs = |players: &[Player]| renamed_player_files(Some(&owner), players);
    let own: Vec<(String, String)> = player_files(owner.nick.offline_uuid())
        .into_iter()
        .zip(player_files(owner.uuid))
        .collect();
    // Nobody is listed when everyone with a license may join.
    assert_eq!(pairs(&[]), own);
    // The license's own entry adds nothing, and a friend who has the license's
    // name as a nick here is not taken for the owner.
    assert_eq!(pairs(&[player("Real_Name", Some(7))]), own);
    assert_eq!(pairs(&[player("real_name", None)]), own);
    // Another friend's things still go by name.
    let with_friend = pairs(&[player("Friend", None)]);
    assert_eq!(with_friend.len(), own.len() + 1);
    assert_eq!(with_friend.last().unwrap().1, "players/Friend.dat");
}

#[test]
fn things_from_single_player_give_way_to_those_of_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let owner = Owner {
        nick: nick("Fox_Nick"),
        license: nick("Real_Name"),
        uuid: uuid::Uuid::from_u128(7),
    };
    let played = player_files(owner.nick.offline_uuid());
    let license = player_files(owner.uuid);
    // The inventory is under both; the statistics only under the license.
    for file in [&played[0], &license[0], &license[2]] {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"p").unwrap();
    }
    let sources = |access| -> Vec<(String, PathBuf)> {
        let save = Save {
            dir: dir.path().to_path_buf(),
            renamed: renamed_player_files(Some(&owner), &[]),
        };
        let (entries, _) = entries(
            &contents(Vec::new(), Some(save)),
            vanilla(),
            &choices(access, Vec::new()),
            need(21, false),
        )
        .unwrap();
        let mut found: Vec<_> = entries
            .into_iter()
            .filter_map(|e| match e.body {
                Body::File(from) if e.path.starts_with("world/") => Some((
                    e.path["world/".len()..].to_owned(),
                    from.strip_prefix(dir.path()).unwrap().to_path_buf(),
                )),
                _ => None,
            })
            .collect();
        found.sort();
        found
    };
    let mut moved = vec![
        (license[0].clone(), PathBuf::from(&played[0])),
        (license[2].clone(), PathBuf::from(&license[2])),
    ];
    moved.sort();
    assert_eq!(sources(Access::Everyone), moved);
    assert_eq!(sources(Access::Listed), moved);
    // Without licenses every file stays as it is.
    let offline = sources(Access::Offline);
    assert_eq!(offline.len(), 3);
    assert!(offline.iter().all(|(to, from)| Path::new(to) == from));
}

#[test]
fn an_owner_is_the_account_that_played_the_world() {
    use crate::storage::models::{AccountRecord, AccountsFile, LauncherAccountRecord, ProfileRef};
    let account = |id: u128, name: &str| AccountRecord {
        profile_id: uuid::Uuid::from_u128(id).simple().to_string(),
        profile_name: name.into(),
        vault_key: String::new(),
    };
    let played = |value: serde_json::Value| -> crate::worlds::players::Players {
        serde_json::from_value(value).unwrap()
    };
    let found = |accounts: &AccountsFile, record: Option<serde_json::Value>| {
        run::owner_of(accounts, record.map(played).as_ref())
            .map(|o| (o.nick.as_str().to_owned(), o.uuid.as_u128()))
    };
    let mut accounts = AccountsFile {
        launcher_account: Some(LauncherAccountRecord {
            id: "me".into(),
            nick: "Fox_Nick".into(),
            email_verified: true,
        }),
        ..Default::default()
    };
    assert_eq!(found(&accounts, None), None, "no license to give them to");
    accounts.accounts = vec![account(1, "First"), account(2, "Second")];
    assert_eq!(found(&accounts, None), Some(("Fox_Nick".into(), 1)));
    accounts.default_profile = Some(ProfileRef::Microsoft {
        id: accounts.accounts[1].profile_id.clone(),
    });
    assert_eq!(found(&accounts, None), Some(("Fox_Nick".into(), 2)));
    accounts.accounts.push(account(3, "Fox_Nick"));
    assert_eq!(found(&accounts, None), Some(("Fox_Nick".into(), 3)));
    // The game takes a name in any case as the same player.
    accounts.accounts[2].profile_name = "fox_nick".into();
    assert_eq!(found(&accounts, None), Some(("Fox_Nick".into(), 3)));
    // The files are under the nick the account last played the world with.
    let record = json!({"accounts": {"me": ["Old_Nick", 1], "other": ["Fox_Nick", 2]}});
    assert_eq!(found(&accounts, Some(record)), Some(("Old_Nick".into(), 2)));
    // Never played there, or held aside: the files under the nick are another's.
    for record in [
        json!({"accounts": {"other": ["Fox_Nick", 2]}}),
        json!({"accounts": {"other": ["Fox_Nick", 2]}, "held": {"me": ["Fox_Nick", 1]}}),
    ] {
        assert_eq!(found(&accounts, Some(record)), None);
    }
    accounts.launcher_account = None;
    assert_eq!(found(&accounts, None), None);
}

#[test]
fn a_zip_and_a_folder_are_written_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("server.jar");
    std::fs::write(&jar, b"server").unwrap();
    let entries = vec![
        Entry::file("server.jar", jar.clone()),
        Entry::script("start.sh", "#!/bin/sh\n".into()),
        Entry::bytes("a/b.txt", "b"),
    ];
    let zip_path = dir.path().join("pack.zip");
    let bytes = write_zip(&entries, &zip_path).unwrap();
    assert!(bytes > 0);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    assert_eq!(
        zip.by_name("start.sh").unwrap().unix_mode().unwrap() & 0o777,
        0o755
    );
    assert_eq!(
        zip.by_name("a/b.txt").unwrap().unix_mode().unwrap() & 0o777,
        0o644
    );

    let folder = dir.path().join("pack");
    write_folder(&entries, &folder).unwrap();
    assert_eq!(std::fs::read(folder.join("server.jar")).unwrap(), b"server");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(folder.join("start.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    assert!(
        write_folder(&entries, &folder).is_err(),
        "never over a folder"
    );

    // A file that went away fails the pack and leaves nothing behind.
    std::fs::remove_file(&jar).unwrap();
    assert!(write_zip(&entries, &dir.path().join("broken.zip")).is_err());
    assert!(write_folder(&entries, &dir.path().join("broken")).is_err());
    let left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        left.iter()
            .all(|n| !n.contains("tmp") && !n.starts_with("broken")),
        "{left:?}"
    );
}

#[test]
fn panels_are_told_what_to_start() {
    let choice = |kind, version: &str| LoaderChoice {
        kind,
        version: version.into(),
    };
    use super::run::panel_start;
    assert_eq!(panel_start(None, "1.21.1"), "server.jar");
    assert_eq!(
        panel_start(Some(&choice(LoaderKind::Fabric, "0.16.0")), "1.21.1"),
        "fabric-server-launch.jar"
    );
    assert_eq!(
        panel_start(Some(&choice(LoaderKind::Quilt, "0.26.0")), "1.20.1"),
        "quilt-server-launch.jar"
    );
    assert_eq!(
        panel_start(
            Some(&choice(LoaderKind::Forge, "1.12.2-14.23.5.2860")),
            "1.12.2"
        ),
        "forge-1.12.2-14.23.5.2860.jar"
    );
    assert_eq!(
        panel_start(Some(&choice(LoaderKind::Forge, "1.20.1-47.3.0")), "1.20.1"),
        "run.sh"
    );
    assert_eq!(
        panel_start(Some(&choice(LoaderKind::NeoForge, "21.1.238")), "1.21.1"),
        "run.sh"
    );
}

/// A game in the sandbox may link its `saves` elsewhere: no world is
/// offered from there.
#[cfg(unix)]
#[test]
fn worlds_are_offered_only_from_the_games_own_saves() {
    use crate::storage::paths::{DataRoot, InstanceId};
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let id = InstanceId::generate();
    let world = |saves: &Path, name: &str| {
        std::fs::create_dir_all(saves.join(name)).unwrap();
        std::fs::write(saves.join(name).join("level.dat"), b"x").unwrap();
    };
    let saves = root.game_dir(id).join("saves");
    world(&saves, "Mine");
    assert_eq!(
        run::saves_of(&root, id),
        [run::SaveChoice {
            folder: "Mine".into()
        }]
    );
    std::fs::remove_dir_all(&saves).unwrap();
    let other = tempfile::tempdir().unwrap();
    world(other.path(), "Secret world");
    std::os::unix::fs::symlink(other.path(), &saves).unwrap();
    assert!(run::saves_of(&root, id).is_empty());
    assert!(crate::worlds::saves::world_dir(&root.game_dir(id), "Secret world").is_err());
}

/// The start check listens on loopback: "No network" would refuse it its port, so the
/// check keeps only whether the source's sandbox is on.
#[test]
fn the_check_keeps_the_sandbox_but_never_closes_its_own_port() {
    for on in [false, true] {
        let record = run::check_sandbox(on);
        assert_eq!(record.on, on);
        assert!(!record.offline);
    }
}

/// `start.sh` reads early and beta Java builds ("25-ea") by their number.
#[cfg(unix)]
#[test]
fn start_sh_reads_early_java_builds() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let start = Start::Jar("server.jar".into());
    let sh = texts::start_sh(&start, need(21, false), 4096).unwrap();
    // Run only the Java check: the script stops before `exec`.
    let check = sh.split("exec ").next().unwrap().to_owned() + "echo fits\n";
    std::fs::write(dir.path().join("start.sh"), check).unwrap();
    for (version, fits) in [
        ("25-ea", true),
        ("21-beta", true),
        ("21.0.2", true),
        ("17-internal", false),
        ("1.8.0_402", false),
    ] {
        let java = dir.path().join("java");
        std::fs::write(
            &java,
            format!("#!/bin/sh\necho 'openjdk version \"{version}\" 2025-09-16' >&2\n"),
        )
        .unwrap();
        std::fs::set_permissions(&java, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = std::process::Command::new("sh")
            .arg(dir.path().join("start.sh"))
            .env("JAVA", &java)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), fits, "{version}: {out:?}");
    }
}
