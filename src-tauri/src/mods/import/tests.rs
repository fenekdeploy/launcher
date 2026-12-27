//! Bringing in from HMCL, PCL and the PvP clients, and names in any script
//! The folders are laid out as the launchers' own code writes them
//! (HMCL de39d2f, PCL CE 676a752, Lunar Client 3.4.9, Laby Launcher 3.1.21,
//! Dawn's Feather import 0.2.0), without any of their files.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Batch, Picked, copy, listed, places, read, read_all};
use crate::download::CancelToken;
use crate::loader::LoaderKind;
use crate::storage::paths::InstanceId;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn fabric_jar(minecraft: &str) -> Vec<u8> {
    use std::io::Write as _;
    let meta = json!({"schemaVersion": 1, "id": "x", "depends": {"minecraft": minecraft}});
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(meta.to_string().as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// A version file of a Fabric build.
fn fabric_version(id: &str, game: &str) -> Vec<u8> {
    json!({
        "id": id,
        "inheritsFrom": game,
        "libraries": [{"name": "net.fabricmc:fabric-loader:0.16.10"}]
    })
    .to_string()
    .into_bytes()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(
                    p.strip_prefix(dir)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    out.sort();
    out
}

fn copied(picked: &Picked, into: &Path) -> Vec<String> {
    let picked = listed(picked.clone()).unwrap();
    let game = tempfile::tempdir_in(into).unwrap().keep();
    copy(
        &picked,
        &game,
        InstanceId::generate(),
        &CancelToken::new(),
        &|_| {},
    )
    .unwrap();
    listing(&game)
}

type Row = (String, String, Option<String>, Option<LoaderKind>, bool);

fn rows(batch: &Batch) -> Vec<Row> {
    batch
        .picked
        .iter()
        .map(|p| {
            (
                p.found.format.to_owned(),
                p.found.name.clone(),
                p.found.game.clone(),
                p.found.loader,
                p.found.shared,
            )
        })
        .collect()
}

fn row(format: &str, name: &str, game: &str, loader: Option<LoaderKind>, shared: bool) -> Row {
    (
        format.to_owned(),
        name.to_owned(),
        Some(game.to_owned()),
        loader,
        shared,
    )
}

/// HMCL's game folder: an isolated Fabric build with a non-Latin name (the
/// older `hmclversion.cfg`), an isolated one in another script (HMCL 3.16's own
/// settings), and a vanilla build that plays in the shared folder.
fn hmcl(mc: &Path) {
    write(&mc.join("saves/共享世界/level.dat"), b"L");
    write(&mc.join("options.txt"), b"lang:zh_cn");
    write(&mc.join("screenshots/2026-11-16_10.00.00.png"), b"PNG");
    write(&mc.join("screenshots/notes.txt"), b"not a screenshot");
    write(&mc.join("accounts.json"), br#"{"token":"secret"}"#);
    let pack = mc.join("versions/1.20.1-Fabric 整合包");
    write(
        &pack.join("1.20.1-Fabric 整合包.json"),
        &fabric_version("1.20.1-Fabric 整合包", "1.20.1"),
    );
    write(&pack.join("1.20.1-Fabric 整合包.jar"), b"client");
    write(
        &pack.join("hmclversion.cfg"),
        br#"{"gameDirType":"VERSION_FOLDER","usesGlobal":false}"#,
    );
    write(&pack.join("mods/钠.jar"), &fabric_jar("1.20.1"));
    write(&pack.join("saves/我的世界/level.dat"), b"W");
    let thai = mc.join("versions/ม็อดแพ็ก");
    write(
        &thai.join("ม็อดแพ็ก.json"),
        &fabric_version("ม็อดแพ็ก", "1.21.4"),
    );
    write(
        &thai.join(".hmcl/config/instance-game-settings.json"),
        br#"{"overrideProperties":["runningDirectory","javaType"],"runningDirectory":""}"#,
    );
    write(&thai.join("config/a.toml"), b"a");
    let vanilla = mc.join("versions/1.21.4");
    write(&vanilla.join("1.21.4.json"), br#"{"id":"1.21.4"}"#);
    write(&vanilla.join("hmclversion.cfg"), br#"{"gameDirType":0}"#);
}

#[test]
fn hmcl_builds_come_with_their_isolation_and_names() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join("HMCL/.minecraft");
    hmcl(&mc);
    let batch = read_all(&mc).unwrap();
    assert_eq!(
        rows(&batch),
        [
            row(
                "hmcl",
                "1.20.1-Fabric 整合包",
                "1.20.1",
                Some(LoaderKind::Fabric),
                false
            ),
            row("hmcl", "ม็อดแพ็ก", "1.21.4", Some(LoaderKind::Fabric), false),
            row("hmcl", "1.21.4", "1.21.4", None, false),
        ]
    );
    assert_eq!(
        copied(&batch.picked[0], dir.path()),
        ["mods/钠.jar", "saves/我的世界/level.dat"]
    );
    assert_eq!(copied(&batch.picked[1], dir.path()), ["config/a.toml"]);
    // The shared folder: worlds, settings and screenshots, never accounts.
    assert_eq!(
        copied(&batch.picked[2], dir.path()),
        [
            "options.txt",
            "saves/共享世界/level.dat",
            "screenshots/2026-11-16_10.00.00.png"
        ]
    );
    // Its `versions` folder picked is the same.
    assert_eq!(rows(&read_all(&mc.join("versions")).unwrap()).len(), 3);
}

#[test]
fn builds_that_share_the_game_folder_say_so_the_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    write(&mc.join("saves/W/level.dat"), b"L");
    for (id, game) in [("old", "1.20.1"), ("new", "1.21.4")] {
        write(
            &mc.join(format!("versions/{id}/{id}.json")),
            &fabric_version(id, game),
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let batch = read_all(&mc).unwrap();
    let names: Vec<(&str, bool)> = batch
        .picked
        .iter()
        .map(|p| (p.found.name.as_str(), p.found.shared))
        .collect();
    assert_eq!(names, [("new", true), ("old", true)]);
    // No official launcher here and no marks: the game's own layout.
    assert!(batch.picked.iter().all(|p| p.found.format == "minecraft"));
}

#[test]
fn pcl_builds_come_without_its_extra_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    // PCL writes the official launcher's file with one profile of its own.
    write(
        &mc.join("launcher_profiles.json"),
        br#"{"profiles":{"PCL":{"name":"PCL","type":"latest-release","lastVersionId":"latest-release"}}}"#,
    );
    write(&mc.join("PCL/Log1.txt"), b"log");
    write(&mc.join("saves/W/level.dat"), b"L");
    let on = mc.join("versions/Пак");
    write(&on.join("Пак.json"), &fabric_version("Пак", "1.20.1"));
    write(
        &on.join("PCL/Setup.ini"),
        "VersionArgumentIndieV2:True\nVersionArgumentTitle:Пак\n".as_bytes(),
    );
    write(&on.join("mods/a.jar"), &fabric_jar("1.20.1"));
    let off = mc.join("versions/حزمة");
    write(&off.join("حزمة.json"), &fabric_version("حزمة", "1.21.1"));
    // The older flag: 2 is off, though the build has mods of its own.
    write(&off.join("PCL/Setup.ini"), b"VersionArgumentIndie:2\n");
    write(&off.join("mods/b.jar"), &fabric_jar("1.21.1"));
    let batch = read_all(&mc).unwrap();
    assert_eq!(
        rows(&batch),
        [
            row("pcl", "Пак", "1.20.1", Some(LoaderKind::Fabric), false),
            row("pcl", "حزمة", "1.21.1", Some(LoaderKind::Fabric), false),
        ]
    );
    assert_eq!(
        batch.picked[1].found.mods, 0,
        "it plays in the shared folder"
    );
}

#[test]
fn names_in_another_unicode_form_come_composed() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    // As macOS keeps file names: a short i as i and a combining breve.
    let id = "Мои\u{306} пак";
    write(
        &mc.join(format!("versions/{id}/{id}.json")),
        &fabric_version(id, "1.20.1"),
    );
    write(
        &mc.join(format!("versions/{id}/mods/a.jar")),
        &fabric_jar("1.20.1"),
    );
    let batch = read_all(&mc).unwrap();
    assert_eq!(batch.picked[0].found.name, "Мой пак");
}

// macOS keeps only names that are UTF-8 (APFS refuses others), so there the
// name cannot be made.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_name_that_is_not_text_keeps_the_build() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    // "整合包" in GBK, as an old Windows wrote it, read on Linux.
    let raw = std::ffi::OsStr::from_bytes(b"\xd5\xfb\xba\xcf\xb0\xfc");
    let build = mc.join("versions").join(raw);
    let mut file = raw.to_os_string();
    file.push(".json");
    write(&build.join(&file), &fabric_version("x", "1.20.1"));
    write(&build.join("mods/a.jar"), &fabric_jar("1.20.1"));
    let batch = read_all(&mc).unwrap();
    assert_eq!(batch.picked.len(), 1);
    assert_eq!(batch.picked[0].found.name, "Fabric 1.20.1");
    assert_eq!(copied(&batch.picked[0], dir.path()), ["mods/a.jar"]);
}

/// Lunar Client's folder and the usual game folder beside it.
fn lunar(home: &Path) -> PathBuf {
    let mc = home.join(".minecraft");
    write(&mc.join("saves/Мир/level.dat"), b"L");
    write(&mc.join("servers.dat"), b"S");
    write(&mc.join("options.txt"), b"key_key.attack:key.mouse.left");
    write(&mc.join("resourcepacks/Faithful.zip"), b"PK");
    write(&mc.join("screenshots/a.png"), b"PNG");
    // Another launcher's mods in the shared folder are not Lunar's.
    write(&mc.join("mods/forge-only.jar"), b"forge");
    let root = home.join(".lunarclient");
    write(&root.join("settings/launcher.json"), b"{}");
    write(&root.join("offline/multiver/lunar-prod.jar"), b"closed");
    let profile = root.join("profiles/lunar/1.21");
    write(
        &profile.join("profile.json"),
        &json!({
            "id": "x", "name": "1.21", "majorGameVersion": "1.21", "gameVersion": "1.21.4",
            "loaders": ["fabric"], "type": "lunar", "lunar": {"module": "fabric"}, "configVersion": 2
        })
        .to_string()
        .into_bytes(),
    );
    write(
        &profile.join("mods/fabric-1.21.4/sodium.jar"),
        &fabric_jar("1.21.4"),
    );
    write(
        &profile.join("mods/fabric-1.21.4/off.jar.disabled"),
        &fabric_jar("1.21.4"),
    );
    write(
        &profile.join("mods/fabric-1.20.4/old.jar"),
        &fabric_jar("1.20.4"),
    );
    // A profile of its own with a right-to-left name and a game folder chosen.
    let chosen = home.join("Lunar PvP");
    write(&chosen.join("saves/W/level.dat"), b"W");
    let own = root.join("profiles/user-modpack/pvp");
    write(
        &own.join("profile.json"),
        &json!({
            "id": "y", "name": "\u{202E}حزمة PvP", "majorGameVersion": "1.8", "gameVersion": "1.8.9",
            "type": "user-modpack", "lunar": {"module": "lunar"},
            "overrides": {"gameDirectory": chosen.to_str().unwrap()}
        })
        .to_string()
        .into_bytes(),
    );
    // Junk is not a profile.
    write(
        &root.join("profiles/lunar/broken/profile.json"),
        b"{not json",
    );
    write(
        &root.join("profiles/lunar/away/profile.json"),
        br#"{"gameVersion":"1.21.4","type":"lunar","overrides":{"gameDirectory":"../../etc"}}"#,
    );
    root
}

#[test]
fn lunar_profiles_bring_worlds_and_the_players_own_mods() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let root = lunar(&home);
    let batch = read_all(&root).unwrap();
    let found = rows(&batch);
    assert_eq!(found.len(), 3, "{found:?}");
    let fabric = batch
        .picked
        .iter()
        .find(|p| p.found.name == "Lunar 1.21.4")
        .unwrap();
    assert_eq!(fabric.found.loader, Some(LoaderKind::Fabric));
    assert_eq!(fabric.found.mods, 1);
    assert_eq!(fabric.found.left.client, 1);
    assert_eq!(
        copied(fabric, dir.path()),
        [
            "mods/off.jar.disabled",
            "mods/sodium.jar",
            "options.txt",
            "resourcepacks/Faithful.zip",
            "saves/Мир/level.dat",
            "screenshots/a.png",
            "servers.dat"
        ]
    );
    // The direction mark is out of its name; its own game folder is its.
    let own = batch
        .picked
        .iter()
        .find(|p| p.found.name == "حزمة PvP")
        .unwrap();
    assert_eq!(own.found.game.as_deref(), Some("1.8.9"));
    assert_eq!(own.found.loader, None);
    assert_eq!(copied(own, dir.path()), ["saves/W/level.dat"]);
    // A game folder that is not a whole path is the usual one.
    let away = batch
        .picked
        .iter()
        .filter(|p| p.found.name == "Lunar 1.21.4")
        .count();
    assert_eq!(away, 2);
}

#[test]
fn feather_brings_each_version_of_the_players_mods() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mc = dir.path().join("Games/Feather MC");
    write(&mc.join("saves/W/level.dat"), b"L");
    let root = data.join(".feather");
    write(
        &root.join("settings.json"),
        &json!({"mcPath": mc.to_str().unwrap(), "allocatedRamMb": 4096})
            .to_string()
            .into_bytes(),
    );
    write(&root.join("accounts.json"), br#"{"token":"secret"}"#);
    write(&root.join("mods/feather-mods.json"), b"{}");
    write(&root.join("user-mods/1.21.4/a.jar"), &fabric_jar("1.21.4"));
    write(&root.join("user-mods/1.20.1/b.jar"), &fabric_jar("1.20.1"));
    write(&root.join("user-mods/junk/c.jar"), &fabric_jar("1.20.1"));
    let batch = read_all(&root).unwrap();
    assert_eq!(
        rows(&batch),
        [
            row(
                "feather",
                "Feather 1.21.4",
                "1.21.4",
                Some(LoaderKind::Fabric),
                true
            ),
            row(
                "feather",
                "Feather 1.20.1",
                "1.20.1",
                Some(LoaderKind::Fabric),
                true
            ),
        ]
    );
    assert_eq!(
        copied(&batch.picked[0], dir.path()),
        ["mods/a.jar", "saves/W/level.dat"]
    );
}

#[test]
fn labymod_instances_come_without_its_addons() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mc = data.join(".minecraft");
    write(&mc.join("saves/W/level.dat"), b"L");
    write(&mc.join("labymod-neo/addons/voicechat.jar"), b"addon");
    write(
        &mc.join("labymod-neo/instances/4d3c2b1a/mods/lithium.jar"),
        &fabric_jar("1.21.4"),
    );
    let root = data.join("LabyMod");
    write(
        &root.join("instances.json"),
        &json!({"instances": [
            {"uid": "4d3c2b1a", "name": "سيرفر العرب", "type": "labymod", "labyModLoader": "fabric",
             "components": [{"uid": "net.minecraft", "version": "1.21.4"}]},
            {"uid": "../../escape", "name": "Bad", "components": []},
            {"uid": "5e", "name": "Bedrock", "type": "bedrock"},
            "junk"
        ]})
        .to_string()
        .into_bytes(),
    );
    let batch = read_all(&root).unwrap();
    assert_eq!(
        rows(&batch),
        [row(
            "labymod",
            "سيرفر العرب",
            "1.21.4",
            Some(LoaderKind::Fabric),
            false
        )]
    );
    assert_eq!(
        copied(&batch.picked[0], dir.path()),
        ["mods/lithium.jar", "saves/W/level.dat"]
    );
}

#[test]
fn labymod_on_the_game_alone_comes_over_as_labymod() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    write(&data.join(".minecraft/saves/W/level.dat"), b"L");
    let root = data.join("LabyMod");
    write(
        &root.join("instances.json"),
        &json!({"instances": [
            {"uid": "1a", "name": "Laby", "type": "labymod", "labyModLoader": "vanilla",
             "components": [{"uid": "net.minecraft", "version": "1.21.4"}]},
            {"uid": "2b", "name": "Old", "type": "labymod", "labyModLoader": "vanilla",
             "components": [{"uid": "net.minecraft", "version": "1.7.10"}]}
        ]})
        .to_string()
        .into_bytes(),
    );
    let batch = read_all(&root).unwrap();
    let laby = !crate::loader::labymod::game_versions().is_empty();
    assert_eq!(
        rows(&batch),
        [
            row(
                "labymod",
                "Laby",
                "1.21.4",
                laby.then_some(LoaderKind::LabyMod),
                true
            ),
            // No reviewed build for this game: the game alone.
            row("labymod", "Old", "1.7.10", None, true)
        ]
    );
}

