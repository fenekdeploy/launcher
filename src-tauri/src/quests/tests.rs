use std::fs;
use std::path::Path;

use super::*;

const PLAYER: &str = "4f0b2c3e-5a1d-4c7e-9f00-1234567890ab";

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A book of two chapters as FTB Quests 1.21 writes it, words in `lang/`.
fn book_in(game: &Path) {
    let q = game.join("config/ftbquests/quests");
    write(
        &q.join("data.snbt"),
        "{\n\tdefault_quest_shape: \"circle\"\n\tversion: 13\n}",
    );
    write(
        &q.join("chapter_groups.snbt"),
        "{ chapter_groups: [{ id: \"75EEABA47B96FB27\" }] }",
    );
    write(
        &q.join("chapters/main.snbt"),
        r#"{
	filename: "main"
	group: ""
	id: "1385B715792E61A1"
	order_index: 0
	quests: [
		{ id: "0000000000000001", tasks: [{ id: "00000000000000A1", type: "checkmark" }], x: 0.0d, y: 0.0d }
		{
			dependencies: ["0000000000000001"]
			id: "0000000000000002"
			tasks: [
				{ id: "00000000000000A2", type: "item", item: { id: "minecraft:bread", count: 1 }, count: 5L }
				{ id: "00000000000000A3", type: "item", item: "minecraft:apple" }
			]
			x: 2.0d
			y: -1.5d
			shape: "hexagon"
		}
		{ dependencies: ["0000000000000004", "0000000000000002"], id: "0000000000000003", tasks: [{ id: "00000000000000A4", type: "checkmark" }], x: 4.0d, y: 0.0d }
		{ id: "0000000000000004", invisible: true, tasks: [{ id: "00000000000000A5", type: "checkmark" }] }
	]
}"#,
    );
    write(
        &q.join("chapters/second.snbt"),
        r#"{
	filename: "farming_and_food"
	group: "75EEABA47B96FB27"
	id: "2DC098D278B9E2FB"
	order_index: 0
	quests: [
		{ id: "0000000000000010", optional: true, tasks: [{ id: "00000000000000B1", type: "checkmark" }] }
		{ id: "0000000000000011", tasks: [{ id: "00000000000000B2", type: "checkmark" }] }
	]
}"#,
    );
    write(
        &q.join("lang/en_us.snbt"),
        r#"{
	chapter.1385B715792E61A1.title: "&6Welcome"
	quest.0000000000000001.title: "First steps"
	quest.0000000000000001.quest_subtitle: "Look around"
	quest.0000000000000002.title: "Food \\& drink"
	quest.0000000000000002.quest_desc: ["{image:ftbquests:x.png}", "", "Bring some &abread&r."]
	quest.0000000000000003.title: "Third"
	quest.0000000000000010.title: "Optional one"
	quest.0000000000000011.title: "Plain one"
}"#,
    );
    write(
        &q.join("lang/ru_ru.snbt"),
        "{ quest.0000000000000001.title: \"Первые шаги\" }",
    );
}

fn inputs(language: &str) -> Inputs {
    Inputs {
        game_jar: "/nonexistent/game.jar".into(),
        assets: None,
        mod_jars: Vec::new(),
        datapacks: Vec::new(),
        language: language.to_owned(),
    }
}

#[test]
fn a_book_reads_in_the_book_s_order_with_its_words() {
    let dir = tempfile::tempdir().unwrap();
    book_in(dir.path());
    let book = book::read_book(dir.path(), "en_us").unwrap();
    let titles: Vec<_> = book.chapters.iter().map(|c| c.title.clone()).collect();
    // No group first, then by group; a chapter without a title takes its file's name.
    assert_eq!(
        titles,
        [
            Some("Welcome".to_owned()),
            Some("Farming and food".to_owned())
        ]
    );
    let quest = &book.chapters[0].quests[1];
    assert_eq!(quest.title.as_deref(), Some("Food & drink"));
    assert_eq!(quest.description.as_deref(), Some("Bring some bread."));
    assert_eq!(quest.tasks[0].item.as_deref(), Some("minecraft:bread"));
    assert_eq!(quest.tasks[0].count, 5);
    assert_eq!(quest.tasks[1].item.as_deref(), Some("minecraft:apple"));
    assert_eq!((quest.x, quest.y), (2.0, -1.5));
    assert_eq!(quest.shape.as_deref(), Some("hexagon"));
    let ru = book::read_book(dir.path(), "ru_ru").unwrap();
    assert_eq!(
        ru.chapters[0].quests[0].title.as_deref(),
        Some("Первые шаги")
    );
    // `en_us` stands where the language has no word.
    assert_eq!(ru.chapters[0].quests[2].title.as_deref(), Some("Third"));
}

