use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::json;
use zip::write::SimpleFileOptions;

use super::sources::{self, Origin, Source};
use super::*;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let pixels: Vec<u8> = (0..width * height * 4).map(|i| (i % 251) as u8).collect();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    out
}

fn jar(path: &Path, files: &[(&str, Vec<u8>)]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, bytes) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

fn adv(parent: Option<&str>, key: &str, icon: &str, extra: serde_json::Value) -> Vec<u8> {
    let mut display = json!({
        "title": {"translate": format!("{key}.title")},
        "description": {"translate": format!("{key}.description")},
        "icon": {"id": icon},
    });
    if let (Some(d), Some(e)) = (display.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            d.insert(k.clone(), v.clone());
        }
    }
    let mut value = json!({
        "display": display,
        "criteria": {"a": {"trigger": "minecraft:impossible"}},
    });
    if let Some(parent) = parent {
        value["parent"] = json!(parent);
    }
    serde_json::to_vec(&value).unwrap()
}

/// A small game: two tabs, a secret advancement, a goal, recipes.
fn game_jar(dir: &Path) -> PathBuf {
    let path = dir.join("client.jar");
    let lang = json!({
        "s.root.title": "Minecraft", "s.root.description": "The heart",
        "s.stone.title": "Stone Age", "s.stone.description": "Mine stone",
        "s.iron.title": "Acquire Hardware", "s.iron.description": "Smelt iron",
        "s.diamond.title": "Diamonds!", "s.diamond.description": "Get diamonds",
        "s.secret.title": "Secret One", "s.secret.description": "Shh",
        "s.under.title": "Under Secret", "s.under.description": "Deeper",
        "s.goal.title": "Big Goal", "s.goal.description": "Far",
        "n.root.title": "Nether", "n.root.description": "Hot",
        "n.fort.title": "Fortress", "n.fort.description": "Find one",
    });
    jar(
        &path,
        &[
            (
                "data/minecraft/advancement/story/root.json",
                adv(None, "s.root", "minecraft:grass_block", json!({})),
            ),
            (
                "data/minecraft/advancement/story/mine_stone.json",
                adv(
                    Some("minecraft:story/root"),
                    "s.stone",
                    "minecraft:wooden_pickaxe",
                    json!({}),
                ),
            ),
            (
                "data/minecraft/advancement/story/smelt_iron.json",
                adv(
                    Some("minecraft:story/mine_stone"),
                    "s.iron",
                    "minecraft:iron_ingot",
                    json!({}),
                ),
            ),
            (
                "data/minecraft/advancement/story/mine_diamond.json",
                adv(
                    Some("minecraft:story/smelt_iron"),
                    "s.diamond",
                    "minecraft:diamond",
                    json!({}),
                ),
            ),
            (
                "data/minecraft/advancement/story/secret.json",
                adv(
                    Some("minecraft:story/mine_stone"),
                    "s.secret",
                    "minecraft:diamond",
                    json!({"hidden": true}),
                ),
            ),
            (
                "data/minecraft/advancement/story/under.json",
                adv(
                    Some("minecraft:story/secret"),
                    "s.under",
                    "minecraft:diamond",
                    json!({}),
                ),
            ),
            (
                "data/minecraft/advancement/story/goal.json",
                adv(
                    Some("minecraft:story/mine_stone"),
                    "s.goal",
                    "minecraft:diamond",
                    json!({"frame": "goal"}),
                ),
            ),
            (
                "data/minecraft/advancement/nether/root.json",
                adv(None, "n.root", "minecraft:netherrack", json!({})),
            ),
            (
                "data/minecraft/advancement/nether/fortress.json",
                adv(
                    Some("minecraft:nether/root"),
                    "n.fort",
                    "minecraft:nether_bricks",
                    json!({}),
                ),
            ),
            (
                "data/minecraft/advancement/recipes/misc/stick.json",
                br#"{"parent":"minecraft:recipes/root","criteria":{}}"#.to_vec(),
            ),
            (
                "assets/minecraft/lang/en_us.json",
                serde_json::to_vec(&lang).unwrap(),
            ),
            (
                "assets/minecraft/textures/block/grass_block_side.png",
                png(16, 16),
            ),
            ("assets/minecraft/textures/item/diamond.png", png(16, 16)),
            // An animated texture: a strip of squares.
            ("assets/minecraft/textures/item/iron_ingot.png", png(16, 64)),
            (
                "assets/minecraft/textures/item/iron_ingot.png.mcmeta",
                br#"{"animation": {}}"#.to_vec(),
            ),
            (
                "assets/minecraft/textures/item/wooden_pickaxe.png",
                png(512, 512),
            ),
        ],
    );
    path
}