#[test]
fn badlion_brings_the_usual_game_folder() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    write(&data.join(".minecraft/saves/W/level.dat"), b"L");
    write(&data.join(".minecraft/mods/a.jar"), &fabric_jar("1.8.9"));
    fs::create_dir_all(data.join("Badlion Client")).unwrap();
    let batch = read_all(&data.join("Badlion Client")).unwrap();
    assert_eq!(batch.picked.len(), 1);
    assert_eq!(batch.picked[0].found.format, "badlion");
    assert_eq!(copied(&batch.picked[0], dir.path()), ["saves/W/level.dat"]);
}

#[test]
fn a_game_folder_without_mods_is_brought_in() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    write(&mc.join("saves/W/level.dat"), b"L");
    write(&mc.join("options.txt"), b"x");
    let picked = read(&mc).unwrap();
    assert_eq!(picked.found.format, "folder");
    assert_eq!(
        copied(&picked, dir.path()),
        ["options.txt", "saves/W/level.dat"]
    );
}

#[test]
fn screenshots_are_pictures_of_a_bounded_size() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join("src");
    write(&mc.join("mods/a.jar"), &fabric_jar("1.20.1"));
    write(&mc.join("screenshots/a.PNG"), b"PNG");
    write(&mc.join("screenshots/run.exe"), b"MZ");
    write(&mc.join("screenshots/deep/b.png"), b"PNG");
    let large = fs::File::create(mc.join("screenshots/huge.png")).unwrap();
    large.set_len(64 * 1024 * 1024 + 1).unwrap();
    let picked = read(&mc).unwrap();
    assert_eq!(
        copied(&picked, dir.path()),
        ["mods/a.jar", "screenshots/a.PNG"]
    );
}