#[test]
fn a_world_shows_what_its_team_did() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    book_in(&game);
    let save = game.join("saves/World");
    write(
        &save.join(format!("ftbquests/{PLAYER}.snbt")),
        r#"{
	completed: { "0000000000000001": 1763100000000L }
	started: { "0000000000000002": 1763100000001L }
	task_progress: { "00000000000000A2": 5L, "00000000000000A3": 0L }
	uuid: "4f0b2c3e-5a1d-4c7e-9f00-1234567890ab"
}"#,
    );
    let player = uuid::Uuid::parse_str(PLAYER).unwrap();
    let found = world(&game, &inputs("en"), &save, Some(&player)).unwrap();
    assert!(found.played);
    // The invisible quest is not counted until done.
    assert_eq!((found.done, found.total), (1, 5));
    let main = &found.chapters[0];
    assert_eq!((main.done, main.total), (1, 3));
    let states: Vec<_> = main.quests.iter().map(|q| q.state).collect();
    assert_eq!(states, [State::Done, State::Open, State::Locked]);
    let food = &main.quests[1];
    assert_eq!(food.tasks, Some((1, 2)));
    assert_eq!(food.shape, "hexagon");
    assert_eq!(main.quests[0].shape, "circle");
    assert_eq!(main.quests[0].description.as_deref(), Some("Look around"));
    assert_eq!(main.quests[2].after.as_deref(), Some("Food & drink"));
    // The invisible quest it also waits for is neither named nor drawn.
    assert_eq!(main.quests[2].dependencies, ["0000000000000002"]);
    // The begun chapter's open quest only; the other chapter is not begun.
    assert_eq!(found.next, ["0000000000000002"]);
}

#[test]
fn a_world_never_played_offers_the_first_chapter() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    book_in(&game);
    let save = game.join("saves/World");
    fs::create_dir_all(&save).unwrap();
    let found = world(&game, &inputs("en"), &save, None).unwrap();
    assert!(!found.played);
    assert_eq!(found.done, 0);
    assert_eq!(found.next, ["0000000000000001"]);
}

#[test]
fn a_party_s_file_is_found_by_its_players() {
    let dir = tempfile::tempdir().unwrap();
    let save = dir.path();
    write(
        &save.join("ftbquests/11111111-1111-1111-1111-111111111111.snbt"),
        "{ completed: { \"01\": 1L } }",
    );
    write(
        &save.join("ftbquests/22222222-2222-2222-2222-222222222222.snbt"),
        &format!("{{ completed: {{ \"02\": 1L }}, player_data: {{ \"{PLAYER}\": {{ }} }} }}"),
    );
    let player = uuid::Uuid::parse_str(PLAYER).unwrap();
    let found = progress::read_progress(save, Some(&player)).unwrap();
    assert!(found.completed.contains("0000000000000002"));
    // Two teams and none of them the player's: nothing is guessed.
    let other = uuid::Uuid::parse_str("33333333-3333-3333-3333-333333333333").unwrap();
    assert_eq!(progress::read_progress(save, Some(&other)), None);
}

