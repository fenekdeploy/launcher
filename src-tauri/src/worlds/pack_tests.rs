use std::collections::{HashMap, HashSet};

use serde_json::json;

use super::*;
use crate::mods::{Found, Version};
use crate::worlds::properties::WorldSettings;
use crate::worlds::world;

fn id(n: u8) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn fabric_jar(id: &str, environment: Option<&str>) -> Vec<u8> {
    let mut meta = json!({"schemaVersion": 1, "id": id, "version": "1.0"});
    if let Some(environment) = environment {
        meta["environment"] = environment.into();
    }
    zip_of(&[("fabric.mod.json", meta.to_string().as_bytes())])
}

fn sha256_of(bytes: &[u8]) -> String {
    hex::encode(sha2::Sha256::digest(bytes))
}

fn sha1_of(bytes: &[u8]) -> String {
    use sha1::Digest as _;
    hex::encode(sha1::Sha1::digest(bytes))
}

/// The catalog: files by SHA-256 and the sides of their projects.
#[derive(Default)]
struct Fake {
    files: HashMap<String, (String, String)>,
    projects: HashMap<String, Project>,
    /// Version numbers by SHA-256; the fifth mod's is not shown.
    numbers: HashMap<String, String>,
    /// SHA-256s the catalog knows but holds for a check.
    held: HashSet<String>,
    /// SHA-1s it was asked to look for.
    asked: std::sync::Mutex<Vec<String>>,
}

impl Fake {
    fn add(&mut self, n: u8, bytes: &[u8], client: &str, server: &str) {
        self.files.insert(sha256_of(bytes), (id(n), id(n + 100)));
        if n != 5 {
            self.numbers.insert(sha256_of(bytes), format!("{n}.0"));
        }
        let project = Project::of_json(&json!({
            "id": id(n), "kind": "mod", "title": format!("Mod {n}"),
            "clientSide": client, "serverSide": server,
        }))
        .unwrap();
        self.projects.insert(id(n), project);
    }
}

fn not_found() -> LauncherError {
    // Not a message of the launcher's: kept out of the language catalogs.
    let text = "Not in the catalog.";
    LauncherError::new(ErrorCode::InvalidInput, text)
}

impl Catalog for Fake {
    async fn version(&self, _id: &str) -> LauncherResult<Version> {
        Err(not_found())
    }

    async fn project(&self, id: &str) -> LauncherResult<Project> {
        self.projects.get(id).cloned().ok_or_else(not_found)
    }

    async fn versions(
        &self,
        _project: &str,
        _game: Option<&str>,
        _loader: Option<&str>,
    ) -> LauncherResult<Vec<Version>> {
        Ok(Vec::new())
    }

    async fn fetch(&self, _id: &str) -> LauncherResult<()> {
        Ok(())
    }

    async fn lookup(&self, hashes: &[String]) -> LauncherResult<Vec<Found>> {
        Ok(hashes
            .iter()
            .filter_map(|h| {
                let (project_id, version_id) = self.files.get(h)?.clone();
                Some(Found {
                    hash: h.clone(),
                    title: self.projects.get(&project_id).map(|p| p.title.clone()),
                    version_number: self.numbers.get(h).cloned(),
                    project_id,
                    version_id,
                    held: self.held.contains(h),
                    ..Found::default()
                })
            })
            .collect())
    }

    async fn find(
        &self,
        files: &[(String, Option<u64>)],
    ) -> LauncherResult<Vec<(String, crate::mods::FindState)>> {
        let mut asked = self.asked.lock().unwrap();
        asked.extend(files.iter().map(|(sha1, _)| sha1.clone()));
        Err(not_found())
    }
}

fn fabric() -> LoaderChoice {
    LoaderChoice {
        kind: LoaderKind::Fabric,
        version: "0.17.2".into(),
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    root: DataRoot,
    game: PathBuf,
    catalog: Fake,
    jars: HashMap<&'static str, Vec<u8>>,
}

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// An installation with a mod for each side, a library the catalog places,
/// settings, and what a world never takes.
fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let game = dir.path().join("game");
    let mut jars = HashMap::new();
    jars.insert("fabric-api.jar", fabric_jar("fabric-api", Some("*")));
    jars.insert("sodium.jar", fabric_jar("sodium", Some("client")));
    jars.insert("ledger.jar", fabric_jar("ledger", Some("server")));
    jars.insert("library.jar", zip_of(&[("a.class", b"x")]));
    jars.insert("minimap.jar", fabric_jar("minimap", None));
    let mut catalog = Fake::default();
    catalog.add(1, &jars["fabric-api.jar"], "required", "required");
    // The jar says client: it wins over the catalog.
    catalog.add(2, &jars["sodium.jar"], "required", "required");
    catalog.add(3, &jars["ledger.jar"], "unsupported", "required");
    catalog.add(4, &jars["library.jar"], "unknown", "unknown");
    catalog.add(5, &jars["minimap.jar"], "required", "unsupported");
    for (name, bytes) in &jars {
        put(&game.join("mods").join(name), bytes);
    }
    put(
        &game.join("mods/fenekskins-fabric-1.21.1-0.3.0.jar"),
        b"ours",
    );
    put(&game.join("mods/old.jar.disabled"), b"off");
    put(&game.join("mods/1.21.1/nested.jar"), b"not loaded");
    put(&game.join("config/sodium.json"), b"{\"fps\":1}");
    put(&game.join("config/tool.exe"), b"MZ");
    put(&game.join("options.txt"), b"fov:1");
    put(&game.join("saves/Home/level.dat"), b"home");
    put(&game.join("resourcepacks/look.zip"), b"look");
    Setup {
        _dir: dir,
        root,
        game,
        catalog,
        jars,
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn file<'a>(pack: &'a WorldPack, path: &str) -> &'a PackFile {
    pack.files.iter().find(|f| f.path == path).unwrap()
}

#[tokio::test]
async fn a_generation_takes_catalog_mods_with_their_sides_and_the_settings() {
    let s = setup();
    let built = build(
        &s.catalog,
        &HashSet::new(),
        &s.game,
        &fabric(),
        Settings::Kept,
    )
    .await
    .unwrap();
    let pack = &built.pack;
    assert_eq!((pack.generation, &pack.loader), (1, &fabric()));
    let mut paths: Vec<&str> = pack.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "config/sodium.json",
            "mods/fabric-api.jar",
            "mods/ledger.jar",
            "mods/library.jar",
            "mods/minimap.jar",
            "mods/sodium.jar",
        ]
    );
    let side = |path| {
        let f = file(pack, path);
        (f.side, f.side_from)
    };
    assert_eq!(side("mods/sodium.jar"), (Side::Client, SideFrom::Jar));
    assert_eq!(side("mods/ledger.jar"), (Side::Server, SideFrom::Jar));
    assert_eq!(side("mods/fabric-api.jar"), (Side::Both, SideFrom::Catalog));
    assert_eq!(side("mods/minimap.jar"), (Side::Client, SideFrom::Catalog));
    assert_eq!(side("mods/library.jar"), (Side::Both, SideFrom::Default));
    assert_eq!(side("config/sodium.json"), (Side::Both, SideFrom::Default));
    let api = file(pack, "mods/fabric-api.jar");
    assert_eq!(api.project_id.as_deref(), Some(id(1).as_str()));
    assert_eq!(api.sha1.as_str(), sha1_of(&s.jars["fabric-api.jar"]));
    assert_eq!(api.sha512.len(), 128);
    assert_eq!(file(pack, "config/sodium.json").project_id, None);
}