fn mod_jar(dir: &Path) -> PathBuf {
    let path = dir.join("farmersdelight.jar");
    jar(
        &path,
        &[
            (
                "data/farmersdelight/advancement/main/root.json",
                adv(None, "fd.root", "farmersdelight:cooking_pot", json!({})),
            ),
            (
                "data/farmersdelight/advancement/main/knife.json",
                adv(
                    Some("farmersdelight:main/root"),
                    "fd.knife",
                    "farmersdelight:flint_knife",
                    json!({}),
                ),
            ),
            (
                "assets/farmersdelight/lang/en_us.json",
                serde_json::to_vec(&json!({
                    "fd.root.title": "Farmer's Delight", "fd.root.description": "Food",
                    "fd.knife.title": "Knife", "fd.knife.description": "Make a knife",
                }))
                .unwrap(),
            ),
            (
                "assets/farmersdelight/lang/ru_ru.json",
                serde_json::to_vec(&json!({"fd.root.title": "Фермерские изыски"})).unwrap(),
            ),
            (
                "assets/farmersdelight/textures/item/flint_knife.png",
                png(16, 16),
            ),
            (
                "assets/farmersdelight/textures/item/cooking_pot.png",
                png(32, 32),
            ),
        ],
    );
    path
}

fn assets(dir: &Path) -> (PathBuf, PathBuf) {
    let objects = dir.join("objects");
    let ru = serde_json::to_vec(&json!({"s.diamond.title": "Алмазы!", "n.root.title": "Незер"}))
        .unwrap();
    let hash = "0123456789abcdef0123456789abcdef01234567";
    fs::create_dir_all(objects.join("01")).unwrap();
    fs::write(objects.join("01").join(hash), ru).unwrap();
    let index = dir.join("index.json");
    fs::write(
        &index,
        serde_json::to_vec(&json!({"objects": {
            "minecraft/lang/ru_ru.json": {"hash": hash, "size": 1},
            "minecraft/lang/de_de.json": {"hash": "../../../../etc/passwd", "size": 1},
        }}))
        .unwrap(),
    )
    .unwrap();
    (index, objects)
}

pub(crate) fn inputs(dir: &Path, language: &str) -> Inputs {
    Inputs {
        game_jar: game_jar(dir),
        assets: Some(assets(dir)),
        mod_jars: vec![mod_jar(dir)],
        datapacks: Vec::new(),
        language: language.to_owned(),
    }
}

fn player(done: &[&str]) -> Vec<u8> {
    let mut map = serde_json::Map::new();
    for id in done {
        map.insert(
            (*id).to_owned(),
            json!({"criteria": {"a": "2026-11-14 10:00:00 +0000"}, "done": true}),
        );
    }
    map.insert("DataVersion".into(), json!(4556));
    serde_json::to_vec(&map).unwrap()
}

fn titles(tab: &Tab) -> Vec<Option<&str>> {
    tab.items.iter().map(|i| i.title.as_deref()).collect()
}

#[test]
fn a_world_shows_its_tabs_in_the_games_order_with_mods_after() {
    let dir = tempfile::tempdir().unwrap();
    let file = player(&["minecraft:story/root", "minecraft:story/mine_stone"]);
    let world = world(&inputs(dir.path(), "en"), Some(&file)).unwrap();
    let tabs: Vec<_> = world.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(tabs, ["Minecraft", "Nether", "Farmer's Delight"]);
    assert_eq!(world.tabs[2].origin, Origin::Mod);
    // Recipes are never shown.
    assert_eq!((world.done, world.total), (2, 11));
    assert_eq!(
        titles(&world.tabs[0]),
        [
            Some("Minecraft"),
            Some("Stone Age"),
            Some("Big Goal"),
            None,
            None,
            Some("Acquire Hardware"),
            Some("Diamonds!"),
        ]
    );
    assert!(world.played);
}