#[test]
fn a_shared_world_shows_each_player_s_team() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("server");
    book_in(&game);
    let save = game.join("world");
    let kira = uuid::Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let tim = uuid::Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap();
    let alex = uuid::Uuid::parse_str(PLAYER).unwrap();
    let party = "33333333-3333-3333-3333-333333333333";
    // Kira plays alone; Tim's own team stays behind once he joins Alex's party.
    write(
        &save.join(format!("ftbquests/{kira}.snbt")),
        "{ completed: { \"01\": 1L, \"02\": 1L } }",
    );
    write(
        &save.join(format!("ftbquests/{tim}.snbt")),
        "{ completed: { \"01\": 1L, \"02\": 1L, \"03\": 1L } }",
    );
    write(
        &save.join(format!("ftbquests/{party}.snbt")),
        &format!(
            "{{ completed: {{ \"01\": 1L }}, player_data: {{ \"{tim}\": {{ }}, \"{alex}\": {{ }} }} }}"
        ),
    );
    // A team nobody here leads to is not shown.
    write(
        &save.join("ftbquests/44444444-4444-4444-4444-444444444444.snbt"),
        "{ completed: { \"01\": 1L } }",
    );
    let other = uuid::Uuid::parse_str("55555555-5555-5555-5555-555555555555").unwrap();
    let players = vec![
        ("Kira".to_owned(), vec![other, kira]),
        ("Tim".to_owned(), vec![tim]),
        ("Alex".to_owned(), vec![alex]),
        ("New".to_owned(), vec![other]),
    ];
    let found = shared(&game, &inputs("en"), &save, &players, "tim").unwrap();
    let done: Vec<_> = found.players.iter().map(|p| p.done).collect();
    assert_eq!(done, [Some(2), Some(1), Some(1), None]);
    assert_eq!(found.players[1].team.as_deref(), Some(party));
    assert_eq!(found.players[1].team, found.players[2].team);
    assert_eq!(found.players[3].team, None);
    // The book is the chosen player's party's.
    assert!(found.quests.played);
    assert_eq!(found.quests.done, 1);
    // Who did each quest, for the heads on the map: a party's players each.
    let by: Vec<(&str, Vec<&str>)> = found
        .done_by
        .iter()
        .map(|(id, nicks)| (id.as_str(), nicks.iter().map(String::as_str).collect()))
        .collect();
    assert_eq!(
        by,
        [
            ("0000000000000001", vec!["Kira", "Tim", "Alex"]),
            ("0000000000000002", vec!["Kira"]),
        ]
    );
    // A nick that is not among the players gets the book with nothing done.
    let none = shared(&game, &inputs("en"), &save, &players, "Steve").unwrap();
    assert!(!none.quests.played);
    assert_eq!(none.quests.done, 0);
    // No book, no quests.
    assert_eq!(shared(&save, &inputs("en"), &save, &players, "Tim"), None);
}

#[test]
fn a_save_s_players_are_named_by_the_game_s_cache_and_own_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path();
    let save = game.join("saves/World");
    let me = uuid::Uuid::parse_str(PLAYER).unwrap();
    let friend = "11111111-1111-1111-1111-111111111111";
    let stranger = "22222222-2222-2222-2222-222222222222";
    // No progress: nobody, whatever the cache says.
    assert!(save_players(game, &save, &[(me, "Alex".to_owned())]).is_empty());
    write(&save.join(format!("ftbquests/{me}.snbt")), "{ }");
    write(&save.join(format!("ftbquests/{friend}.snbt")), "{ }");
    write(&save.join(format!("ftbquests/{stranger}.snbt")), "{ }");
    write(
        &game.join("usercache.json"),
        &format!(
            r#"[{{"name":"Kira_Mine","uuid":"{friend}"}},{{"name":"<b>x</b>","uuid":"{stranger}"}},{{"name":"Junk"}},7]"#
        ),
    );
    let found = save_players(game, &save, &[(me, "Alex".to_owned())]);
    let names: Vec<_> = found.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Kira_Mine", "Alex"]);
    assert_eq!(found[1].1, [me]);
    // A cache of junk names nobody.
    write(&game.join("usercache.json"), "{ not json");
    assert_eq!(save_players(game, &save, &[]), Vec::new());
}