#[tokio::test]
async fn a_mod_the_catalog_lacks_or_holds_back_stops_the_world() {
    let s = setup();
    put(&s.game.join("mods/handmade.jar"), b"mine");
    let error = build(
        &s.catalog,
        &HashSet::new(),
        &s.game,
        &fabric(),
        Settings::Kept,
    )
    .await
    .err()
    .unwrap();
    let error = LauncherError::from(error);
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(
        error.message,
        "These mods are not in the catalog: handmade.jar. Add them with a link on the Mods tab, or remove them from the installation."
    );
    fs::remove_file(s.game.join("mods/handmade.jar")).unwrap();

    let harmful: HashSet<String> = [sha1_of(&s.jars["minimap.jar"])].into();
    let error = build(&s.catalog, &harmful, &s.game, &fabric(), Settings::Kept)
        .await
        .err()
        .map(LauncherError::from)
        .unwrap();
    assert!(
        error.message.contains("harmful: minimap.jar."),
        "{}",
        error.message
    );
}

/// The error a generation of these jars gets on `minecraft` and `loader`,
/// each jar its own catalog project named `Mod <n>`.
async fn checked(
    jars: &[(&str, Vec<u8>)],
    minecraft: &str,
    loader: LoaderChoice,
) -> Option<LauncherError> {
    let dir = tempfile::tempdir().unwrap();
    let mut catalog = Fake::default();
    for (n, (name, bytes)) in (10u8..).zip(jars) {
        put(&dir.path().join("mods").join(name), bytes);
        catalog.add(n, bytes, "required", "required");
    }
    let built = build(
        &catalog,
        &HashSet::new(),
        dir.path(),
        &loader,
        Settings::Kept,
    )
    .await
    .unwrap();
    check_server(&catalog, &built, minecraft).await.err()
}

fn fabric_needing(id: &str, depends: Value, environment: &str) -> Vec<u8> {
    let meta = json!({"schemaVersion": 1, "id": id, "version": "1.0",
        "environment": environment, "depends": depends});
    zip_of(&[("fabric.mod.json", meta.to_string().as_bytes())])
}

#[tokio::test]
async fn a_server_mod_that_says_it_does_not_start_stops_the_world() {
    // The installation of the other tests: nothing any jar needs is missing.
    let s = setup();
    let built = build(
        &s.catalog,
        &HashSet::new(),
        &s.game,
        &fabric(),
        Settings::Kept,
    )
    .await
    .unwrap();
    check_server(&s.catalog, &built, "1.21.1").await.unwrap();

    let newer = fabric_needing("lithium", json!({"fabricloader": ">=0.18.0"}), "*");
    let error = checked(&[("lithium.jar", newer.clone())], "1.21.1", fabric())
        .await
        .unwrap();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(
        error.message,
        "Mod 10 needs Fabric Loader 0.18.0 or newer, but the world has 0.17.2. Pick an older release of Mod 10 or remove it."
    );
    let missing = fabric_needing("appleskin", json!({"fabric-api": "*"}), "*");
    assert_eq!(
        checked(&[("appleskin.jar", missing.clone())], "1.21.1", fabric())
            .await
            .unwrap()
            .message,
        "Mod 10 needs Fabric API, which isn’t in the world. Add it to the installation or remove Mod 10, then update the world’s mods."
    );
    let game = fabric_needing("old", json!({"minecraft": "~1.20.1"}), "*");
    assert!(
        checked(&[("old.jar", game)], "1.21.1", fabric())
            .await
            .unwrap()
            .message
            .starts_with(
                "Mod 10 is made for a different Minecraft version, but the world is on 1.21.1."
            )
    );
    // With what it needs, it starts; a client mod is not on the server.
    let api = fabric_needing("fabric-api", json!({}), "*");
    assert!(
        checked(
            &[("appleskin.jar", missing), ("fabric-api.jar", api)],
            "1.21.1",
            fabric()
        )
        .await
        .is_none()
    );
    let client = fabric_needing("menus", json!({"fabricloader": ">=0.18.0"}), "client");
    assert!(
        checked(&[("menus.jar", client)], "1.21.1", fabric())
            .await
            .is_none()
    );
    // What cannot be told passes: a jar that is no mod, a version of its own.
    let own = fabric_needing("own", json!({"fabricloader": ">=${loader}"}), "*");
    assert!(
        checked(
            &[
                ("library.jar", zip_of(&[("a.class", b"x")])),
                ("own.jar", own)
            ],
            "1.21.1",
            fabric()
        )
        .await
        .is_none()
    );

    // JEI's release for 1.21 on 1.21's newest NeoForge, as its jar says it.
    let toml = r#"modLoader="javafml"
loaderVersion="[4,)"
license="MIT"
[[mods]]
modId="jei"
version="19.64.0.455"
[[dependencies.jei]]
modId="neoforge"
type="required"
versionRange="[21.1.238,)"
side="BOTH"
[[dependencies.jei]]
modId="minecraft"
type="required"
versionRange="[1.21,1.21.1]"
side="BOTH"
"#;
    let jei = zip_of(&[("META-INF/neoforge.mods.toml", toml.as_bytes())]);
    let neoforge = LoaderChoice {
        kind: LoaderKind::NeoForge,
        version: "21.0.167".into(),
    };
    assert_eq!(
        checked(&[("jei-19.64.0.455.jar", jei.clone())], "1.21", neoforge)
            .await
            .unwrap()
            .message,
        "Mod 10 needs NeoForge 21.1.238 or newer, but the world has 21.0.167. Pick an older release of Mod 10 or remove it."
    );
    let fits = LoaderChoice {
        kind: LoaderKind::NeoForge,
        version: "21.1.238".into(),
    };
    assert!(
        checked(&[("jei-19.64.0.455.jar", jei)], "1.21.1", fits)
            .await
            .is_none()
    );
    // Forge's version is the game's and the loader's: the loader's counts.
    let forge_toml = r#"modLoader="javafml"
loaderVersion="[47,)"
license="MIT"
[[mods]]
modId="tool"
version="1.0"
[[dependencies.tool]]
modId="forge"
mandatory=true
versionRange="[47.4,)"
ordering="NONE"
side="BOTH"
"#;
    let tool = zip_of(&[("META-INF/mods.toml", forge_toml.as_bytes())]);
    let forge = |version: &str| LoaderChoice {
        kind: LoaderKind::Forge,
        version: version.into(),
    };
    assert!(
        checked(
            &[("tool.jar", tool.clone())],
            "1.20.1",
            forge("1.20.1-47.4.0")
        )
        .await
        .is_none()
    );
    assert!(
        checked(&[("tool.jar", tool)], "1.20.1", forge("1.20.1-47.3.0"))
            .await
            .unwrap()
            .message
            .starts_with("Mod 10 needs Forge 47.4 or newer, but the world has 47.3.0.")
    );
}

fn made(s: &Setup) -> WorldFile {
    world::create(&s.root, "Modded", "1.21.1", WorldSettings::default()).unwrap()
}

async fn stored(s: &Setup) -> (WorldFile, WorldPack) {
    let world = made(s);
    let built = build(
        &s.catalog,
        &HashSet::new(),
        &s.game,
        &fabric(),
        Settings::Kept,
    )
    .await
    .unwrap();
    let pack = store(&s.root, &world, built).unwrap();
    let mut world = world;
    world.pack = Some(pack.clone());
    world::save(&s.root, &world).unwrap();
    (world, pack)
}