#[test]
fn secret_ones_stay_secret_until_taken() {
    let dir = tempfile::tempdir().unwrap();
    let file = player(&["minecraft:story/root", "minecraft:story/mine_stone"]);
    let world = world(&inputs(dir.path(), "en"), Some(&file)).unwrap();
    let secret = world.tabs[0]
        .items
        .iter()
        .find(|i| i.id == "minecraft:story/secret")
        .unwrap();
    assert_eq!(
        (secret.title.as_ref(), secret.description.as_ref()),
        (None, None)
    );
    assert_eq!(secret.icon, None);
    let under = world.tabs[0]
        .items
        .iter()
        .find(|i| i.id == "minecraft:story/under")
        .unwrap();
    assert_eq!(under.title, None, "under a secret one is secret too");
    let text = serde_json::to_string(&world).unwrap();
    assert!(!text.contains("Secret One") && !text.contains("Shh") && !text.contains("Deeper"));

    let file = player(&[
        "minecraft:story/root",
        "minecraft:story/mine_stone",
        "minecraft:story/secret",
    ]);
    let world = super::world(&inputs(dir.path(), "en"), Some(&file)).unwrap();
    let text = serde_json::to_string(&world).unwrap();
    assert!(text.contains("Secret One") && text.contains("Deeper"));
}

#[test]
fn next_are_open_ones_story_first_tasks_before_goals() {
    let dir = tempfile::tempdir().unwrap();
    let file = player(&["minecraft:story/root", "minecraft:story/mine_stone"]);
    let world = world(&inputs(dir.path(), "en"), Some(&file)).unwrap();
    // The secret one is not offered; the nether root has no parent, so it is open.
    assert_eq!(
        world.next,
        [
            "minecraft:story/smelt_iron",
            "minecraft:story/goal",
            "minecraft:nether/root",
        ]
    );
    let fresh = super::world(&inputs(dir.path(), "en"), None).unwrap();
    assert_eq!(fresh.done, 0);
    assert!(!fresh.played);
    assert_eq!(
        fresh.next,
        [
            "minecraft:story/root",
            "minecraft:nether/root",
            "farmersdelight:main/root"
        ]
    );
}

#[test]
fn words_come_in_the_launchers_language_and_english_where_missing() {
    let dir = tempfile::tempdir().unwrap();
    let world = world(&inputs(dir.path(), "ru"), None).unwrap();
    let tabs: Vec<_> = world.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(tabs, ["Minecraft", "Незер", "Фермерские изыски"]);
    let knife = &world.tabs[2].items[1];
    assert_eq!(knife.title.as_deref(), Some("Knife"));
    // A language the index points out of its objects is never read.
    let world = super::world(&inputs(dir.path(), "de"), None).unwrap();
    assert_eq!(world.tabs[1].title, "Nether");
}

#[test]
fn icons_are_the_first_square_of_small_textures() {
    let dir = tempfile::tempdir().unwrap();
    let world = world(&inputs(dir.path(), "en"), None).unwrap();
    let root = &world.tabs[0].items[0];
    assert_eq!(root.icon.as_deref(), Some("minecraft:grass_block"));
    assert!(world.icons["minecraft:grass_block"].starts_with("data:image/png;base64,"));
    assert!(world.icons.contains_key("minecraft:iron_ingot"));
    assert!(world.icons.contains_key("farmersdelight:flint_knife"));
    // Too large, or no texture at all: the page draws its own.
    assert!(!world.icons.contains_key("minecraft:wooden_pickaxe"));
    assert!(!world.icons.contains_key("minecraft:netherrack"));
    // Its item stays named all the same, for the trophy of it (a chest has no texture).
    let nether = world
        .tabs
        .iter()
        .find(|t| t.id == "minecraft:nether/root")
        .unwrap();
    assert_eq!(
        nether.items[0].icon.as_deref(),
        Some("minecraft:netherrack")
    );

    use base64::Engine as _;
    let strip = sources::icon_png(&png(16, 64), true).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(strip.trim_start_matches("data:image/png;base64,"))
        .unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let info = decoder.read_info().unwrap();
    assert_eq!((info.info().width, info.info().height), (16, 16));
    assert!(sources::icon_png(&png(16, 64), false).is_none());
    assert!(sources::icon_png(&png(16, 8), true).is_none());
    assert!(sources::icon_png(b"\x89PNG junk", false).is_none());
}