#[test]
fn junk_books_and_progress_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path();
    // No data.snbt: no book.
    write(
        &game.join("config/ftbquests/quests/chapters/a.snbt"),
        "{ id: \"01\", quests: [] }",
    );
    assert_eq!(book::read_book(game, "en_us"), None);
    write(&game.join("config/ftbquests/quests/data.snbt"), "{ }");
    // A chapter of junk, ids that are no ids and paths are skipped.
    write(
        &game.join("config/ftbquests/quests/chapters/b.snbt"),
        "{ id: \"zz\" quests: [ }",
    );
    write(
        &game.join("config/ftbquests/quests/chapters/c.snbt"),
        r#"{ id: "../../etc", quests: [{ id: "01" }] }"#,
    );
    write(
        &game.join("config/ftbquests/quests/chapters/d.snbt"),
        r##"{ id: "0D", quests: [
			{ id: "not hex" }
			{ id: "02", icon: "../../x", x: 1e300, size: 99.0d, shape: "<b>",
			  tasks: [{ id: "03", type: "Item!", item: "#minecraft:logs", count: -4 }] }
		] }"##,
    );
    let book = book::read_book(game, "en_us").unwrap();
    let chapter = book
        .chapters
        .iter()
        .find(|c| c.id == "000000000000000D")
        .unwrap();
    assert_eq!(chapter.quests.len(), 1);
    let quest = &chapter.quests[0];
    assert_eq!(quest.icon, None);
    assert_eq!(quest.x, 10_000.0);
    assert_eq!(quest.size, 4.0);
    assert_eq!(quest.shape, None);
    assert_eq!(quest.tasks[0].kind, "");
    assert_eq!(quest.tasks[0].item, None);
    assert_eq!(quest.tasks[0].count, 1);
    // A chapter file past the size bound is not read.
    let big = format!("{{ id: \"0E\", pad: \"{}\" }}", "a".repeat(60_000));
    let mut text = String::from("[");
    while text.len() < book::MAX_FILE as usize + 10 {
        text.push_str(&big);
    }
    text.push(']');
    write(&game.join("config/ftbquests/quests/chapters/e.snbt"), &text);
    let book = book::read_book(game, "en_us").unwrap();
    assert!(book.chapters.iter().all(|c| c.id != "000000000000000E"));
    // A progress file named by no UUID, or of junk, gives nothing.
    write(
        &game.join("save/ftbquests/notauuid.snbt"),
        "{ completed: { \"01\": 1L } }",
    );
    assert_eq!(progress::read_progress(&game.join("save"), None), None);
    write(
        &game.join("save/ftbquests/44444444-4444-4444-4444-444444444444.snbt"),
        "{ completed: [ junk",
    );
    assert_eq!(progress::read_progress(&game.join("save"), None), None);
}

#[test]
fn colour_codes_and_escapes_leave_plain_words() {
    assert_eq!(book::words("&6Gold &l&nbold&r end"), "Gold bold end");
    assert_eq!(book::words("Bells \\& Whistles"), "Bells & Whistles");
    assert_eq!(book::words("§cRed & plain"), "Red & plain");
    assert_eq!(book::words("A\u{202e}B\u{0007}C"), "ABC");
    assert_eq!(book::quest_id("1a"), Some("000000000000001A".to_owned()));
    assert_eq!(book::quest_id("12345678901234567"), None);
    assert_eq!(book::quest_id("xyz"), None);
    assert_eq!(book::quest_id(""), None);
}