#[test]
fn the_usual_places_of_hmcl_pcl_and_the_pvp_clients_are_looked_in() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let home = dir.path().join("home");
    // HMCL is portable: its list names the game folder next to it.
    let portable = dir.path().join("Games/HMCL");
    hmcl(&portable.join(".minecraft"));
    write(
        &data.join(".hmcl/config/user-game-directories.json"),
        &json!({"_schema": "game-directories@1.0.0", "directories": [
            {"id": "a", "path": portable.to_str().unwrap()},
            {"id": "b", "path": "relative/one"},
            {"id": "c", "path": "/bad\u{0}path"}
        ]})
        .to_string()
        .into_bytes(),
    );
    // PCL CE's list: `name>path\|`.
    let pcl = dir.path().join("Games/PCL/.minecraft");
    write(
        &pcl.join("versions/P/P.json"),
        &fabric_version("P", "1.20.1"),
    );
    write(
        &pcl.join("versions/P/PCL/Setup.ini"),
        b"VersionArgumentIndieV2:True\n",
    );
    write(&pcl.join("versions/P/mods/a.jar"), &fabric_jar("1.20.1"));
    write(
        &data.join("PCLCE/config.v1.json"),
        &json!({"LaunchFolders": format!("游戏>{}|", pcl.to_str().unwrap())})
            .to_string()
            .into_bytes(),
    );
    lunar(&home);
    let labymod = data.join("LabyMod");
    write(
        &labymod.join("instances.json"),
        br#"{"instances":[{"uid":"a","name":"L","components":[{"uid":"net.minecraft","version":"1.21.4"}]}]}"#,
    );
    write(&data.join(".minecraft/saves/W/level.dat"), b"L");
    fs::create_dir_all(data.join("Badlion Client")).unwrap();
    let found: Vec<(&str, u32)> = places(Some(&data), Some(&home))
        .iter()
        .map(|p| (p.launcher, p.count))
        .collect();
    assert_eq!(
        found,
        [
            ("hmcl", 3),
            ("pcl", 1),
            ("lunar", 3),
            ("labymod", 1),
            ("badlion", 1)
        ],
    );
}