#[test]
fn a_datapack_adds_tabs_and_hides_what_it_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let pack = dir.path().join("datapacks").join("quests");
    let folder = pack
        .join("data")
        .join("minecraft")
        .join("advancement")
        .join("nether");
    fs::create_dir_all(&folder).unwrap();
    // No `display`: the game no longer shows it.
    fs::write(folder.join("fortress.json"), br#"{"criteria":{}}"#).unwrap();
    let own = pack.join("data").join("quests").join("advancement");
    fs::create_dir_all(&own).unwrap();
    fs::write(
        own.join("root.json"),
        serde_json::to_vec(
            &json!({"display": {"title": "Quests", "description": "Ours",
            "icon": {"item": "minecraft:book"}}, "criteria": {}}),
        )
        .unwrap(),
    )
    .unwrap();
    let zipped = dir.path().join("datapacks").join("zipped.zip");
    jar(
        &zipped,
        &[(
            "data/zipped/advancements/root.json",
            serde_json::to_vec(&json!({"display": {"title": {"text": "Zipped"}}, "criteria": {}}))
                .unwrap(),
        )],
    );
    let mut input = inputs(dir.path(), "en");
    input.datapacks = vec![pack, zipped];
    let world = world(&input, None).unwrap();
    let tabs: Vec<_> = world
        .tabs
        .iter()
        .map(|t| (t.title.as_str(), t.origin))
        .collect();
    assert_eq!(
        tabs,
        [
            ("Minecraft", Origin::Game),
            ("Nether", Origin::Game),
            ("Farmer's Delight", Origin::Mod),
            ("Quests", Origin::Datapack),
            ("Zipped", Origin::Datapack),
        ]
    );
    assert_eq!(world.tabs[1].total, 1, "the replaced one is gone");
}

#[test]
fn what_the_game_does_not_show_stays_out_and_missing_words_read_as_names() {
    let dir = tempfile::tempdir().unwrap();
    let tracker = dir.path().join("occultism.jar");
    let silent_root = serde_json::to_vec(&json!({
        "criteria": {"present": {"trigger": "minecraft:tick"}},
    }))
    .unwrap();
    jar(
        &tracker,
        &[
            // Rituals tracked under a root without `display`: no tab in the game.
            (
                "data/occultism/advancement/occultism/root.json",
                silent_root,
            ),
            (
                "data/occultism/advancement/occultism/summon_crusher.json",
                adv(
                    Some("occultism:occultism/root"),
                    "oc.crusher",
                    "occultism:crusher",
                    json!({"hidden": true}),
                ),
            ),
            (
                "data/occultism/advancement/occultism/summon_crusher_more.json",
                adv(
                    Some("occultism:occultism/summon_crusher"),
                    "oc.more",
                    "occultism:crusher",
                    json!({}),
                ),
            ),
            // A shown tab whose words no language file has.
            (
                "data/occultism/advancement/chalks/white_chalk.json",
                adv(None, "oc.white", "occultism:chalk", json!({})),
            ),
        ],
    );
    let mut input = inputs(dir.path(), "en");
    input.mod_jars.push(tracker);
    let world = world(&input, None).unwrap();
    let ids: Vec<&str> = world
        .tabs
        .iter()
        .flat_map(|t| t.items.iter().map(|i| i.id.as_str()))
        .collect();
    assert!(
        !ids.iter().any(|id| id.contains("summon_crusher")),
        "{ids:?}"
    );
    let chalk = world.tabs.last().unwrap();
    assert_eq!(chalk.title, "White chalk");
    assert_eq!(chalk.items[0].description.as_deref(), Some(""));
}