#[tokio::test]
async fn the_server_gets_exactly_its_mods_and_keeps_its_own_settings() {
    let s = setup();
    let (world, pack) = stored(&s).await;
    for f in &pack.files {
        let kept = s.root.world_pack_dir(world.id).join(f.sha256.as_str());
        assert_eq!(sha256_of(&fs::read(kept).unwrap()), f.sha256.as_str());
    }
    let server = s.root.world_server_dir(world.id);
    put(&server.join("mods/stray.jar"), b"left over");
    fs::create_dir_all(server.join("mods/.fabric")).unwrap();
    place_server(&s.root, &world).unwrap();
    assert_eq!(
        names(&server.join("mods")),
        [".fabric", "fabric-api.jar", "ledger.jar", "library.jar"]
    );
    assert_eq!(
        fs::read(server.join("mods/fabric-api.jar")).unwrap(),
        s.jars["fabric-api.jar"]
    );
    assert_eq!(
        fs::read(server.join("config/sodium.json")).unwrap(),
        b"{\"fps\":1}"
    );

    // What the server changed in its settings stays; a changed mod does not.
    fs::write(server.join("config/sodium.json"), b"{\"fps\":2}").unwrap();
    fs::write(server.join("mods/ledger.jar"), b"swapped").unwrap();
    place_server(&s.root, &world).unwrap();
    assert_eq!(
        fs::read(server.join("config/sodium.json")).unwrap(),
        b"{\"fps\":2}"
    );
    assert_eq!(
        fs::read(server.join("mods/ledger.jar")).unwrap(),
        s.jars["ledger.jar"]
    );

    // A server-only mod the owner turned off after crashes stays out;
    // a mod guests need too is never taken.
    assert_eq!(
        server_only_jar(&world, "Ledger").as_deref(),
        Some("ledger.jar")
    );
    assert_eq!(server_only_jar(&world, "fabric-api"), None);
    assert_eq!(server_only_jar(&world, ""), None);
    // A received world may keep only its own server-only jars off, each once.
    let kept = world.pack.as_ref();
    assert!(server_off_fits(kept, &[]));
    assert!(server_off_fits(kept, &["ledger.jar".to_owned()]));
    assert!(!server_off_fits(kept, &["fabric-api.jar".to_owned()]));
    assert!(!server_off_fits(
        kept,
        &["ledger.jar".to_owned(), "ledger.jar".to_owned()]
    ));
    assert!(!server_off_fits(kept, &["../x".to_owned()]));
    assert!(!server_off_fits(None, &["ledger.jar".to_owned()]));
    let mut off = world.clone();
    off.server_off.push("ledger.jar".to_owned());
    place_server(&s.root, &off).unwrap();
    assert_eq!(
        names(&server.join("mods")),
        [".fabric", "fabric-api.jar", "library.jar"]
    );
    assert!(world_mods(&s.root, &off).iter().any(|m| m.off));
    place_server(&s.root, &world).unwrap();

    // A damaged copy is never put in place.
    let api = file(&pack, "mods/fabric-api.jar");
    fs::write(
        s.root.world_pack_dir(world.id).join(api.sha256.as_str()),
        b"bad",
    )
    .unwrap();
    fs::remove_file(server.join("mods/fabric-api.jar")).unwrap();
    assert_eq!(
        place_server(&s.root, &world).unwrap_err().code,
        ErrorCode::RepairRequired
    );
    assert!(!server.join("mods/fabric-api.jar").exists());
}

#[tokio::test]
async fn the_hosts_game_gets_the_client_mods_beside_the_skins_mod() {
    let s = setup();
    let (world, _) = stored(&s).await;
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("room");
    put(
        &game.join("mods/fenekskins-fabric-1.21.1-0.3.0.jar"),
        b"ours",
    );
    put(&game.join("mods/other.jar"), b"not the room's");
    put(&game.join("options.txt"), b"guest's own");
    place_client(&s.root, &world, &game).unwrap();
    assert_eq!(
        names(&game.join("mods")),
        [
            "fabric-api.jar",
            "fenekskins-fabric-1.21.1-0.3.0.jar",
            "library.jar",
            "minimap.jar",
            "sodium.jar"
        ]
    );
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"guest's own");
    assert!(game.join("config/sodium.json").is_file());
}

#[tokio::test]
async fn a_tampered_record_is_refused_before_any_file_moves() {
    let s = setup();
    let (mut world, _) = stored(&s).await;
    let server = s.root.world_server_dir(world.id);
    let pack = world.pack.as_mut().unwrap();
    pack.files[0].path = "../outside.jar".into();
    assert_eq!(
        place_server(&s.root, &world).unwrap_err().code,
        ErrorCode::RepairRequired
    );
    assert!(!server.join("mods").exists());
    for path in ["mods/run.exe", "config/x.jar", "saves/x/level.dat", ""] {
        let pack = world.pack.as_mut().unwrap();
        pack.files[0].path = path.into();
        assert!(place_server(&s.root, &world).is_err(), "{path}");
    }
    // A link where a settings folder should be.
    #[cfg(unix)]
    {
        let (world, _) = stored(&s).await;
        let server = s.root.world_server_dir(world.id);
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), server.join("config")).unwrap();
        assert!(place_server(&s.root, &world).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}