#[test]
fn junk_in_these_launchers_files_is_not_believed() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    let build = mc.join("versions/x");
    write(&build.join("x.json"), &fabric_version("x", "1.20.1"));
    // A flag file too large to read, a broken one, a chosen folder that is
    // not whole: no hint, so its own mods decide.
    write(&build.join("PCL/Setup.ini"), &vec![b'a'; 70 * 1024]);
    write(
        &build.join("hmclversion.cfg"),
        b"{\"gameDirType\":\"CUSTOM\",\"gameDir\":\"..\\\\..\"}",
    );
    write(&build.join("mods/a.jar"), &fabric_jar("1.20.1"));
    let other = mc.join("versions/y");
    write(&other.join("y.json"), b"{broken");
    let hidden = mc.join("versions/.hidden");
    write(
        &hidden.join(".hidden.json"),
        &fabric_version(".hidden", "1.20.1"),
    );
    let batch = read_all(&mc).unwrap();
    assert_eq!(
        rows(&batch),
        [row("pcl", "x", "1.20.1", Some(LoaderKind::Fabric), false)]
    );
    // An instance list of junk is no builds.
    let root = dir.path().join("LabyMod");
    write(&root.join("instances.json"), br#"{"instances":"nope"}"#);
    assert!(read_all(&root).is_err());
}