#[test]
fn the_parts_left_are_named_in_the_language_files_words() {
    let dir = tempfile::tempdir().unwrap();
    let eat = |item: &str| {
        json!({"trigger": "minecraft:consume_item",
        "conditions": {"item": {"items": item}}})
    };
    let chef = |extra: Option<(&str, serde_json::Value)>| {
        let mut criteria = json!({
            "stew": eat("fd:stew"), "soup": eat("fd:soup"), "pie": eat("fd:pie"),
        });
        if let Some((name, c)) = extra {
            criteria[name] = c;
        }
        serde_json::to_vec(&json!({
            "display": {"title": {"translate": "fd.chef"}, "icon": {"id": "fd:stew"}},
            "criteria": criteria,
        }))
        .unwrap()
    };
    let path = dir.path().join("fd.jar");
    jar(
        &path,
        &[
            ("data/fd/advancement/chef.json", chef(None)),
            (
                "data/fd/advancement/odd.json",
                chef(Some(("has_sherd", json!({"trigger": "fd:own"})))),
            ),
            (
                "assets/fd/lang/en_us.json",
                serde_json::to_vec(&json!({"fd.chef": "Chef", "item.fd.stew": "Stew",
                    "item.fd.soup": "Soup", "item.fd.pie": "Pie"}))
                .unwrap(),
            ),
            (
                "assets/fd/lang/ru_ru.json",
                serde_json::to_vec(&json!({"item.fd.soup": "Zuppa"})).unwrap(),
            ),
            ("assets/fd/textures/item/pie.png", png(16, 16)),
        ],
    );
    let mut input = inputs(dir.path(), "ru");
    input.mod_jars = vec![path];
    let mut file = serde_json::Map::new();
    file.insert(
        "fd:chef".into(),
        json!({"criteria": {"stew": "2026-11-14 10:00:00 +0000"}, "done": false}),
    );
    let file = serde_json::to_vec(&file).unwrap();
    let world = world(&input, Some(&file)).unwrap();
    let items: Vec<&Item> = world.tabs.iter().flat_map(|t| &t.items).collect();
    let chef = items.iter().find(|i| i.id == "fd:chef").unwrap();
    assert_eq!(chef.parts, Some((1, 3)));
    let left: Vec<(&str, Option<&str>)> = chef
        .left
        .iter()
        .map(|p| (p.name.as_str(), p.icon.as_deref()))
        .collect();
    assert_eq!(left, [("Pie", Some("fd:pie")), ("Zuppa", None)]);
    assert!(world.icons.contains_key("fd:pie"));
    // A part no file names: the count alone.
    let odd = items.iter().find(|i| i.id == "fd:odd").unwrap();
    assert_eq!(odd.parts, Some((0, 4)));
    assert!(odd.left.is_empty());
}

#[test]
fn the_older_games_files_are_read_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("1.12.jar");
    jar(
        &path,
        &[
            (
                "assets/minecraft/advancements/story/root.json",
                br#"{"display":{"title":{"translate":"a.t"},"description":{"translate":"a.d"},
                    "icon":{"item":"minecraft:grass"}},"criteria":{"x":{},"y":{}}}"#
                    .to_vec(),
            ),
            (
                "assets/minecraft/lang/en_us.lang",
                b"a.t=Old Root\na.d=Old\n".to_vec(),
            ),
        ],
    );
    let input = Inputs {
        game_jar: path,
        assets: None,
        mod_jars: Vec::new(),
        datapacks: Vec::new(),
        language: "en".into(),
    };
    let file = br#"{"minecraft:story/root":{"criteria":{"x":"2017-01-01"},"done":false}}"#;
    let world = world(&input, Some(file)).unwrap();
    assert_eq!(world.tabs[0].title, "Old Root");
    // Without `requirements` every criterion counts.
    assert_eq!(world.tabs[0].items[0].parts, Some((1, 2)));
}

#[test]
fn junk_sources_and_player_files_give_nothing_or_less() {
    let dir = tempfile::tempdir().unwrap();
    let junk = dir.path().join("junk.jar");
    fs::write(&junk, b"PK\x03\x04 not a zip at all").unwrap();
    let empty = Inputs {
        game_jar: junk.clone(),
        assets: None,
        mod_jars: vec![junk.clone()],
        datapacks: vec![junk.clone(), dir.path().join("missing")],
        language: "en".into(),
    };
    assert!(
        world(&empty, None).is_none(),
        "nothing described, nothing shown"
    );

    // A mod jar with junk, huge and climbing entries next to a good game.
    let bad = dir.path().join("bad.jar");
    let big = vec![b' '; (sources::MAX_DEFINITION as usize) * 4];
    let mut huge = br#"{"display":{"title":"Huge"},"criteria":{}}"#.to_vec();
    huge.extend_from_slice(&big);
    jar(
        &bad,
        &[
            ("data/bad/advancement/junk.json", b"{not json".to_vec()),
            ("data/bad/advancement/huge.json", huge),
            ("data/bad/advancement/../../escape.json", br#"{"display":{"title":"Esc"}}"#.to_vec()),
            ("data/BAD/advancement/upper.json", br#"{"display":{"title":"Up"}}"#.to_vec()),
            ("data/bad/advancement/list.json", b"[1,2,3]".to_vec()),
            (
                "data/bad/advancement/odd.json",
                br#"{"display":{"title":{"text":"Odd","translate":7},"icon":{"id":"../../x"},"frame":"evil",
                    "hidden":"yes"},"parent":"a:../b","requirements":"no","criteria":5}"#
                    .to_vec(),
            ),
        ],
    );
    let mut input = inputs(dir.path(), "en");
    input.mod_jars.push(bad);
    for file in [
        b"".to_vec(),
        b"null".to_vec(),
        b"[]".to_vec(),
        br#"{"minecraft:story/root":"done","../x":{"done":true},"DataVersion":1}"#.to_vec(),
        vec![0xff; 1024],
    ] {
        let world = world(&input, Some(&file)).unwrap();
        assert_eq!(world.done, 0);
        let text = serde_json::to_string(&world).unwrap();
        for leak in ["Huge", "Esc", "Up", "../"] {
            assert!(!text.contains(leak), "{leak}");
        }
        // `odd` is read for what is sound in it: its tab shows, without an icon.
        let odd = world.tabs.iter().find(|t| t.id == "bad:odd").unwrap();
        assert_eq!(odd.icon, None);
        assert_eq!(odd.items[0].frame, Frame::Task);
    }
}