/// A look at a real pack's book: `Q_GAME` is a game folder with
/// `config/ftbquests/quests/`, `Q_JAR` the game jar, `Q_INDEX` and
/// `Q_OBJECTS` its asset index and objects, `Q_MODS` a folder of mod jars, `Q_SAVE` a save (optional), `Q_LANG` a language.
#[test]
#[ignore = "needs a real pack; see the variables"]
#[allow(clippy::print_stdout)]
fn real_book() {
    let (Ok(game), Ok(jar)) = (std::env::var("Q_GAME"), std::env::var("Q_JAR")) else {
        return;
    };
    let mut mod_jars: Vec<std::path::PathBuf> = std::env::var("Q_MODS")
        .ok()
        .and_then(|m| fs::read_dir(m).ok())
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    mod_jars.sort();
    let inputs = Inputs {
        game_jar: jar.into(),
        assets: std::env::var("Q_INDEX")
            .ok()
            .zip(std::env::var("Q_OBJECTS").ok())
            .map(|(i, o)| (i.into(), o.into())),
        mod_jars,
        datapacks: Vec::new(),
        language: std::env::var("Q_LANG").unwrap_or_else(|_| "en".into()),
    };
    let save =
        std::env::var("Q_SAVE").map_or_else(|_| Path::new(&game).join("saves/none"), Into::into);
    let started = std::time::Instant::now();
    let found = world(Path::new(&game), &inputs, &save, None).unwrap();
    println!("read in {:?}", started.elapsed());
    println!(
        "{} of {}, icons {}",
        found.done,
        found.total,
        found.icons.len()
    );
    for c in &found.chapters {
        let named = c.quests.iter().filter(|q| q.title.is_some()).count();
        let drawn = c.quests.iter().filter(|q| q.icon.is_some()).count();
        println!(
            "{}: {} quests, {named} named, {drawn} with icons",
            c.title, c.total
        );
    }
    println!("next {:?}", found.next);
    if let Ok(out) = std::env::var("Q_DUMP") {
        fs::write(out, serde_json::to_string(&found).unwrap()).unwrap();
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = ::png::Encoder::new(&mut out, width, height);
    encoder.set_color(::png::ColorType::Rgba);
    encoder.set_depth(::png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![200; (width * height * 4) as usize])
        .unwrap();
    writer.finish().unwrap();
    out
}

fn jar(path: &Path, files: &[(&str, Vec<u8>)]) {
    use std::io::Write as _;
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn a_map_has_the_book_s_look_and_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    book_in(&game);
    write(
        &game.join("config/ftbquests/quests/chapters/pictures.snbt"),
        r#"{
	id: "3DC098D278B9E2FB"
	images: [
		{ image: "pack:textures/logo.png", x: 1.5d, y: -2.0d, width: 3.0d, height: 1.5d, rotation: 45.0d }
		{ image: "pack:textures/editor.png", dev: true }
		{ image: "pack:textures/missing.png" }
		{ image: "pack:textures/words.txt" }
		{ image: "../../../etc/passwd" }
	]
	quests: [{ id: "0000000000000020", shape: "gear", tasks: [{ id: "00000000000000C1", type: "checkmark" }] }]
}"#,
    );
    let pack = game.join("kubejs/assets/pack/textures");
    fs::create_dir_all(&pack).unwrap();
    fs::write(pack.join("logo.png"), png(40, 20)).unwrap();
    fs::write(pack.join("editor.png"), png(4, 4)).unwrap();
    // A pack's own theme stands before the mod's.
    write(
        &game.join("kubejs/assets/ftbquests/ftb_quests_theme.txt"),
        "[*]\nbackground: ftblibrary:textures/gui/background_squares.png; color=#80FF0000; tile_size=32\nmine: #FF112233\nquest_completed_color: {{mine}}\n",
    );
    let mut ftbq: Vec<(&str, Vec<u8>)> = vec![(
        "assets/ftbquests/ftb_quests_theme.txt",
        b"[*]\nquest_completed_color: #C856FF56\n".to_vec(),
    )];
    let names: Vec<String> = ["circle", "hexagon"]
        .iter()
        .flat_map(|s| {
            ["shape", "background", "outline"]
                .iter()
                .map(move |p| format!("assets/ftbquests/textures/shapes/{s}/{p}.png"))
        })
        .collect();
    for name in &names {
        ftbq.push((name, png(16, 16)));
    }
    // A shape whose texture is not a picture is not drawn.
    ftbq.push((
        "assets/ftbquests/textures/shapes/gear/shape.png",
        b"junk".to_vec(),
    ));
    ftbq.push((
        "assets/ftbquests/textures/shapes/gear/background.png",
        png(16, 16),
    ));
    ftbq.push((
        "assets/ftbquests/textures/shapes/gear/outline.png",
        png(16, 16),
    ));
    let mods = dir.path().join("mods");
    fs::create_dir_all(&mods).unwrap();
    jar(&mods.join("ftbquests.jar"), &ftbq);
    jar(
        &mods.join("ftblibrary.jar"),
        &[(
            "assets/ftblibrary/textures/gui/background_squares.png",
            png(32, 32),
        )],
    );
    let mut inputs = inputs("en");
    inputs.mod_jars = vec![mods.join("ftbquests.jar"), mods.join("ftblibrary.jar")];
    let save = game.join("saves/World");
    fs::create_dir_all(&save).unwrap();

    let found = world(&game, &inputs, &save, None).unwrap();
    let look = found.look.expect("a look");
    assert!(
        look.background
            .as_deref()
            .is_some_and(|b| b.starts_with("data:image/png;base64,"))
    );
    assert_eq!(look.tile, 32);
    assert_eq!(look.tint, "rgba(255, 0, 0, 0.502)");
    assert_eq!(look.colours.done, "rgba(17, 34, 51, 1.000)");
    assert_eq!(look.colours.locked, theme::Colours::default().locked);
    let shapes: Vec<&str> = look.shapes.keys().map(String::as_str).collect();
    assert_eq!(shapes, ["circle", "hexagon"]);
    // Only the picture that is there and meant for players.
    let chapter = found
        .chapters
        .iter()
        .find(|c| c.id == "3DC098D278B9E2FB")
        .unwrap();
    assert_eq!(chapter.images.len(), 1);
    let image = &chapter.images[0];
    assert_eq!(image.picture, "assets/pack/textures/logo.png");
    assert_eq!(
        (image.x, image.y, image.width, image.height, image.rotation),
        (1.5, -2.0, 3.0, 1.5, 45.0)
    );
    assert_eq!(found.pictures.len(), 1);
    assert!(found.pictures["assets/pack/textures/logo.png"].starts_with("data:image/png;base64,"));

    // Without FTB Quests' textures there is no look, and the list is shown.
    let plain = world(&game, &self::inputs("en"), &save, None).unwrap();
    assert!(plain.look.is_none());
}

