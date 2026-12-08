use std::io::Write as _;

use super::*;

fn root() -> (tempfile::TempDir, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    (dir, root)
}

fn id() -> InstanceId {
    "7f000000-0000-4000-8000-000000000042".parse().unwrap()
}

fn put(root: &DataRoot, text: &str) {
    let game = root.game_dir(id());
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join("options.txt"), text).unwrap();
}

fn file(root: &DataRoot) -> String {
    fs::read_to_string(root.game_dir(id()).join("options.txt")).unwrap()
}

/// A jar in the installation's `mods` with these entries.
fn jar(root: &DataRoot, name: &str, entries: &[(&str, &[u8])]) {
    let mods = root.game_dir(id()).join("mods");
    fs::create_dir_all(&mods).unwrap();
    let mut zip = zip::ZipWriter::new(fs::File::create(mods.join(name)).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (entry, bytes) in entries {
        zip.start_file(*entry, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

const MODERN: &str = "version:3955\n\
lang:ru_ru\n\
key_key.attack:key.mouse.left\n\
key_key.saveToolbarActivator:key.keyboard.c\n\
key_key.jei.showRecipe:key.keyboard.r\n\
key_key.create.rotate_menu:key.keyboard.r\n\
key_key.xaero_world_map:key.keyboard.m\n\
key_key.journeymap.map:key.keyboard.m\n\
key_key.zoomify.zoom:key.keyboard.c\n\
key_key.unbound.one:key.keyboard.unknown\n\
key_key.unbound.two:key.keyboard.unknown\n\
key_key.debug.crash:key.keyboard.c\n\
key_key.debug.reloadChunk:key.keyboard.a\n\
key_key.forward:key.keyboard.w\n\
key_key.debug.overlay:key.keyboard.f3\n\
key_key.debug.modifier:key.keyboard.f3\n";

fn ids(groups: &[Group]) -> Vec<(String, Vec<String>)> {
    groups
        .iter()
        .map(|((key, modifier), ids)| {
            let key = match modifier {
                Some(m) => format!("{key}:{m}"),
                None => key.clone(),
            };
            (key, ids.clone())
        })
        .collect()
}

#[test]
fn conflicts_are_two_actions_on_one_key_not_unbound_or_debug_ones() {
    let (read, form) = bound(MODERN, false);
    assert_eq!(form.data, 3955);
    let found = ids(&groups(&read));
    assert_eq!(
        found,
        vec![
            (
                "key.keyboard.c".to_owned(),
                vec![
                    "key.saveToolbarActivator".to_owned(),
                    "key.zoomify.zoom".to_owned()
                ]
            ),
            (
                "key.keyboard.m".to_owned(),
                vec![
                    "key.journeymap.map".to_owned(),
                    "key.xaero_world_map".to_owned()
                ]
            ),
            (
                "key.keyboard.r".to_owned(),
                vec![
                    "key.create.rotate_menu".to_owned(),
                    "key.jei.showRecipe".to_owned()
                ]
            ),
        ]
    );
}

#[test]
fn the_games_own_actions_alone_are_not_a_conflict() {
    let text = "version:3955\nkey_key.pickItem:key.mouse.middle\nkey_key.spectatorHotbar:key.mouse.middle\n";
    let (read, _) = bound(text, false);
    assert!(groups(&read).is_empty());
}

#[test]
fn old_codes_and_forge_modifiers_are_read() {
    // Forge 1.12.2: LWJGL 2 codes, the modifier after the key.
    let text = "key_key.jei.showRecipe:19:NONE\n\
key_key.mod.other:19\n\
key_key.mod.shifted:19:SHIFT\n\
key_key.mod.alsoShifted:19:SHIFT\n\
key_key.mod.mouse:-98:NONE\n\
key_key.pickItem:-98:NONE\n\
key_key.mod.junk:19:HYPER\n\
key_key.mod.nothing:0:NONE\n";
    let (read, form) = bound(text, true);
    assert_eq!(form.data, 0);
    assert!(
        !read
            .iter()
            .any(|b| b.id == "key.mod.junk" || b.id == "key.mod.nothing")
    );
    let found = ids(&groups(&read));
    assert_eq!(
        found,
        vec![
            (
                "key.keyboard.r".to_owned(),
                vec!["key.jei.showRecipe".to_owned(), "key.mod.other".to_owned()]
            ),
            (
                "key.keyboard.r:SHIFT".to_owned(),
                vec![
                    "key.mod.alsoShifted".to_owned(),
                    "key.mod.shifted".to_owned()
                ]
            ),
            (
                "key.mouse.middle".to_owned(),
                vec!["key.mod.mouse".to_owned(), "key.pickItem".to_owned()]
            ),
        ]
    );
    // Without Forge a modifier is not understood, and the line is left out.
    let (plain, _) = bound(text, false);
    assert!(plain.iter().all(|b| b.modifier.is_none()));
    assert!(!plain.iter().any(|b| b.id == "key.mod.shifted"));
}

#[test]
fn thousands_of_lines_are_bounded() {
    let mut text = String::from("version:3955\n");
    for i in 0..5000 {
        text.push_str(&format!("key_key.mod.k{i}:key.keyboard.r\n"));
    }
    let (read, _) = bound(&text, false);
    assert!(read.len() <= MAX_BOUND);
    assert_eq!(groups(&read).len(), 1);
}

#[test]
fn names_come_from_the_jars_in_the_games_language_and_are_cleaned() {
    let (_dir, root) = root();
    put(&root, MODERN);
    jar(
        &root,
        "jei-1.21.1.jar",
        &[
            (
                "fabric.mod.json",
                br#"{"name":"Just Enough Items","id":"jei"}"#,
            ),
            (
                "assets/jei/lang/ru_ru.json",
                "{\"key.jei.showRecipe\":\"\u{a7}6Показать \u{202e}рецепт\"}".as_bytes(),
            ),
            (
                "assets/jei/lang/en_us.json",
                br#"{"key.jei.showRecipe":"Show Recipe","key.other":"Other"}"#,
            ),
        ],
    );
    jar(
        &root,
        "create.jar",
        &[(
            "assets/create/lang/en_us.json",
            br#"{"key.create.rotate_menu":"Rotation menu"}"#,
        )],
    );
    // Before 1.13: `key=value` lines.
    jar(
        &root,
        "zoomify.jar",
        &[(
            "assets/zoomify/lang/en_US.lang",
            b"# comment\nkey.zoomify.zoom=Zoom\n",
        )],
    );
    // Broken JSON: no name, the action still listed.
    jar(
        &root,
        "xaero.jar",
        &[("assets/xaero/lang/en_us.json", b"{\"key.xaero_world_map\":")],
    );
    // A language file over the limit is not read.
    let mut huge = String::from("{\"key.journeymap.map\":\"Big map\",\"x\":\"");
    huge.push_str(&"a".repeat(MAX_LANG as usize + 10));
    huge.push_str("\"}");
    jar(
        &root,
        "journeymap.jar",
        &[("assets/journeymap/lang/en_us.json", huge.as_bytes())],
    );
    // Not a jar at all.
    let mods = root.game_dir(id()).join("mods");
    fs::write(mods.join("broken.jar"), b"not a zip").unwrap();

    let shown = view(&root, id(), false, false).unwrap();
    assert_eq!(shown.conflicts.len(), 3);
    assert!(!shown.locked);
    let action = |key: &str, id: &str| {
        shown
            .conflicts
            .iter()
            .find(|c| c.key == key)
            .unwrap()
            .actions
            .iter()
            .find(|a| a.id == id)
            .unwrap()
            .clone()
    };
    let jei = action("key.keyboard.r", "key.jei.showRecipe");
    assert_eq!(jei.name.as_deref(), Some("Показать рецепт"));
    assert_eq!(jei.owner.as_deref(), Some("Just Enough Items"));
    let create = action("key.keyboard.r", "key.create.rotate_menu");
    assert_eq!(create.name.as_deref(), Some("Rotation menu"));
    assert_eq!(create.owner.as_deref(), Some("create"));
    assert_eq!(
        action("key.keyboard.c", "key.zoomify.zoom").name.as_deref(),
        Some("Zoom")
    );
    let toolbar = action("key.keyboard.c", "key.saveToolbarActivator");
    assert!(toolbar.vanilla);
    assert_eq!(toolbar.owner, None);
    assert_eq!(action("key.keyboard.m", "key.xaero_world_map").name, None);
    assert_eq!(action("key.keyboard.m", "key.journeymap.map").name, None);
    // The cache is kept and used again.
    assert!(root.instance_dir(id()).join(NAMES_FILE).is_file());
    let again = view(&root, id(), false, false).unwrap();
    assert_eq!(again, shown);
}

#[test]
fn names_are_cut_and_stripped() {
    assert_eq!(clean_name("§aGreen §lbold"), "Green bold");
    assert_eq!(clean_name("a\u{202e}b\u{2066}c\nd\te"), "a b c d e");
    assert_eq!(clean_name(&"я".repeat(200)).chars().count(), MAX_NAME);
    assert_eq!(clean_name("  \u{200f} "), "");
}

#[test]
fn only_wanted_names_are_taken_from_a_lang_file() {
    let wanted: BTreeSet<String> = ["key.a".to_owned()].into_iter().collect();
    let mut text = String::from("{");
    for i in 0..5000 {
        text.push_str(&format!("\"key.x{i}\":\"x\","));
    }
    text.push_str("\"key.a\":\"A\"}");
    let names = names_in(&text, true, &wanted);
    assert_eq!(names.len(), 1);
    assert_eq!(names["key.a"], "A");
    assert!(names_in("[1,2]", true, &wanted).is_empty());
    assert!(names_in("key.a", false, &wanted).is_empty());
}

#[test]
fn only_language_entries_are_ranked() {
    assert_eq!(lang_rank("assets/jei/lang/ru_ru.json", "ru_ru"), Some(0));
    assert_eq!(lang_rank("assets/jei/lang/en_US.lang", "ru_ru"), Some(1));
    assert_eq!(lang_rank("assets/jei/lang/de_de.json", "ru_ru"), None);
    assert_eq!(lang_rank("assets/jei/lang/x/en_us.json", "ru_ru"), None);
    assert_eq!(lang_rank("assets//lang/en_us.json", "ru_ru"), None);
    assert_eq!(lang_rank("data/jei/lang/en_us.json", "ru_ru"), None);
    assert_eq!(game_language("lang:ru_ru\n"), "ru_ru");
    assert_eq!(game_language("lang:\"ru_RU\"\n"), "ru_ru");
    assert_eq!(game_language("lang:../../x\n"), "en_us");
    assert_eq!(game_language(""), "en_us");
}

#[test]
fn only_known_keys_are_written() {
    for key in [
        "key.keyboard.b",
        "key.keyboard.f12",
        "key.keyboard.keypad.0",
        "key.mouse.left",
        "key.mouse.5",
        NO_KEY,
    ] {
        assert!(writable_key(key), "{key}");
    }
    for key in [
        "",
        "key.keyboard.",
        "key.keyboard.b\nkey_key.x:y",
        "key.mouse.99",
        "scancode.12",
        "key.keyboard.world.1",
        "B",
        "key.keyboard.b:SHIFT",
    ] {
        assert!(!writable_key(key), "{key}");
    }
}

#[test]
fn a_key_is_set_in_the_files_own_form() {
    let (_dir, root) = root();
    put(&root, MODERN);
    super::super::set_key(
        &root,
        id(),
        "key_key.jei.showRecipe",
        "key.keyboard.b",
        &[],
        false,
    )
    .unwrap();
    let text = file(&root);
    assert!(
        text.contains("key_key.jei.showRecipe:key.keyboard.b\n"),
        "{text}"
    );
    assert!(text.contains("key_key.create.rotate_menu:key.keyboard.r\n"));
    let after = view(&root, id(), false, false).unwrap();
    assert_eq!(after.conflicts.len(), 2);

    // An action not in the file is refused.
    let err = super::super::set_key(
        &root,
        id(),
        "key_key.none.here",
        "key.keyboard.b",
        &[],
        false,
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    // A line break never reaches the file.
    let err = super::super::set_key(
        &root,
        id(),
        "key_key.jei.showRecipe",
        "key.keyboard.b\nlastServer:x",
        &[],
        false,
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert!(!file(&root).contains("lastServer"));
}

#[test]
fn old_versions_get_codes_and_forge_a_modifier() {
    let (_dir, root) = root();
    put(
        &root,
        "key_key.jei.showRecipe:19:NONE\nkey_key.mod.other:19\n",
    );
    super::super::set_key(
        &root,
        id(),
        "key_key.jei.showRecipe",
        "key.keyboard.b:SHIFT",
        &[],
        true,
    )
    .unwrap();
    assert!(
        file(&root).contains("key_key.jei.showRecipe:48:SHIFT\n"),
        "{}",
        file(&root)
    );
    super::super::set_key(&root, id(), "key_key.mod.other", NO_KEY, &[], true).unwrap();
    assert!(
        file(&root).contains("key_key.mod.other:0\n"),
        "{}",
        file(&root)
    );
    assert!(view(&root, id(), true, false).unwrap().conflicts.is_empty());
}

#[test]
fn the_intermediate_snapshots_are_not_written() {
    let (_dir, root) = root();
    put(
        &root,
        "version:1400\nkey_key.jei.showRecipe:key.r\nkey_key.mod:key.r\n",
    );
    assert!(view(&root, id(), false, false).unwrap().locked);
    let err = super::super::set_key(
        &root,
        id(),
        "key_key.jei.showRecipe",
        "key.keyboard.b",
        &[],
        false,
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_shared_key_goes_to_the_kept_values() {
    let (_dir, root) = root();
    put(&root, MODERN);
    let groups = [options::Group::Controls];
    super::super::set_key(
        &root,
        id(),
        "key_key.jei.showRecipe",
        "key.keyboard.b",
        &groups,
        false,
    )
    .unwrap();
    let kept = fs::read_to_string(root.path().join("game-settings.json")).unwrap();
    assert!(
        kept.contains("\"key_key.jei.showRecipe\": \"key.keyboard.b\"")
            || kept.contains("\"key_key.jei.showRecipe\":\"key.keyboard.b\""),
        "{kept}"
    );
}

#[test]
fn not_in_the_way_holds_until_another_action_comes() {
    let (_dir, root) = root();
    put(&root, MODERN);
    add_fine(
        &root,
        id(),
        FineEntry {
            key: "key.keyboard.r".to_owned(),
            modifier: None,
            actions: vec![
                "key.create.rotate_menu".to_owned(),
                "key.jei.showRecipe".to_owned(),
            ],
            pack: false,
        },
    )
    .unwrap();
    let shown = view(&root, id(), false, false).unwrap();
    assert_eq!(shown.conflicts.len(), 2);
    assert_eq!(shown.fine, 1);
    // A third action on R brings the conflict back.
    put(
        &root,
        &format!("{MODERN}key_key.third.one:key.keyboard.r\n"),
    );
    let back = view(&root, id(), false, false).unwrap();
    assert_eq!(back.conflicts.len(), 3);
    assert_eq!(back.fine, 0);
}

#[test]
fn a_damaged_fine_file_reads_as_none_and_stays_bounded() {
    let (_dir, root) = root();
    put(&root, MODERN);
    let path = root.instance_dir(id()).join(FINE_FILE);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    for junk in ["{", "[]", "{\"fine\":[{\"key\":1}]}", "\u{0}\u{1}"] {
        fs::write(&path, junk).unwrap();
        assert!(read_fine(&root, id()).is_empty(), "{junk}");
    }
    fs::write(&path, "x".repeat(MAX_FINE_BYTES as usize + 1)).unwrap();
    assert!(read_fine(&root, id()).is_empty());
    fs::remove_file(&path).unwrap();
    for i in 0..(MAX_FINE + 30) {
        add_fine(
            &root,
            id(),
            FineEntry {
                key: format!("key.keyboard.k{i}"),
                modifier: None,
                actions: vec!["key.a".to_owned(), "key.b".to_owned()],
                pack: false,
            },
        )
        .unwrap();
    }
    let fine = read_fine(&root, id());
    assert_eq!(fine.len(), MAX_FINE);
    assert_eq!(
        fine.last().unwrap().key,
        format!("key.keyboard.k{}", MAX_FINE + 29)
    );
    // Junk entries are refused.
    for entry in [
        FineEntry {
            key: "key.keyboard.r\n".to_owned(),
            modifier: None,
            actions: vec!["key.a".to_owned(), "key.b".to_owned()],
            pack: false,
        },
        FineEntry {
            key: "key.keyboard.r".to_owned(),
            modifier: Some("HYPER".to_owned()),
            actions: vec!["key.a".to_owned(), "key.b".to_owned()],
            pack: false,
        },
        FineEntry {
            key: "key.keyboard.r".to_owned(),
            modifier: None,
            actions: vec!["key.a".to_owned()],
            pack: false,
        },
    ] {
        assert!(add_fine(&root, id(), entry).is_err());
    }
}

#[test]
fn taken_names_the_other_actions_on_a_key() {
    let (_dir, root) = root();
    put(&root, MODERN);
    let on_m = taken(
        &root,
        id(),
        MODERN,
        false,
        "key.jei.showRecipe",
        "key.keyboard.m",
        None,
    );
    let ids: Vec<&str> = on_m.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["key.journeymap.map", "key.xaero_world_map"]);
    assert!(
        taken(
            &root,
            id(),
            MODERN,
            false,
            "key.jei.showRecipe",
            "key.keyboard.b",
            None
        )
        .is_empty()
    );
    // Its own key is not "taken" by itself.
    let own = taken(
        &root,
        id(),
        MODERN,
        false,
        "key.forward",
        "key.keyboard.w",
        None,
    );
    assert!(own.is_empty());
}

#[test]
fn no_file_means_no_conflicts() {
    let (_dir, root) = root();
    let none = view(&root, id(), false, true).unwrap();
    assert!(none.conflicts.is_empty());
    assert!(none.running);
}

/// A `mods/` the game in the sandbox replaced with a link lends no names: the
/// jars behind it are never read.
#[cfg(unix)]
#[test]
fn a_linked_mods_folder_lends_no_names() {
    let (_dir, root) = root();
    put(&root, MODERN);
    jar(
        &root,
        "jei.jar",
        &[(
            "assets/jei/lang/en_us.json",
            br#"{"key.jei.showRecipe":"Show Recipe"}"#,
        )],
    );
    let mods = root.game_dir(id()).join("mods");
    let away = root.path().join("away");
    fs::rename(&mods, &away).unwrap();
    std::os::unix::fs::symlink(&away, &mods).unwrap();
    assert!(jars(&root.game_dir(id())).is_empty());
    let shown = view(&root, id(), false, false).unwrap();
    assert!(
        shown
            .conflicts
            .iter()
            .flat_map(|c| &c.actions)
            .all(|a| a.name.as_deref() != Some("Show Recipe"))
    );
}

#[test]
fn a_screen_key_beside_walking_is_no_conflict() {
    // Just Enough Items works only on screens: its bookmark on A does not get in the
    // way of walking left; its recipe key on R does get in the way of a mod's key there.
    let text = "version:3955\n\
key_key.left:key.keyboard.a\n\
key_key.jei.bookmark:key.keyboard.a\n\
key_key.jei.showRecipe:key.keyboard.r\n\
key_key.dragon.breath:key.keyboard.r\n\
key_key.jei.recipeBack:key.keyboard.backspace\n\
key_key.questbook.back:key.keyboard.backspace\n\
key_key.jei.showUses:key.keyboard.u\n\
key_key.use:key.keyboard.u\n";
    let (read, _) = bound(text, false);
    let found = ids(&groups_with(&read, &[]));
    assert_eq!(
        found.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        ["key.keyboard.backspace", "key.keyboard.r", "key.keyboard.u"],
        "{found:?}"
    );
    // A signed start makes another mod's keys screen-only too.
    let more = ["key.questbook.".to_owned()];
    let found = ids(&groups_with(&read, &more));
    assert_eq!(
        found.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        ["key.keyboard.backspace", "key.keyboard.r", "key.keyboard.u"]
    );
    // Walking left with a mod's key on A is still one.
    let both = format!("{text}key_key.mod.dash:key.keyboard.a\n");
    let (read, _) = bound(&both, false);
    let found = ids(&groups_with(&read, &[]));
    assert_eq!(
        found[0],
        (
            "key.keyboard.a".to_owned(),
            vec![
                "key.jei.bookmark".to_owned(),
                "key.left".to_owned(),
                "key.mod.dash".to_owned()
            ]
        )
    );
}

#[test]
fn a_packs_own_conflicts_are_its_authors() {
    // RLCraft's options.txt puts sneaking, climbing and carrying on Shift.
    let (_dir, root) = root();
    let pack = "key_key.sneak:42\nkey_key.climb.desc:42\nkey_key.carry.desc:42\n\
key_key.dragon_strike:45\nkey_key.unhook:45\n";
    put(&root, pack);
    take_pack_keys(&root, id(), true).unwrap();
    let after = view(&root, id(), true, false).unwrap();
    assert!(after.conflicts.is_empty(), "{:?}", after.conflicts);
    // Not the player's mark: nothing is counted as one.
    assert_eq!(after.fine, 0);
    // The player's own mark beside them counts.
    put(
        &root,
        &format!("{pack}key_key.a.one:19\nkey_key.b.two:19\n"),
    );
    let shown = view(&root, id(), true, false).unwrap();
    assert_eq!(shown.conflicts.len(), 1);
    add_fine(
        &root,
        id(),
        FineEntry {
            key: "key.keyboard.r".to_owned(),
            modifier: None,
            actions: vec!["key.a.one".to_owned(), "key.b.two".to_owned()],
            pack: false,
        },
    )
    .unwrap();
    let marked = view(&root, id(), true, false).unwrap();
    assert!(marked.conflicts.is_empty());
    assert_eq!(marked.fine, 1);
    // A mod the player adds onto Shift brings that key back, with every action on it.
    put(
        &root,
        &format!("{pack}key_key.a.one:19\nkey_key.b.two:19\nkey_key.mine.dash:42\n"),
    );
    let back = view(&root, id(), true, false).unwrap();
    assert_eq!(back.conflicts.len(), 1);
    assert_eq!(back.conflicts[0].actions.len(), 4);
    // An update of the pack replaces what the last one brought; the player's mark stays.
    // Its new `options.txt` takes the old one's place.
    put(
        &root,
        "key_key.sneak:42\nkey_key.slide.desc:42\nkey_key.dragon_strike:45\nkey_key.unhook:45\n",
    );
    take_pack_keys(&root, id(), true).unwrap();
    let fine = read_fine(&root, id());
    assert_eq!(fine.iter().filter(|e| e.pack).count(), 2);
    assert!(fine.iter().any(|e| !e.pack && e.key == "key.keyboard.r"));
    assert!(
        !fine
            .iter()
            .any(|e| e.actions.contains(&"key.climb.desc".to_owned()))
    );
    let updated = view(&root, id(), true, false).unwrap();
    assert!(updated.conflicts.is_empty());
    assert_eq!(updated.fine, 0);
    // The mark is kept in the file only when set.
    let text = fs::read_to_string(root.instance_dir(id()).join(FINE_FILE)).unwrap();
    assert_eq!(text.matches("\"pack\":true").count(), 2);
    assert!(!text.contains("\"pack\":false"));
}