#[test]
fn accounts_files_are_never_named_in_the_code() {
    // The code that reads these launchers never names their sign-in files.
    let source = include_str!("clients.rs");
    for name in [
        "\"accounts.json\"",
        "\"profiles.json\"",
        "\"private\"",
        "\"user-accounts.json\"",
        "\"launcher_accounts.json\"",
    ] {
        assert!(!source.contains(name), "{name}");
    }
}

#[test]
fn local_mrpack_reads_index_overrides_and_client_overrides() {
    use std::io::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let archive_path = dir.path().join("MyPack.mrpack");
    let sha_sodium = "a".repeat(40);
    let sha_server = "b".repeat(40);
    let sha_missing = "c".repeat(40);
    let index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": "1.0.0",
        "name": "Cozy Craft",
        "dependencies": {
            "minecraft": "1.21.1",
            "fabric-loader": "0.16.9"
        },
        "files": [
            {
                "path": "mods/sodium.jar",
                "hashes": { "sha1": sha_sodium },
                "downloads": ["https://evil.example/sodium.jar"],
                "fileSize": 1234
            },
            {
                "path": "mods/server-only.jar",
                "hashes": { "sha1": sha_server },
                "env": { "client": "unsupported", "server": "required" },
                "fileSize": 500
            },
            {
                "path": "mods/extra.jar",
                "hashes": { "sha1": sha_missing },
                "fileSize": 2048
            },
            {
                "path": "../escape.exe",
                "hashes": { "sha1": "d".repeat(40) },
                "fileSize": 100
            }
        ]
    });

    {
        let file = fs::File::create(&archive_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("modrinth.index.json", opts).unwrap();
        zip.write_all(index.to_string().as_bytes()).unwrap();
        zip.start_file("overrides/config/a.toml", opts).unwrap();
        zip.write_all(b"from=overrides").unwrap();
        zip.start_file("client-overrides/config/a.toml", opts)
            .unwrap();
        zip.write_all(b"from=client").unwrap();
        zip.start_file("overrides/options.txt", opts).unwrap();
        zip.write_all(b"fov:0.5").unwrap();
        zip.finish().unwrap();
    }

    let picked = read(&archive_path).unwrap();
    assert_eq!(picked.found.format, "mrpack");
    assert_eq!(picked.found.name, "Cozy Craft");
    assert_eq!(picked.found.game.as_deref(), Some("1.21.1"));
    assert_eq!(picked.found.loader, Some(LoaderKind::Fabric));
    assert_eq!(picked.loader_hint.as_deref(), Some("0.16.9"));
    assert_eq!(picked.found.mods, 2);
    assert_eq!(picked.found.left_out, 1);
    assert_eq!(picked.mrpack_files.len(), 2);
    assert_eq!(picked.items.len(), 2);

    // scan_source includes mrpack_files with their SHA-1 for catalog pre-check.
    let scanned = super::report::scan_source(&picked);
    assert_eq!(scanned.len(), 2);
    assert_eq!(scanned[0].sha1.as_deref(), Some(sha_sodium.as_str()));

    // Unpacking copies overrides with client-overrides taking precedence.
    let game = dir.path().join("game");
    let cancel = CancelToken::new();
    let rep = copy(&picked, &game, InstanceId::generate(), &cancel, &|_| {}).unwrap();
    assert_eq!(rep.files, 2);
    assert_eq!(
        fs::read_to_string(game.join("config/a.toml")).unwrap(),
        "from=client"
    );
    assert_eq!(
        fs::read_to_string(game.join("options.txt")).unwrap(),
        "fov:0.5"
    );
}