#[test]
fn a_room_s_book_and_progress_go_to_members_and_read_back_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("server");
    book_in(&game);
    let save = game.join("world");
    let kira = uuid::Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    write(
        &save.join(format!("ftbquests/{kira}.snbt")),
        "{ completed: { \"01\": 1L, \"02\": 1L }, started: { \"03\": 1L }, task_progress: { \"A4\": 0L } }",
    );
    let players = vec![
        ("Kira".to_owned(), vec![kira]),
        ("New".to_owned(), vec![uuid::Uuid::from_u128(9)]),
    ];
    // The host: its book and each member's team.
    let host = book_of(&game, &inputs("en")).unwrap();
    let (body, sha) = outline::body(&host).unwrap();
    let teams = teams_of(&save, &players);
    assert_eq!(teams.len(), 1, "a member with no team sends nothing");
    let bits = outline::bits(&host, &teams[0].2);

    // A member: the book read back, the progress from the bitmaps, the
    // looks from their own jars (here none, as on a computer without them).
    let book = outline::read(&body).unwrap();
    let progress = outline::progress(&book, &bits).unwrap();
    let member = from_host(dir.path(), &inputs("en"), &sha, book, Some(&progress)).unwrap();
    let local = world(&game, &inputs("en"), &save, Some(&kira)).unwrap();
    assert_eq!(member.done, local.done);
    assert_eq!(member.total, local.total);
    assert_eq!(
        serde_json::to_value(&member.chapters).unwrap(),
        serde_json::to_value(&local.chapters).unwrap()
    );
    // Not played yet.
    let book = outline::read(&body).unwrap();
    let none = from_host(dir.path(), &inputs("en"), &sha, book, None).unwrap();
    assert!(!none.played);
    assert_eq!(none.done, 0);
}

/// A book reached through a link the game left for `config/ftbquests`, or a
/// chapter left as a pipe, is not read, and nothing waits on the pipe.
#[cfg(unix)]
#[test]
fn a_linked_book_or_a_piped_chapter_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    write(&outside.join("quests/data.snbt"), "{ }");
    write(
        &outside.join("quests/chapters/a.snbt"),
        "{ id: \"01\", quests: [] }",
    );
    let game = dir.path().join("game");
    std::fs::create_dir_all(game.join("config")).unwrap();
    std::os::unix::fs::symlink(&outside, game.join("config/ftbquests")).unwrap();
    assert_eq!(book::read_book(&game, "en_us"), None);
    std::fs::remove_file(game.join("config/ftbquests")).unwrap();
    write(&game.join("config/ftbquests/quests/data.snbt"), "{ }");
    crate::test_script::fifo(game.join("config/ftbquests/quests/data.snbt.pipe"));
    std::fs::create_dir_all(game.join("config/ftbquests/quests/chapters")).unwrap();
    crate::test_script::fifo(game.join("config/ftbquests/quests/chapters/b.snbt"));
    let started = std::time::Instant::now();
    let _ = book::read_book(&game, "en_us");
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