#[tokio::test]
async fn the_generation_is_a_mrpack_with_sides_and_catalog_downloads() {
    let s = setup();
    let (world, pack) = stored(&s).await;
    let path = s.root.world_pack_dir(world.id).join("generation-1.mrpack");
    let bytes = fs::read(&path).unwrap();
    assert_eq!(
        pack.archive_sha256.as_ref().unwrap().as_str(),
        sha256_of(&bytes)
    );
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut entries: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        ["modrinth.index.json", "overrides/config/sodium.json"]
    );
    let mut text = String::new();
    zip.by_name("modrinth.index.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let index: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        index["dependencies"],
        json!({"minecraft": "1.21.1", "fabric-loader": "0.17.2"})
    );
    let entry = |name: &str| {
        index["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        entry("mods/sodium.jar")["env"],
        json!({"client": "required", "server": "unsupported"})
    );
    assert_eq!(
        entry("mods/ledger.jar")["env"],
        json!({"client": "unsupported", "server": "required"})
    );
    let api = entry("mods/fabric-api.jar");
    let sha = sha256_of(&s.jars["fabric-api.jar"]);
    assert_eq!(
        api["downloads"],
        json!([
            format!("https://cdn-mods.lapi.sh/f/{sha}"),
            format!("https://files-mods.lapi.sh/f/{sha}")
        ])
    );
    assert_eq!(api["hashes"]["sha1"], sha1_of(&s.jars["fabric-api.jar"]));
    assert_eq!(index["files"].as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn a_worlds_mods_are_named_by_the_catalog_or_their_jars() {
    let s = setup();
    let (world, _) = stored(&s).await;
    let shown = |world: &WorldFile| -> Vec<(String, Option<String>, Side)> {
        world_mods(&s.root, world)
            .into_iter()
            .map(|m| (m.name, m.version, m.side))
            .collect()
    };
    let v = |n: &str| Some(n.to_owned());
    // The catalog's titles and numbers; the fifth number comes from its jar.
    assert_eq!(
        shown(&world),
        [
            ("Mod 1".to_owned(), v("1.0"), Side::Both),
            ("Mod 2".to_owned(), v("2.0"), Side::Client),
            ("Mod 3".to_owned(), v("3.0"), Side::Server),
            ("Mod 4".to_owned(), v("4.0"), Side::Both),
            ("Mod 5".to_owned(), v("1.0"), Side::Client),
        ]
    );
    let first = &world_mods(&s.root, &world)[0];
    assert_eq!(first.project_id.as_deref(), Some(id(1).as_str()));

    // A generation made before the catalog's words were kept: file names,
    // and the versions their jars give.
    let mut older = world.clone();
    for f in &mut older.pack.as_mut().unwrap().files {
        f.title = None;
        f.version_number = None;
    }
    let names: Vec<(String, Option<String>)> =
        shown(&older).into_iter().map(|(n, v, _)| (n, v)).collect();
    assert_eq!(
        names,
        [
            ("fabric-api".to_owned(), v("1.0")),
            ("ledger".to_owned(), v("1.0")),
            ("library".to_owned(), None),
            ("minimap".to_owned(), v("1.0")),
            ("sodium".to_owned(), v("1.0")),
        ]
    );
    // A jar missing from the world's files gives no version.
    fs::remove_dir_all(s.root.world_pack_dir(world.id)).unwrap();
    assert!(shown(&older).iter().all(|(_, v, _)| v.is_none()));
    // A world without mods has none.
    assert!(world_mods(&s.root, &made(&s)).is_empty());
}

#[tokio::test]
async fn the_room_pack_holds_the_client_side_and_what_the_catalog_asks() {
    let s = setup();
    let (world, pack) = stored(&s).await;
    let (path, sha256) = room_archive(&s.root, &world, &pack).unwrap();
    assert_eq!(path.file_name().unwrap(), "room-1.mrpack");
    let bytes = fs::read(&path).unwrap();
    assert_eq!(sha256.as_str(), sha256_of(&bytes));
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let read = |zip: &mut zip::ZipArchive<std::io::Cursor<Vec<u8>>>, name: &str| -> Value {
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        serde_json::from_str(&text).unwrap()
    };
    // Named for no one: the world's own name stays on this computer.
    let meta = read(&mut zip, "catalog.json");
    assert_eq!(meta["title"], "World pack");
    let number = meta["version"].as_str().unwrap();
    assert!(number.starts_with("1-") && number.len() == 10, "{number}");
    let index = read(&mut zip, "modrinth.index.json");
    assert_eq!(index["name"], "World pack");
    let mut paths: Vec<&str> = index["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    paths.sort_unstable();
    // The server-only mod stays with the host; guests get the rest.
    assert!(!paths.contains(&"mods/ledger.jar"), "{paths:?}");
    assert!(paths.contains(&"mods/sodium.jar"), "{paths:?}");
    assert!(paths.contains(&"mods/fabric-api.jar"), "{paths:?}");
    assert!(zip.by_name("overrides/config/sodium.json").is_ok());
    // Each publish gets a number of its own.
    let (_, again) = room_archive(&s.root, &world, &pack).unwrap();
    assert_ne!(again, sha256);
}

#[test]
fn sides_come_from_the_jar_then_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let jar = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        jar_side(fs::File::open(&path).unwrap())
    };
    assert_eq!(
        jar("a.jar", &fabric_jar("a", Some("client"))),
        Some(JarSide::Stated(Side::Client))
    );
    assert_eq!(
        jar("b.jar", &fabric_jar("b", Some("server"))),
        Some(JarSide::Stated(Side::Server))
    );
    assert_eq!(jar("c.jar", &fabric_jar("c", Some("*"))), None);
    assert_eq!(jar("d.jar", &fabric_jar("d", None)), None);
    let quilt = json!({"schema_version": 1, "minecraft": {"environment": "dedicated_server"}});
    assert_eq!(
        jar(
            "e.jar",
            &zip_of(&[("quilt.mod.json", quilt.to_string().as_bytes())])
        ),
        Some(JarSide::Stated(Side::Server))
    );
    assert_eq!(jar("f.jar", b"not a zip"), None);
    assert_eq!(
        jar("g.jar", &zip_of(&[("fabric.mod.json", b"{ junk")])),
        None
    );

    let project = |client: &str, server: &str| {
        Project::of_json(&json!({"id": id(1), "kind": "mod", "title": "x",
            "clientSide": client, "serverSide": server}))
        .unwrap()
    };
    assert_eq!(
        catalog_side(&project("required", "optional")),
        Some(Side::Both)
    );
    assert_eq!(
        catalog_side(&project("optional", "unsupported")),
        Some(Side::Client)
    );
    assert_eq!(
        catalog_side(&project("unknown", "unsupported")),
        Some(Side::Client)
    );
    assert_eq!(
        catalog_side(&project("unsupported", "required")),
        Some(Side::Server)
    );
    assert_eq!(catalog_side(&project("unsupported", "unsupported")), None);
    assert_eq!(catalog_side(&project("unknown", "unknown")), None);
}

#[test]
fn releases_are_offered_unless_they_are_known_not_to_work() {
    let choice = |kind, version: &str| LoaderChoice {
        kind,
        version: version.into(),
    };
    let kinds = [
        (LoaderKind::Fabric, "0.17.2"),
        (LoaderKind::Quilt, "0.30.1"),
        (LoaderKind::NeoForge, "21.1.264"),
        (LoaderKind::Forge, "1.20.1-47.4.10"),
    ];
    for (kind, version) in kinds {
        let loader = choice(kind, version);
        let releases = tested_releases(kind).expect("a loader with servers");
        assert!(!releases.is_empty(), "{kind:?}");
        for release in releases {
            assert!(
                check_supported(&loader, release).is_ok(),
                "{kind:?} {release}"
            );
        }
        // Snapshots, releases older than every loader, junk.
        for release in [
            "26.4-snapshot-5",
            "24w14a",
            "1.6.4",
            "",
            "1.21.1 ",
            "../1.21.1",
        ] {
            assert!(
                check_supported(&loader, release).is_err(),
                "{kind:?} {release:?}"
            );
        }
    }
    // A release nobody tried yet is offered at once; one that failed is not.
    let neoforge = choice(LoaderKind::NeoForge, "26.4.0.34-beta");
    for release in ["26.4", "26.4.1", "26.5", "27.1", "1.21.9"] {
        assert!(check_supported(&neoforge, release).is_ok(), "{release}");
    }
    let forge = choice(LoaderKind::Forge, "1.20.3-49.0.2");
    assert!(check_supported(&forge, "1.20.3").is_err());
    assert!(check_supported(&forge, "1.10.2").is_ok());
    // A guest and a single-player host run no server of ours.
    assert!(check_loader(&forge).is_ok());
    assert!(check_loader(&choice(LoaderKind::OptiFine, "1.20.1_HD_U_I6")).is_err());
    assert!(check_loader(&choice(LoaderKind::Forge, "../49.0.2")).is_err());
    let refused = check_supported(&choice(LoaderKind::Fabric, "0.17.2"), "1.6.4").unwrap_err();
    assert_eq!(
        refused.message,
        "Worlds with Fabric mods aren’t available for Minecraft 1.6.4 yet."
    );
    assert_eq!(
        check_supported(&choice(LoaderKind::OptiFine, "1.20.1_HD_U_I6"), "1.20.1")
            .unwrap_err()
            .message,
        "OptiFine doesn’t have a server version. A world with mods needs Fabric, Quilt, Forge or NeoForge."
    );
    assert!(check_supported(&choice(LoaderKind::Fabric, "../0.17.2"), "1.21.1").is_err());
}

#[test]
fn the_tested_releases_are_releases_in_order() {
    let file: serde_json::Value = serde_json::from_str(TESTED_FILE).unwrap();
    let parsed: TestedFile = serde_json::from_str(TESTED_FILE).unwrap();
    assert_eq!(
        file.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["broken", "on_every_change", "tested"]
    );
    for kind in [
        LoaderKind::Fabric,
        LoaderKind::Quilt,
        LoaderKind::NeoForge,
        LoaderKind::Forge,
    ] {
        let tested = &parsed.tested[&kind];
        let every = &parsed.on_every_change[&kind];
        let broken = parsed.broken.get(&kind).cloned().unwrap_or_default();
        assert!(
            !broken.iter().any(|v| tested.contains(v)),
            "{kind:?}: a release that passed is taken out of `broken`"
        );
        for list in [tested, every, &broken] {
            assert!(list.iter().all(|v| is_release(v)), "{kind:?} {list:?}");
            assert!(
                list.windows(2)
                    .all(|w| crate::loader::compare_versions(&w[0], &w[1])
                        == std::cmp::Ordering::Less),
                "{kind:?} oldest first, once each: {list:?}"
            );
        }
        // Every change tries the oldest and the newest release of each loader.
        assert!(every.iter().all(|v| tested.contains(v)), "{kind:?}");
        assert!(every.contains(tested.first().unwrap()), "{kind:?}");
        assert!(every.contains(tested.last().unwrap()), "{kind:?}");
    }
    assert_eq!(parsed.tested.len(), 4);
    assert_eq!(parsed.on_every_change.len(), 4);
}

#[test]
fn a_guest_agrees_once_per_pack_and_again_for_new_mods() {
    use crate::mods::pack::{PackEntry, PackFile as Listed, PackInfo, PackLock};
    use crate::worlds::service::SessionPack;

    let listed = |path: &str, sha: char| Listed {
        path: path.to_owned(),
        size: 1000,
        sha256: Some(sha.to_string().repeat(64)),
        ..Listed::default()
    };
    let info = |files: Vec<Listed>| PackInfo {
        state: "ready".to_owned(),
        error: None,
        game: Some("1.21.1".to_owned()),
        loader: None,
        kept: files.len() as u64,
        total: files.len() as u64,
        skipped: 0,
        mods: files.iter().filter(|f| f.path.starts_with("mods/")).count() as u32,
        total_bytes: 0,
        approval: None,
        check: None,
        files,
        archive: None,
        mod_ids: None,
        graphics: Default::default(),
    };
    let pack = |version: &str, sha: char| SessionPack {
        version: version.to_owned(),
        sha256: sha.to_string().repeat(64),
        mods: Some(2),
    };
    let first = info(vec![
        listed("mods/sodium.jar", 'a'),
        listed("mods/fabric-api.jar", 'b'),
        listed("config/sodium.json", 'c'),
    ]);
    let one = pack(&id(1), '1');

    // Nothing installed yet: every mod is new.
    let RoomStep::Ask(consent) = room_step(&first, None, &one, None) else {
        panic!("asks first");
    };
    assert_eq!(consent.sha256, one.sha256);
    assert_eq!((consent.mods, consent.new_mods), (2, 2));
    assert_eq!(consent.names, ["fabric-api.jar", "sodium.jar"]);
    assert_eq!(consent.bytes, 2000);
    // A yes counts for the pack it was shown, not another.
    assert_eq!(
        room_step(&first, None, &one, Some(&one.sha256)),
        RoomStep::Install
    );
    assert!(matches!(
        room_step(&first, None, &one, Some(&"2".repeat(64))),
        RoomStep::Ask(_)
    ));

    let lock = PackLock {
        project_id: id(9),
        version_id: one.version.clone(),
        title: "Room".into(),
        version_number: "1-abc".into(),
        icon: None,
        files: vec![
            PackEntry {
                path: "mods/sodium.jar".into(),
                sha256: "a".repeat(64),
            },
            PackEntry {
                path: "mods/fabric-api.jar".into(),
                sha256: "b".repeat(64),
            },
        ],
        overrides: Vec::new(),
        installed_at: 0,
        share: None,
        auto_update: false,
        declined: None,
        unfollowed: false,
        listed: None,
    };
    assert_eq!(
        room_step(&first, Some(&lock), &one, None),
        RoomStep::Installed
    );
    // An update that only drops a mod or changes settings goes in at once;
    // one with a new mod asks again, for that mod alone.
    let two = pack(&id(2), '2');
    let fewer = info(vec![
        listed("mods/sodium.jar", 'a'),
        listed("config/x.json", 'd'),
    ]);
    assert_eq!(
        room_step(&fewer, Some(&lock), &two, None),
        RoomStep::Install
    );
    let more = info(vec![
        listed("mods/sodium.jar", 'a'),
        listed("mods/fabric-api.jar", 'e'),
    ]);
    let RoomStep::Ask(consent) = room_step(&more, Some(&lock), &two, None) else {
        panic!("a new mod asks again");
    };
    assert_eq!((consent.mods, consent.new_mods), (2, 1));
    assert_eq!(consent.names, ["fabric-api.jar"]);
}

#[tokio::test]
async fn the_room_pack_is_published_once_per_generation() {
    use crate::mods::publish::Published;
    use std::sync::{Arc, Mutex};

    let s = setup();
    let (world, _) = stored(&s).await;
    /// Each archive sent, and the project it was for.
    type Sent = Vec<(Vec<u8>, Option<String>)>;
    let asked: Arc<Mutex<Sent>> = Arc::default();
    let publisher = |answer: Published| -> PublishRoom {
        let asked = Arc::clone(&asked);
        Box::new(move |archive, project| {
            asked
                .lock()
                .unwrap()
                .push((fs::read(&archive).unwrap(), project));
            Box::pin(async move { Ok(answer) })
        })
    };
    let published = || Published::Published {
        project_id: id(7),
        slug: "world-pack".into(),
        version_id: id(8),
        code: None,
    };

    // A world without mods has none.
    let plain = made(&s);
    assert_eq!(
        publish_room(&s.root, plain.id, publisher(published()))
            .await
            .unwrap(),
        None
    );
    assert!(asked.lock().unwrap().is_empty());

    // Refused: the files are named, nothing is recorded.
    let refused = Published::Refused {
        code: "held".into(),
        paths: vec!["mods/sodium.jar".into()],
    };
    let error = publish_room(&s.root, world.id, publisher(refused))
        .await
        .unwrap_err();
    assert!(error.message.contains("sodium.jar"), "{}", error.message);
    assert!(world::load(&s.root, world.id).unwrap().room_pack.is_none());

    let pack = publish_room(&s.root, world.id, publisher(published()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pack.version, id(8));
    {
        let asked = asked.lock().unwrap();
        let (bytes, project) = asked.last().unwrap();
        assert_eq!(pack.sha256, sha256_of(bytes));
        assert_eq!(*project, None);
        // The mods a guest installs, not the server-only one.
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
        let mut text = String::new();
        zip.by_name("modrinth.index.json")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        let index: Value = serde_json::from_str(&text).unwrap();
        let sent = index["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["path"].as_str().unwrap().starts_with("mods/"))
            .count();
        assert_eq!(pack.mods, Some(u32::try_from(sent).unwrap()));
        let all = world::load(&s.root, world.id).unwrap().pack.unwrap();
        assert!(sent > 0 && sent < all.mods().count(), "{sent}");
    }
    let saved = world::load(&s.root, world.id).unwrap();
    assert_eq!(saved.room_pack.as_deref(), Some(id(7).as_str()));
    let room = saved.pack.unwrap().room.unwrap();
    assert_eq!(
        (room.version.as_str(), room.sha256.as_str()),
        (id(8).as_str(), pack.sha256.as_str())
    );
    // The archive was only for sending.
    assert!(
        !s.root
            .world_pack_dir(world.id)
            .join("room-1.mrpack")
            .exists()
    );

    // Hosted again: the same pack, nothing sent.
    let count = asked.lock().unwrap().len();
    let again = publish_room(&s.root, world.id, publisher(published()))
        .await
        .unwrap();
    assert_eq!(again, Some(pack));
    assert_eq!(asked.lock().unwrap().len(), count);
}

fn missing_names(check: &SoloCheck) -> Vec<&str> {
    check.uncatalogued.iter().map(|m| m.name.as_str()).collect()
}

#[tokio::test]
async fn a_players_own_installation_names_what_the_catalog_lacks() {
    let s = setup();
    assert!(
        solo_check(&s.catalog, &HashSet::new(), &s.game)
            .await
            .unwrap()
            .uncatalogued
            .is_empty()
    );
    put(&s.game.join("mods/handmade.jar"), b"mine");
    put(&s.game.join("mods/Another.jar"), b"also mine");
    let harmful: HashSet<String> = [sha1_of(&s.jars["minimap.jar"])].into();
    let check = solo_check(&s.catalog, &harmful, &s.game).await.unwrap();
    // Sorted without regard to case; the launcher's own mod is never named.
    assert_eq!(missing_names(&check), ["Another.jar", "handmade.jar"]);
    assert_eq!(check.harmful, ["minimap.jar"]);
}

#[tokio::test]
async fn the_catalog_is_asked_to_look_for_mods_it_has_never_seen() {
    let mut s = setup();
    put(&s.game.join("mods/handmade.jar"), b"mine");
    put(&s.game.join("mods/Bad.jar"), b"harmful");
    s.catalog.held.insert(sha256_of(&s.jars["minimap.jar"]));
    let harmful: HashSet<String> = [sha1_of(b"harmful")].into();
    let mut missing = solo_check(&s.catalog, &harmful, &s.game)
        .await
        .unwrap()
        .uncatalogued;
    let states =
        |missing: &[MissingMod]| -> Vec<MissingState> { missing.iter().map(|m| m.state).collect() };
    // No answer to the ask yet: it is looked for. One held is being checked.
    assert_eq!(
        states(&missing),
        [MissingState::Searching, MissingState::Checking]
    );
    // Neither what it holds for a check nor what it blocks is asked about.
    assert_eq!(*s.catalog.asked.lock().unwrap(), [sha1_of(b"mine")]);

    // Looked at again: found and checked, both are the catalog's; the jars are not read.
    fs::remove_dir_all(s.game.join("mods")).unwrap();
    s.catalog.held.clear();
    s.catalog.add(77, b"mine", "required", "required");
    look_again(&s.catalog, &mut missing).await;
    assert_eq!(states(&missing), [MissingState::Ready, MissingState::Ready]);
}

#[tokio::test]
async fn an_installations_room_pack_is_written_from_its_own_mods_only() {
    let s = setup();
    let built = build(
        &s.catalog,
        &HashSet::new(),
        &s.game,
        &fabric(),
        Settings::Left,
    )
    .await
    .unwrap();
    let dir = s.root.solo_worlds_dir();
    let (path, sha256) = room_archive_from(&built, "1.21.1", &dir).unwrap();
    assert!(path.starts_with(&dir));
    let bytes = fs::read(&path).unwrap();
    assert_eq!(sha256.as_str(), sha256_of(&bytes));
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    zip.by_name("modrinth.index.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let index: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(index["name"], "World pack");
    assert_eq!(index["dependencies"]["minecraft"], "1.21.1");
    let paths: Vec<&str> = index["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert!(!paths.contains(&"mods/ledger.jar"), "{paths:?}");
    assert!(paths.contains(&"mods/sodium.jar"), "{paths:?}");
    // A player's own settings never go: they can hold tokens and addresses.
    assert!(built.pack.files.iter().all(|f| f.path.starts_with("mods/")));
    assert!(paths.iter().all(|p| p.starts_with("mods/")), "{paths:?}");
    for i in 0..zip.len() {
        let name = zip.by_index(i).unwrap().name().unwrap().into_owned();
        assert!(!name.starts_with("overrides/"), "{name}");
    }
    // Nothing but the archive is left in the folder.
    assert_eq!(names(&dir).len(), 1);
}

/// A mod the game swapped for a link or a pipe after the build: the store
/// copies nothing from outside and does not wait on the pipe.
#[cfg(unix)]
#[tokio::test]
async fn a_source_swapped_after_the_build_is_not_copied() {
    for pipe in [false, true] {
        let s = setup();
        let world = made(&s);
        let built = build(
            &s.catalog,
            &HashSet::new(),
            &s.game,
            &fabric(),
            Settings::Kept,
        )
        .await
        .unwrap();
        let outside = s.game.parent().unwrap().join("outside.jar");
        std::fs::write(&outside, fabric_jar("fabric-api", Some("*"))).unwrap();
        let jar = s.game.join("mods/fabric-api.jar");
        std::fs::remove_file(&jar).unwrap();
        if pipe {
            crate::test_script::fifo(&jar);
        } else {
            std::os::unix::fs::symlink(&outside, &jar).unwrap();
        }
        let started = std::time::Instant::now();
        assert!(store(&s.root, &world, built).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let sha256 = sha256_of(&fabric_jar("fabric-api", Some("*")));
        assert!(!s.root.world_pack_dir(world.id).join(sha256).exists());
    }
}

#[tokio::test]
async fn solo_skips_uncatalogued_client_and_server_mods_and_reads_mods_toml() {
    let s = setup();
    let client_hud = fabric_jar("my-hud", Some("client"));
    let server_util = fabric_jar("my-server-util", Some("server"));
    let forge_client = zip_of(&[(
        "META-INF/neoforge.mods.toml",
        b"modLoader=\"javafml\"\nclientSideOnly = true # pure client\n[[mods]]\nmodId=\"hud\"\n",
    )]);
    let forge_both = zip_of(&[(
        "META-INF/mods.toml",
        b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"content\"\nclientSideOnly = true\n",
    )]);
    put(&s.game.join("mods/my-hud.jar"), &client_hud);
    put(&s.game.join("mods/my-server-util.jar"), &server_util);
    put(&s.game.join("mods/forge-hud.jar"), &forge_client);

    // Uncatalogued client-only (Fabric + NeoForge top-level clientSideOnly) and
    // server-only mods do not block Solo.
    let check = solo_check(&s.catalog, &HashSet::new(), &s.game)
        .await
        .unwrap();
    assert!(check.harmful.is_empty());
    assert!(check.uncatalogued.is_empty(), "{check:?}");

    // Harmful client-only mod is STILL blocked.
    let harmful: HashSet<String> = [sha1_of(&client_hud)].into();
    let bad = solo_check(&s.catalog, &harmful, &s.game).await.unwrap();
    assert_eq!(bad.harmful, ["my-hud.jar"]);
    assert_eq!(
        solo_harmful(&harmful, &s.game).await.unwrap(),
        ["my-hud.jar"]
    );

    // `clientSideOnly = true` under [[mods]] (not top-level) is NOT treated as
    // client-only, so it is flagged as uncatalogued.
    put(&s.game.join("mods/forge-content.jar"), &forge_both);
    let check2 = solo_check(&s.catalog, &HashSet::new(), &s.game)
        .await
        .unwrap();
    assert_eq!(missing_names(&check2), ["forge-content.jar"]);
    fs::remove_file(s.game.join("mods/forge-content.jar")).unwrap();

    // build_solo drops uncatalogued client/server jars and keeps catalogued ones.
    let built = build_solo(&s.catalog, &HashSet::new(), &s.game, &fabric())
        .await
        .unwrap()
        .expect("catalogued client mods remain");
    assert!(
        built
            .pack
            .files
            .iter()
            .all(|f| !f.path.ends_with("my-hud.jar") && !f.path.ends_with("forge-hud.jar"))
    );

    // When only uncatalogued client-only/server-only mods exist, build_solo
    // returns None (no room pack needed).
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    put(&game.join("mods/my-hud.jar"), &client_hud);
    put(&game.join("mods/my-server-util.jar"), &server_util);
    put(&game.join("mods/forge-hud.jar"), &forge_client);
    assert!(
        build_solo(&s.catalog, &HashSet::new(), &game, &fabric())
            .await
            .unwrap()
            .is_none()
    );
}

/// A file of a handed-over generation, received into `blobs` by SHA-256.
fn received_file(blobs: &Path, path: &str, bytes: &[u8]) -> PackFile {
    put(&blobs.join(sha256_of(bytes)), bytes);
    let (sha1, sha512, sha256) = hashes_of(&blobs.join(sha256_of(bytes))).unwrap();
    PackFile {
        path: path.into(),
        sha1: Sha1::parse(&sha1).unwrap(),
        sha256: Sha256::parse(&sha256).unwrap(),
        sha512,
        size: bytes.len() as u64,
        side: Side::Both,
        side_from: SideFrom::Default,
        project_id: None,
        version_id: None,
        title: None,
        version_number: None,
    }
}

#[tokio::test]
async fn a_handed_over_generation_keeps_only_catalog_mods_and_bounded_settings() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = dir.path().join("blobs");
    let known = fabric_jar("known", None);
    let mut catalog = Fake::default();
    catalog.add(1, &known, "required", "required");
    let pack = |files: Vec<PackFile>| WorldPack {
        generation: 1,
        loader: fabric(),
        files,
        made_at: Utc::now(),
        archive_sha256: None,
        server_manifest: None,
        room: None,
        source: None,
    };
    let good = received_file(&blobs, "mods/known.jar", &known);
    let setting = received_file(&blobs, "config/known.toml", b"on = true\n");
    let fine = pack(vec![good.clone(), setting.clone()]);
    assert!(received(&fine, &blobs));
    check_catalog(&catalog, &HashSet::new(), &fine)
        .await
        .unwrap();

    // A jar the catalog does not have never reaches a game, nor one it
    // holds back as harmful.
    let stranger = received_file(&blobs, "mods/stranger.jar", &fabric_jar("stranger", None));
    let unknown = pack(vec![good.clone(), stranger]);
    assert!(received(&unknown, &blobs));
    let refused = check_catalog(&catalog, &HashSet::new(), &unknown)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    let named = format!("{:?}", refused.text);
    assert!(named.contains("stranger.jar") && !named.contains("known.jar,"));
    let harmful = HashSet::from([good.sha1.as_str().to_owned()]);
    assert!(check_catalog(&catalog, &harmful, &fine).await.is_err());
    // Nor one it knows but still holds for a check.
    let mut holding = Fake::default();
    holding.add(1, &known, "required", "required");
    holding.held.insert(sha256_of(&known));
    assert!(
        check_catalog(&holding, &HashSet::new(), &fine)
            .await
            .is_err()
    );

    // Hashes are those of the bytes received: a SHA-1 of another file would
    // slip past the harmful list.
    let mut lying = good.clone();
    lying.sha1 = Sha1::parse(&"0".repeat(40)).unwrap();
    assert!(!received(&pack(vec![lying]), &blobs));
    let mut absent = good.clone();
    absent.sha256 = Sha256::parse(&"b".repeat(64)).unwrap();
    assert!(!received(&pack(vec![absent]), &blobs));

    // Only what a generation made here may hold.
    for path in [
        "mods/sub/x.jar",
        "config/run.jar",
        "config/run.exe",
        "options.txt",
        "saves/w/level.dat",
        "../mods/x.jar",
        "/mods/x.jar",
    ] {
        let mut f = setting.clone();
        f.path = path.into();
        assert!(!received(&pack(vec![f]), &blobs), "{path}");
    }
    let mut big = setting.clone();
    big.size = MAX_OVERRIDE + 1;
    assert!(!received(&pack(vec![big]), &blobs));
    let mut twice = good.clone();
    twice.path = "mods/KNOWN.jar".into();
    assert!(!received(&pack(vec![good, twice]), &blobs));
}

/// A library the catalog calls client-only that a server mod needs goes to
/// the server too (CobbleFurnies needs Athena; Modrinth lists Athena's server
/// side as unsupported, its jar says both and holds only client code).
#[tokio::test]
async fn a_library_a_server_mod_needs_goes_to_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    let library = client_code_jar("athena");
    let needs = {
        let meta = json!({"schemaVersion": 1, "id": "cobblefurnies", "version": "1.2.1",
            "environment": "*", "depends": {"athena": ">=4.0.6"}});
        zip_of(&[("fabric.mod.json", meta.to_string().as_bytes())])
    };
    let mut catalog = Fake::default();
    catalog.add(1, &library, "required", "unsupported");
    catalog.add(2, &needs, "required", "required");
    put(&game.join("mods/athena.jar"), &library);
    put(&game.join("mods/cobblefurnies.jar"), &needs);
    let built = build(&catalog, &HashSet::new(), &game, &fabric(), Settings::Kept)
        .await
        .unwrap();
    let athena = file(&built.pack, "mods/athena.jar");
    assert_eq!(
        (athena.side, athena.side_from),
        (Side::Both, SideFrom::Needed)
    );
    assert!(file(&built.pack, "mods/cobblefurnies.jar").side.on_server());
}

/// A jar that says it is the client's own stays off the server, even when a server
/// mod names it: the loader on the server would refuse it anyway.
#[tokio::test]
async fn a_jar_that_says_client_stays_off_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    let client = fabric_jar("sodium", Some("client"));
    let needs = {
        let meta = json!({"schemaVersion": 1, "id": "addon", "version": "1.0",
            "depends": {"sodium": "*"}});
        zip_of(&[("fabric.mod.json", meta.to_string().as_bytes())])
    };
    let mut catalog = Fake::default();
    catalog.add(1, &client, "required", "unsupported");
    catalog.add(2, &needs, "required", "required");
    put(&game.join("mods/sodium.jar"), &client);
    put(&game.join("mods/addon.jar"), &needs);
    let built = build(&catalog, &HashSet::new(), &game, &fabric(), Settings::Kept)
        .await
        .unwrap();
    let sodium = file(&built.pack, "mods/sodium.jar");
    assert_eq!(
        (sodium.side, sodium.side_from),
        (Side::Client, SideFrom::Jar)
    );
}

/// A Fabric jar of `environment: "*"` whose only code is a client entrypoint and
/// one client mixin, like Athena.
fn client_code_jar(id: &str) -> Vec<u8> {
    let meta = json!({"schemaVersion": 1, "id": id, "version": "1.0", "environment": "*",
        "entrypoints": {"client": ["a.Client"]}, "mixins": [format!("{id}.mixins.json")]});
    let mixins = json!({"package": "a.mixin", "client": ["ScreenMixin"]});
    zip_of(&[
        ("fabric.mod.json", meta.to_string().as_bytes()),
        (&format!("{id}.mixins.json"), mixins.to_string().as_bytes()),
    ])
}

#[test]
fn a_jar_shows_its_side_by_what_it_holds() {
    let dir = tempfile::tempdir().unwrap();
    let side = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        jar_side(fs::File::open(&path).unwrap())
    };
    let any = |extra: serde_json::Value| {
        let mut meta = json!({"schemaVersion": 1, "id": "m", "version": "1.0", "environment": "*"});
        meta.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        meta.to_string()
    };

    // Blocks or data of its own: the server needs it, whatever it says of itself.
    let blocks = any(json!({"entrypoints": {"client": ["a.C"]}}));
    for own in [
        "assets/furni/blockstates/chair.json",
        "data/furni/recipe/chair.json",
        "data/furni/loot_tables/blocks/chair.json",
        "data/furni/worldgen/structure/hut.json",
    ] {
        let jar = zip_of(&[("fabric.mod.json", blocks.as_bytes()), (own, b"{}")]);
        assert_eq!(side("own.jar", &jar), Some(JarSide::OnServer), "{own}");
    }
    // Shared namespaces and models alone are not its own blocks.
    for shared in [
        "data/minecraft/tags/blocks/logs.json",
        "data/c/tags/items/ingots.json",
        "assets/furni/textures/gui/icon.png",
        "assets/furni/lang/en_us.json",
    ] {
        let jar = zip_of(&[("fabric.mod.json", blocks.as_bytes()), (shared, b"{}")]);
        assert_eq!(
            side("shared.jar", &jar),
            Some(JarSide::ClientCode),
            "{shared}"
        );
    }
    // Forge: no description of code, so blocks are the only sign.
    let forge = b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"m\"\n";
    let jar = zip_of(&[
        ("META-INF/mods.toml", forge),
        ("data/m/recipes/a.json", b"{}"),
    ]);
    assert_eq!(side("forge.jar", &jar), Some(JarSide::OnServer));
    assert_eq!(
        side("forge-bare.jar", &zip_of(&[("META-INF/mods.toml", forge)])),
        None
    );
    let only = b"clientSideOnly=true\nmodLoader=\"javafml\"\n[[mods]]\nmodId=\"m\"\n";
    let jar = zip_of(&[
        ("META-INF/mods.toml", only),
        ("data/m/recipes/a.json", b"{}"),
    ]);
    assert_eq!(
        side("forge-client.jar", &jar),
        Some(JarSide::Stated(Side::Client))
    );

    // Mixins only keep a jar from being the client's: client mods list screen
    // mixins as common ones too, so they never put a jar on the server.
    let mixed = |config: serde_json::Value, entry: serde_json::Value| {
        let meta = any(json!({"entrypoints": {"client": ["a.C"]}, "mixins": [entry]}));
        zip_of(&[
            ("fabric.mod.json", meta.as_bytes()),
            ("m.mixins.json", config.to_string().as_bytes()),
        ])
    };
    let common = json!({"mixins": ["InGameHudMixin"]});
    let server = json!({"server": ["ServerMixin"]});
    let client = json!({"client": ["ScreenMixin"], "mixins": []});
    let entry = json!("m.mixins.json");
    assert_eq!(side("c.jar", &mixed(common.clone(), entry.clone())), None);
    assert_eq!(side("s.jar", &mixed(server, entry.clone())), None);
    assert_eq!(
        side("k.jar", &mixed(client, entry)),
        Some(JarSide::ClientCode)
    );
    // A config marked for the client is not read; one marked otherwise counts.
    let marked = |env: &str| json!({"config": "m.mixins.json", "environment": env});
    assert_eq!(
        side("mc.jar", &mixed(common.clone(), marked("client"))),
        Some(JarSide::ClientCode)
    );
    assert_eq!(side("ms.jar", &mixed(json!({}), marked("*"))), None);
    // An unreadable or missing config may hold anything.
    let meta = any(json!({"entrypoints": {"client": ["a.C"]}, "mixins": ["gone.json"]}));
    let jar = zip_of(&[("fabric.mod.json", meta.as_bytes())]);
    assert_eq!(side("gone.jar", &jar), None);

    // Entrypoints: a client one alone is the client's; any other says nothing
    // (Sodium Dynamic Lights starts `main` and needs Sodium, a client mod).
    assert_eq!(
        side("athena.jar", &client_code_jar("athena")),
        Some(JarSide::ClientCode)
    );
    for other in ["main", "server", "init"] {
        let meta = any(json!({"entrypoints": {"client": ["a.C"], other: ["a.M"]}}));
        let jar = zip_of(&[("fabric.mod.json", meta.as_bytes())]);
        assert_eq!(side("main.jar", &jar), None, "{other}");
    }
    let quilt = |mixins: &serde_json::Value| {
        let meta = json!({"schema_version": 1, "quilt_loader": {"id": "q",
            "entrypoints": {"client_init": "a.C"}}, "mixin": "q.mixins.json"});
        zip_of(&[
            ("quilt.mod.json", meta.to_string().as_bytes()),
            ("q.mixins.json", mixins.to_string().as_bytes()),
        ])
    };
    assert_eq!(
        side("quilt.jar", &quilt(&json!({"client": ["A"]}))),
        Some(JarSide::ClientCode)
    );
    assert_eq!(side("quilt-common.jar", &quilt(&common)), None);
}

/// What the jar holds and what the catalog says, together.
#[tokio::test]
async fn the_jar_and_the_catalog_decide_together() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    let blocks = |id: &str, own: &str| {
        let meta = json!({"schemaVersion": 1, "id": id, "version": "1.0", "environment": "*"});
        zip_of(&[
            ("fabric.mod.json", meta.to_string().as_bytes()),
            (own, b"{}"),
        ])
    };
    let furniture = blocks("furni", "assets/furni/blockstates/chair.json");
    let dungeons = blocks("dungeons", "data/dungeons/worldgen/structure/a.json");
    let hud = client_code_jar("hud");
    let config = client_code_jar("config");
    let own = client_code_jar("own");
    let mut catalog = Fake::default();
    // Wrong tags: blocks called client-only, a client mod called both.
    catalog.add(1, &furniture, "required", "unsupported");
    catalog.add(2, &dungeons, "unsupported", "required");
    catalog.add(3, &hud, "required", "unsupported");
    catalog.add(4, &config, "required", "required");
    catalog.add(5, &own, "unknown", "unknown");
    for (name, bytes) in [
        ("furni", &furniture),
        ("dungeons", &dungeons),
        ("hud", &hud),
        ("config", &config),
        ("own", &own),
    ] {
        put(&game.join(format!("mods/{name}.jar")), bytes);
    }
    let built = build(&catalog, &HashSet::new(), &game, &fabric(), Settings::Kept)
        .await
        .unwrap();
    let side = |path: &str| {
        let f = file(&built.pack, path);
        (f.side, f.side_from)
    };
    assert_eq!(side("mods/furni.jar"), (Side::Both, SideFrom::Jar));
    assert_eq!(side("mods/dungeons.jar"), (Side::Server, SideFrom::Catalog));
    assert_eq!(side("mods/hud.jar"), (Side::Client, SideFrom::Catalog));
    assert_eq!(side("mods/config.jar"), (Side::Both, SideFrom::Catalog));
    // The catalog says nothing: its client-only code decides.
    assert_eq!(side("mods/own.jar"), (Side::Client, SideFrom::Jar));
}

/// A mod may unpack its own data under `mods/`: gigabytes of it that a world never takes
/// do not make the installation "too large" for one.
#[test]
fn what_a_world_does_not_take_does_not_count() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("mods/terrain")).unwrap();
    let big = std::fs::File::create(dir.path().join("mods/terrain/world.bin")).unwrap();
    big.set_len(5 * 1024 * 1024 * 1024).unwrap();
    std::fs::write(dir.path().join("mods/a.jar"), fabric_jar("a", None)).unwrap();
    let found = candidates(dir.path()).unwrap();
    assert_eq!(
        found.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
        ["mods/a.jar"]
    );
}