#[tokio::test]
async fn mrpack_resolve_uses_catalog_queues_missing_and_blocks_harmful() {
    use super::mrpack;
    use crate::error::{LauncherError, LauncherResult};
    use crate::mods::{Catalog, FindState, Found as CatFound, Project, Version, VersionFile};
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;

    struct MockCatalog {
        found_map: HashMap<String, CatFound>,
        versions: HashMap<String, Version>,
        find_called: Mutex<Vec<String>>,
        fetch_called: Mutex<Vec<String>>,
    }

    impl Catalog for MockCatalog {
        async fn version(&self, id: &str) -> LauncherResult<Version> {
            self.versions
                .get(id)
                .cloned()
                .ok_or_else(|| LauncherError::invalid_input("missing version"))
        }
        async fn project(&self, _id: &str) -> LauncherResult<Project> {
            Err(LauncherError::invalid_input("unused"))
        }
        async fn versions(
            &self,
            _project: &str,
            _game: Option<&str>,
            _loader: Option<&str>,
        ) -> LauncherResult<Vec<Version>> {
            Ok(Vec::new())
        }
        async fn fetch(&self, id: &str) -> LauncherResult<()> {
            self.fetch_called.lock().unwrap().push(id.to_owned());
            Ok(())
        }
        async fn lookup(&self, hashes: &[String]) -> LauncherResult<Vec<CatFound>> {
            Ok(hashes
                .iter()
                .filter_map(|h| self.found_map.get(h).cloned())
                .collect())
        }
        async fn find(
            &self,
            files: &[(String, Option<u64>)],
        ) -> LauncherResult<Vec<(String, FindState)>> {
            self.find_called
                .lock()
                .unwrap()
                .extend(files.iter().map(|(h, _)| h.clone()));
            Ok(files
                .iter()
                .map(|(h, _)| (h.clone(), FindState::Searching))
                .collect())
        }
    }

    let sha_ok = "1".repeat(40);
    let sha_uncached = "2".repeat(40);
    let sha_held = "3".repeat(40);
    let sha_harmful = "4".repeat(40);
    let sha_missing = "5".repeat(40);
    let sha256_ok = "a".repeat(64);
    let url_ok = format!("https://files-mods.lapi.sh/f/{sha256_ok}/ok.jar");

    let mk_found = |hash: &str, vid: &str| CatFound {
        hash: hash.to_owned(),
        project_id: format!("p-{vid}"),
        version_id: vid.to_owned(),
        title: None,
        icon: None,
        version_number: Some("1.0".to_owned()),
        source: None,
        curseforge: None,
        held: false,
    };
    let mk_version = |vid: &str, file: VersionFile| Version {
        id: vid.to_owned(),
        project_id: format!("p-{vid}"),
        name: "1.0".to_owned(),
        number: "1.0".to_owned(),
        changelog: Vec::new(),
        channel: "release".to_owned(),
        published: 0,
        downloads: 0,
        saved: "all".to_owned(),
        games: vec!["1.21.1".to_owned()],
        loaders: vec!["fabric".to_owned()],
        files: vec![file],
        dependencies: Vec::new(),
        gone_at: None,
        source: None,
        phone: Vec::new(),
        phone_fail: Vec::new(),
        pc_only: Vec::new(),
        phone_risks: Vec::new(),
        native_targets: Vec::new(),
        incompatible_os: Vec::new(),
        native_compat: "ok",
        native_platforms: Vec::new(),
        pack_check: None,
    };

    let mut found_map = HashMap::new();
    found_map.insert(sha_ok.clone(), mk_found(&sha_ok, "v-ok"));
    found_map.insert(sha_uncached.clone(), mk_found(&sha_uncached, "v-uncached"));
    found_map.insert(sha_held.clone(), mk_found(&sha_held, "v-held"));
    found_map.insert(sha_harmful.clone(), mk_found(&sha_harmful, "v-harmful"));

    let mut versions = HashMap::new();
    versions.insert(
        "v-ok".to_owned(),
        mk_version(
            "v-ok",
            VersionFile {
                name: "ok.jar".to_owned(),
                size: 100,
                sha256: Some(sha256_ok.clone()),
                primary: true,
                url: Some(url_ok.clone()),
                held: false,
                checked: true,
                origin: None,
                manifests: None,
            },
        ),
    );
    versions.insert(
        "v-uncached".to_owned(),
        mk_version(
            "v-uncached",
            VersionFile {
                name: "uncached.jar".to_owned(),
                size: 200,
                sha256: None,
                primary: true,
                url: None,
                held: false,
                checked: false,
                origin: None,
                manifests: None,
            },
        ),
    );
    versions.insert(
        "v-held".to_owned(),
        mk_version(
            "v-held",
            VersionFile {
                name: "held.jar".to_owned(),
                size: 300,
                sha256: Some("b".repeat(64)),
                primary: true,
                url: Some(format!(
                    "https://files-mods.lapi.sh/f/{}/held.jar",
                    "b".repeat(64)
                )),
                held: true,
                checked: false,
                origin: None,
                manifests: None,
            },
        ),
    );
    versions.insert(
        "v-harmful".to_owned(),
        mk_version(
            "v-harmful",
            VersionFile {
                name: "harmful.jar".to_owned(),
                size: 400,
                sha256: Some("c".repeat(64)),
                primary: true,
                url: Some(format!(
                    "https://files-mods.lapi.sh/f/{}/harmful.jar",
                    "c".repeat(64)
                )),
                held: false,
                checked: false,
                origin: None,
                manifests: None,
            },
        ),
    );

    let catalog = MockCatalog {
        found_map,
        versions,
        find_called: Mutex::new(Vec::new()),
        fetch_called: Mutex::new(Vec::new()),
    };
    let harmful: HashSet<String> = [sha_harmful.clone()].into_iter().collect();
    let files = vec![
        mrpack::MrpackFile {
            path: "mods/ok.jar".to_owned(),
            sha1: Some(sha_ok),
            size: 100,
        },
        mrpack::MrpackFile {
            path: "mods/uncached.jar".to_owned(),
            sha1: Some(sha_uncached),
            size: 200,
        },
        mrpack::MrpackFile {
            path: "mods/held.jar".to_owned(),
            sha1: Some(sha_held),
            size: 300,
        },
        mrpack::MrpackFile {
            path: "mods/harmful.jar".to_owned(),
            sha1: Some(sha_harmful),
            size: 400,
        },
        mrpack::MrpackFile {
            path: "mods/missing.jar".to_owned(),
            sha1: Some(sha_missing.clone()),
            size: 500,
        },
    ];

    let dir = tempfile::tempdir().unwrap();
    let plan = mrpack::resolve(
        &catalog,
        dir.path(),
        InstanceId::generate(),
        &files,
        &harmful,
        &CancelToken::new(),
    )
    .await
    .unwrap();

    assert_eq!(plan.requests.len(), 1);
    assert_eq!(plan.requests[0].url.as_str(), url_ok);
    assert_eq!(plan.left_out, 4);
    assert_eq!(plan.queued_for_catalog, 1);
    assert_eq!(plan.requested_fetch, 1);
    assert_eq!(*catalog.find_called.lock().unwrap(), vec![sha_missing]);
    assert_eq!(*catalog.fetch_called.lock().unwrap(), vec!["v-uncached"]);
}