#[test]
fn a_compressed_bomb_is_read_only_to_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let bomb = dir.path().join("bomb.jar");
    let mut zip = zip::ZipWriter::new(fs::File::create(&bomb).unwrap());
    zip.start_file(
        "assets/minecraft/lang/en_us.json",
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
    )
    .unwrap();
    let chunk = vec![b' '; 1024 * 1024];
    for _ in 0..64 {
        zip.write_all(&chunk).unwrap();
    }
    zip.finish().unwrap();
    let mut source = Source::open(&bomb).unwrap();
    assert!(
        source
            .read("assets/minecraft/lang/en_us.json", sources::MAX_LANGUAGE)
            .is_none()
    );
    assert!(source.read("assets/../etc", 10).is_none());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    let adv_dir = outside.join("data").join("x").join("advancement");
    fs::create_dir_all(&adv_dir).unwrap();
    fs::write(
        adv_dir.join("root.json"),
        br#"{"display":{"title":"Linked"},"criteria":{}}"#,
    )
    .unwrap();
    let packs = dir.path().join("packs");
    fs::create_dir_all(packs.join("real").join("data")).unwrap();
    std::os::unix::fs::symlink(&outside, packs.join("link")).unwrap();
    std::os::unix::fs::symlink(
        outside.join("data"),
        packs.join("real").join("data").join("x"),
    )
    .unwrap();
    let mut input = inputs(dir.path(), "en");
    input.datapacks = vec![packs.join("link"), packs.join("real")];
    let world = world(&input, None).unwrap();
    assert!(!serde_json::to_string(&world).unwrap().contains("Linked"));

    let save = dir.path().join("save");
    fs::create_dir_all(save.join("advancements")).unwrap();
    let uuid = uuid::Uuid::new_v4();
    fs::write(dir.path().join("p.json"), player(&["minecraft:story/root"])).unwrap();
    std::os::unix::fs::symlink(
        dir.path().join("p.json"),
        save.join("advancements")
            .join(format!("{}.json", uuid.hyphenated())),
    )
    .unwrap();
    assert!(player_file(&save, &uuid).is_none());
}

#[test]
fn descriptions_are_remembered_until_a_jar_changes() {
    let dir = tempfile::tempdir().unwrap();
    let input = inputs(dir.path(), "en");
    let first = catalog(&input).unwrap();
    let again = catalog(&input).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    std::thread::sleep(std::time::Duration::from_millis(20));
    jar(
        &input.mod_jars[0],
        &[(
            "data/farmersdelight/advancement/main/root.json",
            br#"{"display":{"title":"Changed"},"criteria":{}}"#.to_vec(),
        )],
    );
    let changed = catalog(&input).unwrap();
    assert!(!Arc::ptr_eq(&first, &changed));
    assert!(changed.shown.iter().any(|s| s.title == "Changed"));
}

/// A look at a real game: `ADV_JAR`, `ADV_INDEX`, `ADV_OBJECTS` name its jar,
/// asset index and objects folder (`cargo test real_game -- --ignored`).
#[test]
#[ignore = "needs a game jar"]
fn real_game() {
    let (Ok(jar), Ok(index), Ok(objects)) = (
        std::env::var("ADV_JAR"),
        std::env::var("ADV_INDEX"),
        std::env::var("ADV_OBJECTS"),
    ) else {
        return;
    };
    for language in ["en", "ru", "ar"] {
        let input = Inputs {
            game_jar: jar.clone().into(),
            assets: Some((index.clone().into(), objects.clone().into())),
            mod_jars: Vec::new(),
            datapacks: Vec::new(),
            language: language.into(),
        };
        let started = std::time::Instant::now();
        let world = world(&input, None).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        // 1.12.2 shows 55, 26.3 shows 126.
        assert!(world.total >= 55, "{}", world.total);
        assert!(world.tabs.len() >= 5);
        assert!(world.tabs.iter().all(|t| !t.title.is_empty()));
        // Most items have a texture of their own.
        assert!(world.icons.len() * 2 >= world.total);
    }
}

