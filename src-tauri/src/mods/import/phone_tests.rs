//! Bringing in from the phone launchers: PojavLauncher and Amethyst,
//! Zalith Launcher 2 and Fold Craft Launcher, laid out as their own code writes
//! them (Pojav b12ad04, Amethyst 166af61, Zalith 2 3ce5f90, FCL 2d9c6b8), without
//! any of their files.

use std::fs;
use std::path::Path;

use serde_json::json;

use super::read_all;
use crate::loader::LoaderKind;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn fabric_version(id: &str, game: &str) -> Vec<u8> {
    json!({
        "id": id,
        "inheritsFrom": game,
        "libraries": [{"name": "net.fabricmc:fabric-loader:0.16.10"}]
    })
    .to_string()
    .into_bytes()
}

type Row = (String, String, Option<String>, Option<LoaderKind>);

fn rows(mc: &Path) -> Vec<Row> {
    read_all(mc)
        .unwrap()
        .picked
        .iter()
        .map(|p| {
            (
                p.found.format.to_owned(),
                p.found.name.clone(),
                p.found.game.clone(),
                p.found.loader,
            )
        })
        .collect()
}

fn row(format: &str, name: &str, game: &str, loader: Option<LoaderKind>) -> Row {
    (
        format.to_owned(),
        name.to_owned(),
        Some(game.to_owned()),
        loader,
    )
}

#[test]
fn zalith_builds_come_with_their_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join("files/.minecraft");
    write(&mc.join("saves/Shared/level.dat"), b"L");
    let own = mc.join("versions/Выживание");
    write(
        &own.join("Выживание.json"),
        &fabric_version("Выживание", "1.21.1"),
    );
    write(
        &own.join("ZalithLauncher/version.config"),
        br#"{"isolationType":"ENABLE","renderer":"x"}"#,
    );
    write(&own.join("options.txt"), b"lang:ru_ru");
    let shared = mc.join("versions/1.21.4");
    write(&shared.join("1.21.4.json"), br#"{"id":"1.21.4"}"#);
    write(
        &shared.join("ZalithLauncher/version.config"),
        br#"{"isolationType":"DISABLE"}"#,
    );
    let batch = read_all(&mc).unwrap();
    assert_eq!(
        rows(&mc),
        [
            row("zalith", "Выживание", "1.21.1", Some(LoaderKind::Fabric)),
            row("zalith", "1.21.4", "1.21.4", None),
        ]
    );
    assert!(batch.picked[0].path.ends_with("versions/Выживание"));
    assert!(batch.picked[1].path.ends_with(".minecraft"));
}

#[test]
fn zalith_builds_following_the_global_choice_play_in_their_own_folder_when_they_have_one() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    let build = mc.join("versions/Pack");
    write(&build.join("Pack.json"), &fabric_version("Pack", "1.20.1"));
    write(
        &build.join("ZalithLauncher/version.config"),
        br#"{"isolationType":"FOLLOW_GLOBAL"}"#,
    );
    write(&build.join("mods/a.jar"), b"jar");
    let batch = read_all(&mc).unwrap();
    assert_eq!(batch.picked.len(), 1);
    assert!(batch.picked[0].path.ends_with("versions/Pack"));
}

#[test]
fn fcl_builds_come_with_their_own_choice_only_when_not_global() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    let own = mc.join("versions/Tech");
    write(&own.join("Tech.json"), &fabric_version("Tech", "1.20.1"));
    write(
        &own.join("fclversion.cfg"),
        br#"{"usesGlobal":false,"isolateGameDir":true}"#,
    );
    write(&own.join("options.txt"), b"lang:ru_ru");
    write(&mc.join("options.txt"), b"lang:ru_ru");
    let global = mc.join("versions/Plain");
    write(&global.join("Plain.json"), br#"{"id":"1.21.4"}"#);
    // Its own choice says isolated, but it follows the global one: no mods
    // or worlds of its own, so it plays in the shared folder.
    write(
        &global.join("fclversion.cfg"),
        br#"{"usesGlobal":true,"isolateGameDir":true}"#,
    );
    let batch = read_all(&mc).unwrap();
    let formats: Vec<&str> = batch.picked.iter().map(|p| p.found.format).collect();
    assert_eq!(formats, ["fcl", "fcl"]);
    assert!(batch.picked[0].path.ends_with("versions/Tech"));
    assert!(batch.picked[1].path.ends_with(".minecraft"));
}

#[test]
fn pojav_modpacks_play_in_custom_instances_beside_minecraft() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("files");
    let mc = home.join(".minecraft");
    write(
        &mc.join("versions/fabric-loader-0.16.10-1.21.1/fabric-loader-0.16.10-1.21.1.json"),
        &fabric_version("fabric-loader-0.16.10-1.21.1", "1.21.1"),
    );
    write(&home.join("custom_instances/Survival/mods/a.jar"), b"jar");
    write(
        &home.join("custom_instances/Survival/saves/W/level.dat"),
        b"W",
    );
    write(
        &mc.join("launcher_profiles.json"),
        json!({"profiles": {
            "a": {"name": "Survival", "lastVersionId": "fabric-loader-0.16.10-1.21.1",
                  "gameDir": "./custom_instances/Survival"},
        }})
        .to_string()
        .as_bytes(),
    );
    let batch = read_all(&mc).unwrap();
    let survival = batch
        .picked
        .iter()
        .find(|p| p.found.name == "Survival")
        .unwrap();
    assert!(survival.path.ends_with("custom_instances/Survival"));
    assert_eq!(survival.found.game.as_deref(), Some("1.21.1"));
    assert_eq!(survival.found.loader, Some(LoaderKind::Fabric));
}

#[test]
fn junk_in_the_phone_launchers_files_is_not_believed() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    let build = mc.join("versions/Junk");
    write(&build.join("Junk.json"), br#"{"id":"1.21.4"}"#);
    write(&build.join("ZalithLauncher/version.config"), &[0xff; 64]);
    write(
        &build.join("fclversion.cfg"),
        b"{\"usesGlobal\":false,\"isolateGameDir\":\"yes\"}",
    );
    write(&mc.join("options.txt"), b"lang:ru_ru");
    let batch = read_all(&mc).unwrap();
    assert_eq!(batch.picked.len(), 1);
    // Neither file says anything: no mods or worlds of its own, so shared.
    assert!(batch.picked[0].path.ends_with(".minecraft"));
}