#[test]
fn what_a_game_took_is_told_by_the_criteria_times() {
    let file = br#"{
        "minecraft:story/root": {"criteria": {"a": "2026-11-14 09:00:00 +0000"}, "done": true},
        "minecraft:story/mine_stone": {"criteria": {"a": "2026-11-14 12:30:00 +0300"}, "done": true},
        "minecraft:story/smelt_iron": {"criteria": {"a": "2026-11-14 10:00:00 +0000",
            "b": "2026-11-14 10:05:00 +0000"}, "done": true},
        "minecraft:story/mine_diamond": {"criteria": {"a": "2026-11-14 11:00:00 +0000"}, "done": false},
        "minecraft:story/goal": {"criteria": {"a": "junk", "b": 7}, "done": true},
        "DataVersion": 4556
    }"#;
    let progress = Progress::parse(file);
    let since = chrono::DateTime::parse_from_rfc3339("2026-11-14T09:30:00Z")
        .unwrap()
        .timestamp();
    let mut taken: Vec<_> = progress
        .done_at()
        .filter(|(_, at)| at.is_some_and(|at| at >= since))
        .map(|(id, _)| id)
        .collect();
    taken.sort_unstable();
    // 12:30 +0300 is 09:30 UTC; not done or undated ones never count.
    assert_eq!(
        taken,
        ["minecraft:story/mine_stone", "minecraft:story/smelt_iron"]
    );
}

/// A look at real mods: `ADV_JAR` as in `real_game`, `ADV_MODS` a folder of
/// mod jars (`cargo test real_mods -- --ignored --nocapture`).
#[test]
#[ignore = "needs a game jar and mods"]
#[allow(clippy::print_stdout)]
fn real_mods() {
    let (Ok(jar), Ok(mods)) = (std::env::var("ADV_JAR"), std::env::var("ADV_MODS")) else {
        return;
    };
    let mut mod_jars: Vec<std::path::PathBuf> = std::fs::read_dir(&mods)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "jar"))
        .collect();
    mod_jars.sort();
    let input = Inputs {
        game_jar: jar.into(),
        assets: None,
        mod_jars,
        datapacks: Vec::new(),
        language: std::env::var("ADV_LANG").unwrap_or_else(|_| "ru".into()),
    };
    let input = Inputs {
        assets: std::env::var("ADV_INDEX")
            .ok()
            .zip(std::env::var("ADV_OBJECTS").ok())
            .map(|(i, o)| (i.into(), o.into())),
        ..input
    };
    let player = std::env::var("ADV_PLAYER")
        .ok()
        .map(|p| fs::read(p).unwrap());
    let world = world(&input, player.as_deref()).unwrap();
    if let Ok(out) = std::env::var("ADV_DUMP") {
        fs::write(out, serde_json::to_vec(&world).unwrap()).unwrap();
    }
    if let Ok(out) = std::env::var("ADV_ICONS_OUT") {
        let mut html = String::from("<body style='background:#f3f5f0;font:12px sans-serif'>");
        for tab in world.tabs.iter().filter(|t| t.origin == Origin::Mod) {
            html.push_str(&format!("<h3>{}</h3>", tab.title));
            for item in &tab.items {
                if let Some(url) = item.icon.as_ref().and_then(|i| world.icons.get(i)) {
                    html.push_str(&format!(
                        "<img src='{url}' width=32 height=32 style='image-rendering:pixelated;margin:2px'>"
                    ));
                }
            }
        }
        fs::write(out, html).unwrap();
    }
    for tab in &world.tabs {
        let keyish: Vec<_> = tab
            .items
            .iter()
            .filter_map(|i| i.title.as_deref())
            .filter(|t| !t.contains(' ') && t.contains('.'))
            .collect();
        let no_icon = tab
            .items
            .iter()
            .filter(|i| {
                i.title.is_some() && i.icon.as_ref().is_none_or(|k| !world.icons.contains_key(k))
            })
            .count();
        let no_text = tab
            .items
            .iter()
            .filter(|i| i.description.as_deref().is_some_and(str::is_empty))
            .count();
        let parts = tab.items.iter().filter(|i| i.parts.is_some()).count();
        if std::env::var("ADV_PARTS").is_ok() {
            for item in tab.items.iter().filter(|i| !i.left.is_empty()) {
                let names: Vec<_> = item
                    .left
                    .iter()
                    .take(6)
                    .map(|p| (&p.name, p.icon.is_some()))
                    .collect();
                println!("  {} {:?}", item.id, names);
            }
        }
        if std::env::var("ADV_MISSING").is_ok() {
            let missing: Vec<_> = tab
                .items
                .iter()
                .filter(|i| {
                    i.title.is_some()
                        && i.icon.as_ref().is_none_or(|k| !world.icons.contains_key(k))
                })
                .map(|i| i.id.as_str())
                .collect();
            println!("  missing {missing:?}");
        }
        println!(
            "{} [{:?}] {} items, keys {}, no icon {}, no description {}, parts {} {:?}",
            tab.id,
            tab.origin,
            tab.total,
            keyish.len(),
            no_icon,
            no_text,
            parts,
            keyish.iter().take(3).collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_players_file_is_found_where_the_game_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let save = dir.path().join("save");
    let uuid = uuid::Uuid::new_v4();
    let name = format!("{}.json", uuid.hyphenated());
    assert!(player_file(&save, &uuid).is_none());

    // Before 26.1: the save's own `advancements` folder.
    fs::create_dir_all(save.join("advancements")).unwrap();
    fs::write(save.join("advancements").join(&name), b"old").unwrap();
    assert_eq!(player_file(&save, &uuid).as_deref(), Some(&b"old"[..]));

    // Since 26.1: `players/advancements`, which wins over a file the game left.
    fs::create_dir_all(save.join("players").join("advancements")).unwrap();
    fs::write(
        save.join("players").join("advancements").join(&name),
        b"new",
    )
    .unwrap();
    assert_eq!(player_file(&save, &uuid).as_deref(), Some(&b"new"[..]));
    assert!(player_file(&save, &uuid::Uuid::new_v4()).is_none());
}

/// A datapack folder whose `data/<namespace>` is a link, and a mod jar left as a
/// pipe, give nothing, and nothing waits on the pipe.
#[cfg(unix)]
#[test]
fn a_linked_datapack_folder_or_a_piped_jar_gives_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join("advancement")).unwrap();
    std::fs::write(outside.join("advancement/x.json"), b"{}").unwrap();
    let pack = dir.path().join("world/datapacks/pack");
    std::fs::create_dir_all(pack.join("data")).unwrap();
    std::os::unix::fs::symlink(&outside, pack.join("data/ns")).unwrap();
    let mut source = Source::open(&pack).unwrap();
    assert_eq!(source.read("data/ns/advancement/x.json", 1024), None);
    let jar = dir.path().join("game/mods/pipe.jar");
    std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
    crate::test_script::fifo(&jar);
    let started = std::time::Instant::now();
    assert!(Source::open(&jar).is_none());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

/// A player file left as a pipe gives nothing at once, and one in a linked
/// `advancements` or `players` folder is not read.
#[cfg(unix)]
#[test]
fn a_piped_or_linked_players_file_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let save = dir.path().join("saves/world");
    let uuid = uuid::Uuid::new_v4();
    let name = format!("{}.json", uuid.hyphenated());
    fs::create_dir_all(save.join("advancements")).unwrap();
    crate::test_script::fifo(save.join("advancements").join(&name));
    let started = std::time::Instant::now();
    assert!(player_file(&save, &uuid).is_none());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));

    let outside = dir.path().join("outside");
    fs::create_dir_all(outside.join("advancements")).unwrap();
    fs::write(outside.join("advancements").join(&name), b"outside").unwrap();
    fs::remove_dir_all(save.join("advancements")).unwrap();
    std::os::unix::fs::symlink(outside.join("advancements"), save.join("advancements")).unwrap();
    assert!(
        player_file(&save, &uuid).is_none(),
        "a linked advancements folder"
    );
    std::os::unix::fs::symlink(&outside, save.join("players")).unwrap();
    assert!(
        player_file(&save, &uuid).is_none(),
        "a linked players folder"
    );
}

#[test]
fn a_texture_header_claiming_a_huge_picture_is_refused_before_any_room_is_taken() {
    for (w, h) in [(1_000_000, 2_000_000_000), (16, 2_000_000_000)] {
        let png = crate::icons::png_claiming(w, h);
        assert!(sources::square(&png, true).is_none(), "{w}x{h}");
        assert!(sources::picture_png(&png, 512, true).is_none(), "{w}x{h}");
    }
}
