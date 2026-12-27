use super::options::{self, Form, Group, Lines};
use super::*;

const ALL: &[Group] = &[
    Group::Controls,
    Group::Sound,
    Group::Language,
    Group::Interface,
];

fn form(data: u32) -> Form {
    Form {
        data,
        modifiers: false,
    }
}

fn root() -> (tempfile::TempDir, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    (dir, root)
}

fn id(n: u8) -> InstanceId {
    format!("7f000000-0000-4000-8000-0000000000{n:02}")
        .parse()
        .unwrap()
}

fn put(root: &DataRoot, id: InstanceId, text: &str) {
    let game = root.game_dir(id);
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join("options.txt"), text).unwrap();
}

fn file(root: &DataRoot, id: InstanceId) -> String {
    std::fs::read_to_string(root.game_dir(id).join("options.txt")).unwrap()
}

#[test]
fn only_the_shared_groups_are_touched() {
    for (key, group) in [
        ("key_key.forward", Group::Controls),
        ("key_key.journeymap.map", Group::Controls),
        ("mouseSensitivity", Group::Controls),
        ("soundCategory_master", Group::Sound),
        ("music", Group::Sound),
        ("lang", Group::Language),
        ("chatScale", Group::Language),
        ("fov", Group::Interface),
        ("modelPart_hat", Group::Interface),
        ("mainHand", Group::Interface),
    ] {
        assert_eq!(options::group_of(key), Some(group), "{key}");
    }
    for key in [
        "renderDistance",
        "graphicsMode",
        "resourcePacks",
        "lastServer",
        "version",
        "onboardAccessibility",
        "maxFps",
        "ao",
        "tutorialStep",
    ] {
        assert_eq!(options::group_of(key), None, "{key}");
    }
}

#[test]
fn keys_are_written_as_each_version_reads_them() {
    let w = "key.keyboard.w";
    assert_eq!(
        options::encode("key_key.forward", w, form(0)).unwrap(),
        "17"
    );
    assert_eq!(
        options::encode("key_key.forward", w, form(1343)).unwrap(),
        "17"
    );
    // The 1.13 snapshots with `key.w` are left alone.
    assert_eq!(options::encode("key_key.forward", w, form(1400)), None);
    assert_eq!(
        options::encode("key_key.forward", w, form(1631)).unwrap(),
        w
    );
    assert_eq!(
        options::encode("key_key.forward", w, form(4400)).unwrap(),
        w
    );
    // Mouse buttons: −100 from the left one.
    for (name, code) in [
        ("key.mouse.left", "-100"),
        ("key.mouse.right", "-99"),
        ("key.mouse.middle", "-98"),
        ("key.mouse.4", "-97"),
        ("key.mouse.5", "-96"),
    ] {
        assert_eq!(
            options::encode("key_key.attack", name, form(922)).unwrap(),
            code
        );
        assert_eq!(
            options::decode("key_key.attack", code, form(922)).unwrap(),
            name
        );
    }
    // Every key of the game's table goes there and back.
    for (code, name) in options_codes() {
        let there = options::encode("key_key.x", name, form(1343)).unwrap();
        assert_eq!(there, code.to_string());
        assert_eq!(
            options::decode("key_key.x", &there, form(1343)).unwrap(),
            name
        );
    }
    // A key LWJGL 2 never had is not written to an old game.
    assert_eq!(
        options::encode("key_key.x", "key.keyboard.world.1", form(1343)),
        None
    );
    assert_eq!(
        options::encode("key_key.x", "scancode.123", form(1343)),
        None
    );
    assert_eq!(options::decode("key_key.x", "9999", form(1343)), None);
    assert_eq!(
        options::decode("key_key.x", "key.keyboard.w", form(1343)),
        None
    );
    assert_eq!(options::decode("key_key.x", "17", form(4400)), None);
}

fn options_codes() -> Vec<(i32, &'static str)> {
    super::keys::CODES.to_vec()
}

#[test]
fn modifiers_go_only_to_forge_and_neoforge() {
    let forge = Form {
        data: 4400,
        modifiers: true,
    };
    let canonical = "key.keyboard.g:CONTROL";
    assert_eq!(
        options::encode("key_key.x", canonical, forge).unwrap(),
        canonical
    );
    assert_eq!(
        options::encode("key_key.x", canonical, form(4400)).unwrap(),
        "key.keyboard.g"
    );
    let old_forge = Form {
        data: 1343,
        modifiers: true,
    };
    assert_eq!(
        options::encode("key_key.x", canonical, old_forge).unwrap(),
        "34:CONTROL"
    );
    assert_eq!(
        options::decode("key_key.x", "34:CONTROL", old_forge).unwrap(),
        canonical
    );
    assert_eq!(
        options::decode("key_key.x", "34:NONE", old_forge).unwrap(),
        "key.keyboard.g"
    );
    assert_eq!(options::decode("key_key.x", "34:EVIL", old_forge), None);
    // Without a loader that keeps them, a modifier is junk.
    assert_eq!(options::decode("key_key.x", "34:CONTROL", form(1343)), None);
}

#[test]
fn text_is_quoted_from_22w12a_and_language_has_capitals_before_1_11() {
    assert_eq!(
        options::encode("mainHand", "left", form(3081)).unwrap(),
        "left"
    );
    assert_eq!(
        options::encode("mainHand", "left", form(3082)).unwrap(),
        "\"left\""
    );
    assert_eq!(
        options::decode("mainHand", "\"left\"", form(4400)).unwrap(),
        "left"
    );
    assert_eq!(
        options::decode("mainHand", "left", form(4400)).unwrap(),
        "left"
    );
    assert_eq!(
        options::encode("soundDevice", "", form(4400)).unwrap(),
        "\"\""
    );
    assert_eq!(
        options::encode("soundDevice", "A \"b\" \\c", form(4400)).unwrap(),
        r#""A \"b\" \\c""#
    );
    assert_eq!(
        options::decode("soundDevice", r#""A \"b\" \\c""#, form(4400)).unwrap(),
        "A \"b\" \\c"
    );
    for junk in [r#""a"#, r#""a\nb""#, r#""a"b""#, "a\"b"] {
        assert_eq!(
            options::decode("soundDevice", junk, form(4400)),
            None,
            "{junk}"
        );
    }
    // Numbers and switches are never quoted.
    assert_eq!(options::encode("fov", "0.25", form(4400)).unwrap(), "0.25");
    assert_eq!(
        options::encode("bobView", "false", form(4400)).unwrap(),
        "false"
    );
    // The language is not a JSON option.
    assert_eq!(
        options::encode("lang", "ru_ru", form(4400)).unwrap(),
        "ru_ru"
    );
    assert_eq!(
        options::encode("lang", "ru_ru", form(512)).unwrap(),
        "ru_RU"
    );
    assert_eq!(options::encode("lang", "ru_ru", form(0)).unwrap(), "ru_RU");
    assert_eq!(options::encode("lang", "enws", form(0)).unwrap(), "enws");
    assert_eq!(options::decode("lang", "ru_RU", form(0)).unwrap(), "ru_ru");
}

#[test]
fn scale_blur_and_toast_follow_their_versions() {
    assert_eq!(options::encode("guiScale", "5", form(1343)).unwrap(), "3");
    assert_eq!(options::encode("guiScale", "2", form(1343)).unwrap(), "2");
    assert_eq!(options::encode("guiScale", "5", form(1631)).unwrap(), "5");
    assert_eq!(
        options::encode("menuBackgroundBlurriness", "5", form(3839)).unwrap(),
        "0.5"
    );
    assert_eq!(
        options::encode("menuBackgroundBlurriness", "5", form(3943)).unwrap(),
        "5"
    );
    assert_eq!(
        options::decode("menuBackgroundBlurriness", "0.3", form(3839)).unwrap(),
        "3"
    );
    assert_eq!(
        options::decode("menuBackgroundBlurriness", "7", form(3839)),
        None
    );
    assert_eq!(
        options::encode("showNowPlayingToast", "pause_and_toast", form(4400)).unwrap(),
        "true"
    );
    assert_eq!(
        options::encode("showNowPlayingToast", "pause", form(4400)).unwrap(),
        "false"
    );
    assert_eq!(
        options::decode("showNowPlayingToast", "true", form(4400)).unwrap(),
        "pause_and_toast"
    );
    assert_eq!(
        options::encode("musicToast", "never", form(4600)).unwrap(),
        "\"never\""
    );
}

#[test]
fn junk_in_a_file_is_never_taken() {
    let text = "version:4400\nkey_key.forward:key.keyboard.w\nfov:0.5\n\
                mouseSensitivity:0.5\u{1}\nlang:\u{0}\nchat Scale:1\nkey_:\nnot a line\n\
                key_key.evil:../../x\nmainHand:\"left\nfov:0.75\n";
    let values = values_of(&Lines::parse(text), false);
    assert_eq!(values.get("key_key.forward").unwrap(), "key.keyboard.w");
    // The game reads the last line of a key.
    assert_eq!(values.get("fov").unwrap(), "0.75");
    for gone in [
        "mouseSensitivity",
        "lang",
        "chat Scale",
        "key_key.evil",
        "mainHand",
    ] {
        assert!(!values.contains_key(gone), "{gone}");
    }
    let long = format!("version:4400\nsoundDevice:\"{}\"\n", "a".repeat(300));
    assert!(values_of(&Lines::parse(&long), false).is_empty());
}

#[test]
fn old_names_count_as_the_new_ones() {
    let text = "key_key.swapHands:33\nsound:0.25\nmusic:0\nshowCape:false\n";
    let values = values_of(&Lines::parse(text), false);
    assert_eq!(values.get("key_key.swapOffhand").unwrap(), "key.keyboard.f");
    assert_eq!(values.get("soundCategory_master").unwrap(), "0.25");
    assert_eq!(values.get("soundCategory_music").unwrap(), "0");
    assert_eq!(values.get("modelPart_cape").unwrap(), "false");
    assert!(!values.contains_key("sound"));
    // Both names: the new one wins.
    let both = "version:4400\nkey_key.socialInteractions:key.keyboard.p\nkey_key.otherPlayers:key.keyboard.o\n";
    let values = values_of(&Lines::parse(both), false);
    assert_eq!(
        values.get("key_key.otherPlayers").unwrap(),
        "key.keyboard.o"
    );
}

#[test]
fn lines_keep_the_rest_and_their_line_end() {
    let mut lines = Lines::parse("version:3700\r\nrenderDistance:12\r\nfov:0.0\r\nfov:0.1\r\n");
    lines.set("fov", "0.5");
    lines.set("lang", "ru_ru");
    assert_eq!(
        lines.text(),
        "version:3700\r\nrenderDistance:12\r\nfov:0.5\r\nlang:ru_ru\r\n"
    );
    lines.set_data_version(1343);
    assert!(lines.text().starts_with("version:1343\r\n"));
    assert_eq!(lines.data_version(), 1343);
    assert_eq!(Lines::parse("fov:0.0\n").data_version(), 0);
    assert_eq!(Lines::parse("version:junk\n").data_version(), 0);
}

#[test]
fn data_versions_of_games_without_version_json() {
    assert_eq!(data_version::of_name("1.12.2"), Some(1343));
    assert_eq!(data_version::of_name("1.10"), Some(510));
    assert_eq!(data_version::of_name("1.13.2"), Some(1631));
    for old in ["1.8.9", "1.7.10", "1.0", "1.9.4", "b1.7.3", "b1.1_02"] {
        assert_eq!(data_version::of_name(old), Some(0), "{old}");
    }
    for unknown in [
        "1.14.4",
        "17w43a",
        "a1.2.6",
        "c0.30",
        "rd-132211",
        "b1.0",
        "1.9.4-pre1",
        "26.1",
    ] {
        assert_eq!(data_version::of_name(unknown), None, "{unknown}");
    }
    assert_eq!(
        data_version::world_version(r#"{"world_version": 4189}"#),
        Some(4189)
    );
    for junk in [
        r#"{"world_version": -1}"#,
        r#"{"world_version": "4189"}"#,
        "[]",
        "x",
    ] {
        assert_eq!(data_version::world_version(junk), None, "{junk}");
    }
}

#[test]
fn versions_no_rule_names_are_dated_by_their_version_file() {
    use crate::storage::models::InstallationHealth;
    use crate::storage::paths::SafeName;
    use crate::storage::reconcile::tests::{lock_for, summary};

    let (_dir, root) = root();
    let at = |version: &str, time: &str| {
        let mut instance = summary(InstallationHealth::Ready);
        instance.id = id(9);
        instance.version_id = version.to_owned();
        let lock = lock_for(&instance);
        let path = root.install_lock(instance.id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::storage::document::save(&path, &lock, None).unwrap();
        let file =
            root.version_descriptor(&SafeName::parse(version).unwrap(), &lock.descriptor.sha1);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            format!(r#"{{"id":"{version}","releaseTime":"{time}"}}"#),
        )
        .unwrap();
        data_version::of(&root, instance.id, version)
    };
    // April Fools versions and snapshots of the years without the line.
    assert_eq!(at("2.0-blue", "2013-04-01T17:40:00+00:00"), Some(0));
    assert_eq!(at("1.RV-Pre1", "2016-03-31T16:18:53+00:00"), Some(0));
    assert_eq!(at("13w01a", "2013-01-03T16:20:22+00:00"), Some(0));
    assert_eq!(at("b1.1_01", "2010-12-21T22:00:00+00:00"), Some(0));
    // Alpha and Beta 1.0 keep sound as switches; 1.10's snapshots write the line.
    assert_eq!(at("a1.2.6", "2010-12-02T22:00:00+00:00"), None);
    assert_eq!(at("b1.0.2", "2010-12-20T22:00:00+00:00"), None);
    assert_eq!(at("16w20a", "2016-05-18T12:45:14+00:00"), None);
    assert_eq!(at("1.12-pre3-1316", "2017-05-17T13:16:00+00:00"), None);
    for junk in [
        r#"{"releaseTime":"2013"}"#,
        r#"{"releaseTime":2013}"#,
        r#"{}"#,
        "[",
    ] {
        assert!(!data_version::released_without_line(junk), "{junk}");
    }
}

#[test]
fn settings_go_from_one_installation_to_another_of_any_version() {
    let (_dir, root) = root();
    let (new, old) = (id(1), id(2));
    put(
        &root,
        new,
        "version:4400\nkey_key.forward:key.keyboard.z\nmainHand:\"left\"\nlang:ru_ru\nrenderDistance:32\nguiScale:4\n",
    );
    put(
        &root,
        old,
        "version:1343\nkey_key.forward:17\nmainHand:right\nlang:en_us\nrenderDistance:6\n",
    );
    let done = before_launch(&root, old, Some(1343), ALL, &[new, old], false).unwrap();
    assert_eq!(done, Done::Seeded(new));
    let text = file(&root, old);
    assert!(text.starts_with("version:1343\n"), "{text}");
    assert!(text.contains("key_key.forward:44\n"), "{text}");
    assert!(text.contains("mainHand:left\n"), "{text}");
    assert!(text.contains("lang:ru_ru\n"), "{text}");
    assert!(text.contains("guiScale:3\n"), "{text}");
    // Graphics stay the installation's own.
    assert!(text.contains("renderDistance:6\n"), "{text}");
    // Its own file was kept for turning off.
    assert!(own_path(&root, old).is_file());
}

/// Alpha 1.0.4's own file (Classic c0.30 to Alpha 1.1.0 write the same lines).
const ALPHA_SWITCHES: &str = "music:true\nsound:true\ninvertYMouse:false\nkey_Forward:17\n";

#[test]
fn the_oldest_games_get_sound_and_music_as_switches() {
    let (_dir, root) = root();
    let (new, alpha, beta) = (id(1), id(2), id(3));
    put(
        &root,
        new,
        "version:4400\nsoundCategory_master:0.5\nsoundCategory_music:0.0\n",
    );
    put(&root, alpha, ALPHA_SWITCHES);
    // Beta 1.7.3 writes volumes.
    put(&root, beta, "music:1.0\nsound:1.0\n");
    before_launch(&root, alpha, None, ALL, &[new], false).unwrap();
    let text = file(&root, alpha);
    assert!(
        text.contains("sound:true\n") && text.contains("music:false\n"),
        "{text}"
    );
    before_launch(&root, beta, Some(0), ALL, &[new], false).unwrap();
    let text = file(&root, beta);
    assert!(
        text.contains("sound:0.5\n") && text.contains("music:0.0\n"),
        "{text}"
    );
    // Unchanged in the game: nothing comes back, and the newer game keeps its volume.
    after_exit(&root, alpha, ALL, false);
    before_launch(&root, alpha, None, ALL, &[new], false).unwrap();
    before_launch(&root, new, Some(4400), ALL, &[new], false).unwrap();
    assert!(file(&root, new).contains("soundCategory_master:0.5\n"));
}

#[test]
fn a_switch_turned_in_the_old_game_reaches_the_others_as_a_volume() {
    let (_dir, root) = root();
    let (new, alpha) = (id(1), id(2));
    put(&root, new, "version:4400\nsoundCategory_master:0.5\n");
    put(&root, alpha, ALPHA_SWITCHES);
    before_launch(&root, alpha, None, ALL, &[new], false).unwrap();
    put(&root, alpha, "music:true\nsound:false\nkey_Forward:17\n");
    after_exit(&root, alpha, ALL, false);
    before_launch(&root, new, Some(4400), ALL, &[new], false).unwrap();
    let text = file(&root, new);
    assert!(text.contains("soundCategory_master:0.0\n"), "{text}");
    // Turned back on, the old game hears full volume, never a word it cannot read.
    put(&root, alpha, "music:true\nsound:true\nkey_Forward:17\n");
    after_exit(&root, alpha, ALL, false);
    before_launch(&root, new, Some(4400), ALL, &[new], false).unwrap();
    assert!(file(&root, new).contains("soundCategory_master:1.0\n"));
    assert_eq!(
        options::decode("sound", "maybe", form(0)).as_deref(),
        Some("maybe")
    );
    assert_eq!(options::switch_of("maybe"), "false");
    assert_eq!(options::switch_of("0.01"), "true");
    assert_eq!(options::switch_of("-1"), "false");
    assert_eq!(options::switch_of("NaN"), "false");
}

#[test]
fn volumes_written_into_an_old_game_before_are_put_right() {
    let (_dir, root) = root();
    let (new, alpha) = (id(1), id(2));
    put(&root, new, "version:4400\nsoundCategory_master:1.0\n");
    // A launcher before wrote volumes over the game's switches; the game's own
    // first file is still kept.
    put(&root, alpha, ALPHA_SWITCHES);
    before_launch(&root, alpha, None, ALL, &[new], false).unwrap();
    put(&root, alpha, "music:1.0\nsound:1.0\nkey_Forward:17\n");
    before_launch(&root, alpha, None, ALL, &[new], false).unwrap();
    let text = file(&root, alpha);
    assert!(
        text.contains("sound:true\n") && text.contains("music:true\n"),
        "{text}"
    );
}

#[test]
fn what_the_player_changes_in_the_game_reaches_the_others() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    put(
        &root,
        a,
        "version:4400\nfov:0.0\nsoundCategory_master:1.0\nguiScale:4\n",
    );
    put(
        &root,
        b,
        "version:4400\nfov:0.0\nsoundCategory_master:1.0\nguiScale:2\n",
    );
    before_launch(&root, a, Some(4400), ALL, &[a], false).unwrap();
    // In the game: the field of view and the volume change.
    put(
        &root,
        a,
        "version:4400\nfov:0.5\nsoundCategory_master:0.25\nguiScale:4\n",
    );
    after_exit(&root, a, ALL, false);
    before_launch(&root, b, Some(4400), ALL, &[a], false).unwrap();
    let text = file(&root, b);
    assert!(
        text.contains("fov:0.5\n") && text.contains("soundCategory_master:0.25\n"),
        "{text}"
    );
    assert!(text.contains("guiScale:4\n"), "{text}");
}

#[test]
fn two_games_at_once_do_not_undo_each_other() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    let start = "version:4400\nfov:0.0\nsoundCategory_master:1.0\n";
    put(&root, a, start);
    put(&root, b, start);
    before_launch(&root, a, Some(4400), ALL, &[a], false).unwrap();
    before_launch(&root, b, Some(4400), ALL, &[a], false).unwrap();
    put(
        &root,
        a,
        "version:4400\nfov:0.5\nsoundCategory_master:1.0\n",
    );
    put(
        &root,
        b,
        "version:4400\nfov:0.0\nsoundCategory_master:0.25\n",
    );
    after_exit(&root, a, ALL, false);
    after_exit(&root, b, ALL, false);
    let kept = load(&kept_path(&root));
    assert_eq!(kept.values.get("fov").unwrap(), "0.5");
    assert_eq!(kept.values.get("soundCategory_master").unwrap(), "0.25");
}

#[test]
fn a_clamped_scale_does_not_come_back_as_a_change() {
    let (_dir, root) = root();
    let (new, old) = (id(1), id(2));
    put(&root, new, "version:4400\nguiScale:5\n");
    put(&root, old, "version:1343\nguiScale:2\n");
    before_launch(&root, new, Some(4400), ALL, &[new], false).unwrap();
    before_launch(&root, old, Some(1343), ALL, &[new], false).unwrap();
    // The old game writes back what it got.
    put(&root, old, "version:1343\nguiScale:3\n");
    after_exit(&root, old, ALL, false);
    assert_eq!(load(&kept_path(&root)).values.get("guiScale").unwrap(), "5");
    // A float the old game rounds is no change either.
    put(
        &root,
        new,
        "version:4400\nmouseSensitivity:0.4788732528686523\n",
    );
    take_from(&root, new, false).unwrap();
    before_launch(&root, old, Some(1343), ALL, &[new], false).unwrap();
    put(&root, old, "version:1343\nmouseSensitivity:0.47887325\n");
    after_exit(&root, old, ALL, false);
    assert_eq!(
        load(&kept_path(&root))
            .values
            .get("mouseSensitivity")
            .unwrap(),
        "0.4788732528686523"
    );
}

#[test]
fn a_new_file_carries_the_game_number_and_unknown_games_get_none() {
    let (_dir, root) = root();
    let (from, fresh, snapshot, old) = (id(1), id(2), id(3), id(4));
    put(
        &root,
        from,
        "version:4400\nkey_key.forward:key.keyboard.z\nlang:ru_ru\nsoundCategory_master:0.5\n",
    );
    before_launch(&root, fresh, Some(4189), ALL, &[from], false).unwrap();
    // A new file ends its lines as the game writes them on this system.
    let text = file(&root, fresh);
    assert_eq!(text.contains("\r\n"), cfg!(windows), "{text}");
    let text = text.replace("\r\n", "\n");
    assert!(text.starts_with("version:4189\n"), "{text}");
    assert!(text.contains("key_key.forward:key.keyboard.z\n"), "{text}");
    // Old names only in a file the launcher makes for a game without the line.
    assert!(!text.contains("sound:"), "{text}");
    before_launch(&root, old, Some(0), ALL, &[from], false).unwrap();
    let text = file(&root, old).replace("\r\n", "\n");
    assert!(!text.contains("version:"), "{text}");
    assert!(
        text.contains("key_key.forward:44\n") && text.contains("lang:ru_RU\n"),
        "{text}"
    );
    assert!(
        text.contains("sound:0.5\n") && text.contains("soundCategory_master:0.5\n"),
        "{text}"
    );
    assert_eq!(
        before_launch(&root, snapshot, None, ALL, &[from], false).unwrap(),
        Done::Left
    );
    assert!(!root.game_dir(snapshot).join("options.txt").exists());
}

#[test]
fn a_file_of_a_newer_game_is_brought_down() {
    let (_dir, root) = root();
    let (a, moved) = (id(1), id(2));
    put(&root, a, "version:4400\nkey_key.forward:key.keyboard.z\n");
    // The installation was moved from 1.21.4 to 1.12.2.
    put(
        &root,
        moved,
        "version:4189\nkey_key.forward:key.keyboard.w\nrenderDistance:8\n",
    );
    before_launch(&root, moved, Some(1343), ALL, &[a], false).unwrap();
    let text = file(&root, moved);
    assert!(text.starts_with("version:1343\n"), "{text}");
    assert!(text.contains("key_key.forward:44\n"), "{text}");
    // An older file is written in its own form, and the game upgrades it.
    std::fs::remove_file(written_path(&root, moved)).unwrap();
    put(&root, moved, "version:922\nkey_key.forward:17\n");
    before_launch(&root, moved, Some(4400), ALL, &[a], false).unwrap();
    let text = file(&root, moved);
    assert!(
        text.starts_with("version:922\n") && text.contains("key_key.forward:44\n"),
        "{text}"
    );
}

#[test]
fn groups_turned_off_are_left_alone() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    put(&root, a, "version:4400\nfov:0.5\nlang:ru_ru\n");
    put(&root, b, "version:4400\nfov:0.0\nlang:en_us\n");
    before_launch(&root, b, Some(4400), &[Group::Interface], &[a], false).unwrap();
    let text = file(&root, b);
    assert!(
        text.contains("fov:0.5\n") && text.contains("lang:en_us\n"),
        "{text}"
    );
    assert!(
        Choice {
            on: false,
            ..Choice::default()
        }
        .groups()
        .is_empty()
    );
}

#[test]
fn turning_off_puts_the_installation_own_back() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    put(&root, a, "version:4400\nfov:0.5\n");
    put(&root, b, "version:4400\nfov:0.0\nrenderDistance:8\n");
    before_launch(&root, b, Some(4400), ALL, &[a], false).unwrap();
    put(&root, b, "version:4400\nfov:0.5\nrenderDistance:16\n");
    assert!(restore_own(&root, b).unwrap());
    assert_eq!(file(&root, b), "version:4400\nfov:0.0\nrenderDistance:16\n");
    // Its own again, then shared again: the second turn back brings the lines it
    // had then, not those of the first time.
    put(&root, b, "version:4400\nfov:0.3\nrenderDistance:16\n");
    before_launch(&root, b, Some(4400), ALL, &[a], false).unwrap();
    assert!(restore_own(&root, b).unwrap());
    assert!(file(&root, b).contains("fov:0.3\n"), "{}", file(&root, b));
    // A file of another version since is not touched.
    before_launch(&root, b, Some(4400), ALL, &[a], false).unwrap();
    put(&root, b, "version:4500\nfov:0.5\n");
    assert!(!restore_own(&root, b).unwrap());
}

#[cfg(unix)]
#[test]
fn links_and_junk_files_are_never_touched() {
    let (dir, root) = root();
    let (a, b) = (id(1), id(2));
    put(&root, a, "version:4400\nfov:0.5\n");
    let elsewhere = dir.path().join("elsewhere.txt");
    std::fs::write(&elsewhere, "version:4400\nfov:0.0\n").unwrap();
    std::fs::create_dir_all(root.game_dir(b)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, root.game_dir(b).join("options.txt")).unwrap();
    assert!(before_launch(&root, b, Some(4400), ALL, &[a], false).is_err());
    assert_eq!(
        std::fs::read_to_string(&elsewhere).unwrap(),
        "version:4400\nfov:0.0\n"
    );
    std::fs::remove_file(root.game_dir(b).join("options.txt")).unwrap();
    std::fs::write(root.game_dir(b).join("options.txt"), [0xff, 0xfe, b'\n']).unwrap();
    assert!(before_launch(&root, b, Some(4400), ALL, &[a], false).is_err());
    std::fs::write(root.game_dir(b).join("options.txt"), vec![b'a'; 300 * 1024]).unwrap();
    assert!(before_launch(&root, b, Some(4400), ALL, &[a], false).is_err());
}

#[test]
fn a_damaged_kept_file_reads_as_empty() {
    let (_dir, root) = root();
    let a = id(1);
    std::fs::write(kept_path(&root), b"{junk").unwrap();
    put(&root, a, "version:4400\nfov:0.5\n");
    assert_eq!(
        before_launch(&root, a, Some(4400), ALL, &[a], false).unwrap(),
        Done::Seeded(a)
    );
    let mut kept = Kept::new();
    kept.values.insert("renderDistance".into(), "32".into());
    kept.values.insert("fov".into(), "0.5\n".into());
    kept.values.insert("sound".into(), "1".into());
    kept.values.insert("bad key".into(), "1".into());
    assert!(kept.clean().values.is_empty());
}

#[test]
fn the_choice_reads_junk_as_its_default() {
    let choice: Choice = serde_json::from_str(r#""junk""#).unwrap();
    assert_eq!(choice, Choice::default());
    let choice: Choice = serde_json::from_str(r#"{"on":false,"sound":7,"from":"../x"}"#).unwrap();
    assert!(!choice.on && choice.sound && choice.from.is_none());
}

// The shared server list.

fn server(name: &str, ip: &str) -> servers::Server {
    servers::Server {
        name: name.to_owned(),
        ip: ip.to_owned(),
        icon: None,
        accept_textures: None,
        hidden: false,
    }
}

fn put_servers(root: &DataRoot, id: InstanceId, list: &[servers::Server]) {
    let game = root.game_dir(id);
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join("servers.dat"), servers::encode(list)).unwrap();
}

fn ips(root: &DataRoot, id: InstanceId) -> Vec<String> {
    servers::read(&root.game_dir(id))
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.ip)
        .collect()
}

#[test]
fn server_files_round_trip_with_any_text() {
    let mut a = server("Мой сервер 🎮", "play.example.org:25566");
    a.icon = Some("iVBORw0KGgo=".to_owned());
    a.accept_textures = Some(0);
    let mut b = server("", "10.0.0.2");
    b.hidden = true;
    let bytes = servers::encode(&[a.clone(), b.clone()]);
    assert_eq!(servers::parse(&bytes), Some(vec![a, b]));
    // Characters beyond U+FFFF are two three-byte halves, as Java writes them.
    assert!(bytes.windows(3).any(|w| w == [0xed, 0xa0, 0xbc]));
    // An empty list, as the game writes it (a list of TAG_End).
    let empty = [
        10, 0, 0, 9, 0, 7, b's', b'e', b'r', b'v', b'e', b'r', b's', 0, 0, 0, 0, 0, 0,
    ];
    assert_eq!(servers::parse(&empty), Some(vec![]));
    // Other tags around the list are stepped over.
    let mut other = vec![10, 0, 0, 3, 0, 1, b'x', 0, 0, 0, 1];
    other.extend_from_slice(&bytes[3..]);
    assert_eq!(servers::parse(&other).map(|l| l.len()), Some(2));
}

#[test]
fn junk_server_files_are_refused_within_bounds() {
    let good = servers::encode(&[server("a", "a.example")]);
    for cut in 0..good.len() {
        assert!(servers::parse(&good[..cut]).is_none(), "cut at {cut}");
    }
    assert!(servers::parse(b"").is_none());
    assert!(servers::parse(&[0x1f, 0x8b, 8, 0]).is_none());
    // A list claiming two billion entries, and one nested past the depth limit.
    let mut huge = vec![10, 0, 0, 9, 0, 1, b'x', 1];
    huge.extend_from_slice(&i32::MAX.to_be_bytes());
    assert!(servers::parse(&huge).is_none());
    let mut deep = vec![10, 0, 0];
    for _ in 0..64 {
        deep.extend_from_slice(&[10, 0, 1, b'x']);
    }
    assert!(servers::parse(&deep).is_none());
    // A negative length, broken modified UTF-8, and control characters.
    let mut negative = vec![10, 0, 0, 9, 0, 1, b'x', 10];
    negative.extend_from_slice(&(-1i32).to_be_bytes());
    assert!(servers::parse(&negative).is_none());
    let mut broken = good.clone();
    let at = broken.windows(1).position(|w| w == b"a").unwrap();
    broken[at] = 0xc3;
    assert!(servers::parse(&broken).is_none());
    let bad = servers::encode(&[server("a\nb", "a.example"), server("x", " ")]);
    assert_eq!(servers::parse(&bad), Some(vec![]));
}

#[test]
fn the_server_list_is_one_for_every_installation() {
    let (_dir, root) = root();
    let (a, b, c) = (id(1), id(2), id(3));
    put_servers(
        &root,
        a,
        &[server("A", "a.example"), server("Both", "both.example")],
    );
    put_servers(
        &root,
        b,
        &[server("Both", "BOTH.example"), server("B", "b.example")],
    );
    // The first installation started brings its list; the next adds its own.
    servers::before_launch(&root, a, &[a], true).unwrap();
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    assert_eq!(ips(&root, b), ["both.example", "b.example", "a.example"]);
    // A new installation with no file gets the whole list.
    servers::before_launch(&root, c, &[b, c], true).unwrap();
    assert_eq!(ips(&root, c), ["a.example", "both.example", "b.example"]);
    // Added, renamed and removed in one game reach the others.
    put_servers(
        &root,
        c,
        &[
            server("A renamed", "a.example"),
            server("B", "b.example"),
            server("New", "new.example"),
        ],
    );
    servers::after_exit(&root, c, true);
    servers::before_launch(&root, a, &[c], true).unwrap();
    let list = servers::read(&root.game_dir(a)).unwrap().unwrap();
    assert_eq!(
        list.iter().map(|s| s.ip.as_str()).collect::<Vec<_>>(),
        ["a.example", "b.example", "new.example"]
    );
    assert_eq!(list[0].name, "A renamed");
}

#[test]
fn an_installation_back_from_its_own_list_only_adds_to_the_shared_one() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    put_servers(
        &root,
        a,
        &[server("A", "a.example"), server("X", "x.example")],
    );
    servers::before_launch(&root, a, &[a], true).unwrap();
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    // B keeps its own list for a while (the launch forgets what was written) and
    // drops X there.
    servers::forget_written(&root, b);
    put_servers(&root, b, &[server("A", "a.example")]);
    // Back on the shared list: X stays for everyone.
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    servers::before_launch(&root, a, &[b, a], true).unwrap();
    assert_eq!(ips(&root, a), ["a.example", "x.example"]);
}

#[test]
fn hidden_servers_stay_with_their_installation() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    let mut hidden = server("Link", "link.example");
    hidden.hidden = true;
    put_servers(&root, a, &[server("A", "a.example"), hidden.clone()]);
    servers::before_launch(&root, a, &[a], true).unwrap();
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    assert_eq!(ips(&root, b), ["a.example"]);
    assert_eq!(ips(&root, a), ["a.example", "link.example"]);
}

#[test]
fn a_full_list_never_drops_an_installation_own_servers() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    let many: Vec<_> = (0..500)
        .map(|n| server("s", &format!("s{n}.example")))
        .collect();
    put_servers(&root, a, &many);
    servers::before_launch(&root, a, &[a], true).unwrap();
    put_servers(&root, b, &[server("Mine", "mine.example")]);
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    assert!(ips(&root, b).contains(&"mine.example".to_owned()));
}

#[test]
fn a_deleted_or_linked_server_file_is_not_taken_as_an_empty_list() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    put_servers(&root, a, &[server("A", "a.example")]);
    servers::before_launch(&root, a, &[a], true).unwrap();
    std::fs::remove_file(root.game_dir(a).join("servers.dat")).unwrap();
    servers::after_exit(&root, a, true);
    servers::before_launch(&root, b, &[b], true).unwrap();
    assert_eq!(ips(&root, b), ["a.example"]);
    #[cfg(unix)]
    {
        let elsewhere = root.path().join("elsewhere.dat");
        std::fs::write(&elsewhere, servers::encode(&[])).unwrap();
        let path = root.game_dir(b).join("servers.dat");
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert!(servers::before_launch(&root, b, &[b], true).is_err());
        assert_eq!(std::fs::read(&elsewhere).unwrap(), servers::encode(&[]));
    }
}

#[test]
fn the_first_list_comes_from_the_installation_played_last() {
    let (_dir, root) = root();
    let (a, b, c) = (id(1), id(2), id(3));
    put_servers(&root, a, &[server("A", "a.example")]);
    put_servers(&root, b, &[server("B", "b.example")]);
    servers::before_launch(&root, c, &[b, a, c], true).unwrap();
    assert_eq!(ips(&root, c), ["b.example"]);
}

#[test]
fn an_older_game_gets_a_coded_server_as_host_and_port_and_the_code_stays() {
    let (_dir, root) = root();
    // 26.4 (`new`) and 1.21 (`old`).
    let (new, old) = (id(1), id(2));
    put_servers(
        &root,
        new,
        &[
            server("Friends", "c0de@friends.example:25570?room=r1"),
            server("Plain", "plain.example"),
        ],
    );
    servers::before_launch(&root, new, &[new], true).unwrap();
    servers::before_launch(&root, old, &[new, old], false).unwrap();
    assert_eq!(ips(&root, old), ["friends.example:25570", "plain.example"]);
    // Renamed in the old game: the name comes back, the code stays.
    put_servers(
        &root,
        old,
        &[
            server("Friends renamed", "friends.example:25570"),
            server("Plain", "plain.example"),
            server("Old new", "old-new.example"),
        ],
    );
    servers::after_exit(&root, old, false);
    servers::before_launch(&root, new, &[old], true).unwrap();
    let list = servers::read(&root.game_dir(new)).unwrap().unwrap();
    assert_eq!(
        list.iter().map(|s| s.ip.as_str()).collect::<Vec<_>>(),
        [
            "c0de@friends.example:25570?room=r1",
            "plain.example",
            "old-new.example"
        ]
    );
    assert_eq!(list[0].name, "Friends renamed");
    // Removed in the old game: gone from the shared list, code and all.
    put_servers(&root, old, &[server("Plain", "plain.example")]);
    servers::after_exit(&root, old, false);
    servers::before_launch(&root, new, &[old], true).unwrap();
    assert_eq!(ips(&root, new), ["plain.example"]);
}

// The shared list in "Favourites".

fn add(name: &str, address: &str) -> servers::Edit {
    servers::Edit::Add {
        name: name.to_owned(),
        address: address.to_owned(),
    }
}

fn remove(address: &str) -> servers::Edit {
    servers::Edit::Remove {
        address: address.to_owned(),
        row: None,
    }
}

fn shown_ips(root: &DataRoot, seed: &[InstanceId]) -> Vec<String> {
    servers::shown(root, seed)
        .into_iter()
        .map(|s| s.address)
        .collect()
}

#[test]
fn the_launcher_reads_the_list_before_any_launch_wrote_it() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    assert!(servers::shown(&root, &[a]).is_empty());
    put_servers(&root, a, &[server("A", "a.example")]);
    put_servers(&root, b, &[server("B", "b.example")]);
    // The most recently played installation's, as the first launch would take it.
    assert_eq!(shown_ips(&root, &[b, a]), ["b.example"]);
    // Reading writes nothing.
    assert!(!root.path().join("game-servers.json").exists());
}

#[test]
fn a_bookmark_reaches_the_game_and_its_removal_takes_it_out() {
    let (_dir, root) = root();
    let a = id(1);
    put_servers(&root, a, &[server("Home", "home.example")]);
    servers::before_launch(&root, a, &[a], true).unwrap();
    assert_eq!(
        servers::edit(&root, &[a], &add("Example Craft", "Play.Example.com")).unwrap(),
        servers::Edited::Changed
    );
    // The same address again, in any case, is not a second server.
    assert_eq!(
        servers::edit(&root, &[a], &add("Again", " play.example.com ")).unwrap(),
        servers::Edited::Same
    );
    servers::before_launch(&root, a, &[a], true).unwrap();
    assert_eq!(ips(&root, a), ["home.example", "Play.Example.com"]);
    let list = servers::read(&root.game_dir(a)).unwrap().unwrap();
    assert_eq!(list[1].name, "Example Craft");
    assert_eq!(
        servers::edit(&root, &[a], &remove("play.example.com")).unwrap(),
        servers::Edited::Changed
    );
    assert_eq!(
        servers::edit(&root, &[a], &remove("play.example.com")).unwrap(),
        servers::Edited::Same
    );
    servers::before_launch(&root, a, &[a], true).unwrap();
    assert_eq!(ips(&root, a), ["home.example"]);
}

#[test]
fn a_change_while_the_game_runs_outlives_its_exit() {
    let (_dir, root) = root();
    let a = id(1);
    put_servers(
        &root,
        a,
        &[server("Home", "home.example"), server("Old", "old.example")],
    );
    servers::before_launch(&root, a, &[a], true).unwrap();
    // The game runs: the launcher adds one and takes one out; the game's file stays.
    let before = std::fs::read(root.game_dir(a).join("servers.dat")).unwrap();
    servers::edit(&root, &[a], &add("New", "new.example")).unwrap();
    servers::edit(&root, &[a], &remove("old.example")).unwrap();
    assert_eq!(
        std::fs::read(root.game_dir(a).join("servers.dat")).unwrap(),
        before
    );
    // Meanwhile the player adds one in the game, which writes its file on exit.
    put_servers(
        &root,
        a,
        &[
            server("Home", "home.example"),
            server("Old", "old.example"),
            server("Game", "game.example"),
        ],
    );
    servers::after_exit(&root, a, true);
    assert_eq!(
        shown_ips(&root, &[a]),
        ["home.example", "new.example", "game.example"]
    );
    // The game then gets the shared list in its order.
    servers::before_launch(&root, a, &[a], true).unwrap();
    assert_eq!(
        ips(&root, a),
        ["home.example", "new.example", "game.example"]
    );
}

#[test]
fn edits_take_only_sound_servers_and_stop_at_the_limit() {
    let (_dir, root) = root();
    let a = id(1);
    for junk in [
        "",
        "   ",
        "-Dx=1",
        "a.example\nb.example",
        "a b.example",
        "<script>.example",
        "a.example:99999",
        "a.example?_x=1",
    ] {
        assert!(
            servers::edit(&root, &[a], &add("X", junk)).is_err(),
            "{junk:?}"
        );
    }
    // A name is cleaned and cut; an empty one is the game's own.
    servers::edit(
        &root,
        &[a],
        &add("\u{202e}Evil\u{0007}\nName", "evil.example"),
    )
    .unwrap();
    servers::edit(&root, &[a], &add("  ", "plain.example")).unwrap();
    servers::edit(&root, &[a], &add(&"Я".repeat(300), "long.example")).unwrap();
    // 26.4 addresses are kept whole.
    servers::edit(&root, &[a], &add("Code", "c0de@code.example:25570?room=r1")).unwrap();
    let list = servers::shown(&root, &[a]);
    assert_eq!(list[0].name, "EvilName");
    assert_eq!(list[1].name, "Minecraft Server");
    assert_eq!(list[2].name.chars().count(), 64);
    assert_eq!(list[3].address, "c0de@code.example:25570?room=r1");
    for n in list.len()..500 {
        assert_eq!(
            servers::edit(&root, &[a], &add("S", &format!("s{n}.example"))).unwrap(),
            servers::Edited::Changed
        );
    }
    assert_eq!(
        servers::edit(&root, &[a], &add("S", "one-more.example")).unwrap(),
        servers::Edited::Full
    );
    assert_eq!(servers::shown(&root, &[a]).len(), 500);
}

#[test]
fn only_a_64_pixel_png_is_shown_as_a_picture() {
    use base64::Engine as _;
    let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    let png = |w: u32, h: u32| {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&w.to_be_bytes());
        bytes.extend_from_slice(&h.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes
    };
    assert!(servers::picture(&encode(&png(64, 64))));
    assert!(!servers::picture(&encode(&png(64, 4096))));
    assert!(!servers::picture(&encode(
        b"GIF89a................................"
    )));
    assert!(!servers::picture(&encode(b"<svg onload=alert(1)>")));
    assert!(!servers::picture("not base64 at all!"));
    assert!(!servers::picture(""));
    let (_dir, root) = root();
    let a = id(1);
    let mut good = server("Good", "good.example");
    good.icon = Some(encode(&png(64, 64)));
    let mut bad = server("Bad", "bad.example");
    bad.icon = Some(encode(b"<svg onload=alert(1)>"));
    put_servers(&root, a, &[good.clone(), bad]);
    let list = servers::shown(&root, &[a]);
    assert_eq!(list[0].icon, good.icon);
    assert_eq!(list[1].icon, None);
}

fn rename(address: &str, name: &str) -> servers::Edit {
    servers::Edit::Rename {
        address: address.to_owned(),
        name: name.to_owned(),
        row: None,
    }
}

fn move_to(address: &str, to: usize) -> servers::Edit {
    servers::Edit::Move {
        address: address.to_owned(),
        to,
        row: None,
    }
}

#[test]
fn a_server_is_renamed_and_moved_and_the_game_gets_both() {
    let (_dir, root) = root();
    let a = id(1);
    put_servers(
        &root,
        a,
        &[
            server("A", "a.example"),
            server("B", "b.example"),
            server("C", "c.example"),
        ],
    );
    servers::before_launch(&root, a, &[a], true).unwrap();
    let edit = |change: &servers::Edit| servers::edit(&root, &[a], change).unwrap();
    assert_eq!(
        edit(&rename("B.Example", " Дом\u{202e} ")),
        servers::Edited::Changed
    );
    assert_eq!(edit(&rename("b.example", "Дом")), servers::Edited::Same);
    assert_eq!(edit(&rename("none.example", "X")), servers::Edited::Same);
    assert_eq!(edit(&move_to("c.example", 0)), servers::Edited::Changed);
    assert_eq!(
        shown_ips(&root, &[a]),
        ["c.example", "a.example", "b.example"]
    );
    assert_eq!(edit(&move_to("c.example", 0)), servers::Edited::Same);
    assert_eq!(edit(&move_to("c.example", 9)), servers::Edited::Changed);
    assert_eq!(
        shown_ips(&root, &[a]),
        ["a.example", "b.example", "c.example"]
    );
    assert_eq!(edit(&move_to("a.example", 1)), servers::Edited::Changed);
    assert_eq!(
        shown_ips(&root, &[a]),
        ["b.example", "a.example", "c.example"]
    );
    assert_eq!(edit(&move_to("none.example", 0)), servers::Edited::Same);
    // A name is never empty or longer than the game's screen takes.
    edit(&rename("a.example", "\u{0}\u{7}  "));
    edit(&rename("c.example", &"я".repeat(100)));
    servers::before_launch(&root, a, &[a], true).unwrap();
    let list = servers::read(&root.game_dir(a)).unwrap().unwrap();
    let names: Vec<_> = list.iter().map(|s| s.name.chars().count()).collect();
    assert_eq!(ips(&root, a), ["b.example", "a.example", "c.example"]);
    assert_eq!(list[0].name, "Дом");
    assert_eq!(list[1].name, "Minecraft Server");
    assert_eq!(names[2], 64);
}

#[test]
fn a_rename_and_a_move_while_the_game_runs_outlive_its_exit() {
    let (_dir, root) = root();
    let a = id(1);
    put_servers(
        &root,
        a,
        &[server("A", "a.example"), server("B", "b.example")],
    );
    servers::before_launch(&root, a, &[a], true).unwrap();
    servers::edit(&root, &[a], &rename("a.example", "Новое")).unwrap();
    servers::edit(&root, &[a], &move_to("b.example", 0)).unwrap();
    // The game exits without touching its list.
    servers::after_exit(&root, a, true);
    let shown = servers::shown(&root, &[a]);
    assert_eq!(shown_ips(&root, &[a]), ["b.example", "a.example"]);
    assert_eq!(shown[1].name, "Новое");
}

#[test]
fn an_order_changed_in_one_game_reaches_the_others_and_hidden_servers_stay_put() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    let mut hidden = server("Link", "link.example");
    hidden.hidden = true;
    put_servers(
        &root,
        a,
        &[
            server("A", "a.example"),
            server("B", "b.example"),
            server("C", "c.example"),
        ],
    );
    servers::before_launch(&root, a, &[a], true).unwrap();
    put_servers(&root, b, &[hidden.clone()]);
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    servers::after_exit(&root, b, true);
    // In the game of `a` the player moves C up and the launcher adds D meanwhile.
    servers::edit(&root, &[a], &add("D", "d.example")).unwrap();
    put_servers(
        &root,
        a,
        &[
            server("C", "c.example"),
            server("A", "a.example"),
            server("B", "b.example"),
        ],
    );
    servers::after_exit(&root, a, true);
    assert_eq!(
        shown_ips(&root, &[a]),
        ["c.example", "a.example", "b.example", "d.example"]
    );
    // `b` follows; its hidden server stays first.
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    assert_eq!(
        ips(&root, b),
        [
            "link.example",
            "c.example",
            "a.example",
            "b.example",
            "d.example"
        ]
    );
    // Moved in the launcher: `b` gets it on its next start.
    servers::edit(&root, &[a], &move_to("d.example", 0)).unwrap();
    servers::after_exit(&root, b, true);
    servers::before_launch(&root, b, &[a, b], true).unwrap();
    assert_eq!(
        ips(&root, b),
        [
            "link.example",
            "d.example",
            "c.example",
            "a.example",
            "b.example"
        ]
    );
}

#[test]
fn an_installation_own_list_is_changed_in_its_file_and_keeps_hidden_servers() {
    let (_dir, root) = root();
    let a = id(1);
    let game = root.game_dir(a);
    assert!(servers::own_shown(&game).unwrap().is_empty());
    let mut hidden = server("Quick", "quick.example");
    hidden.hidden = true;
    put_servers(&root, a, &[hidden, server("A", "a.example")]);
    let shown: Vec<_> = servers::own_shown(&game)
        .unwrap()
        .into_iter()
        .map(|s| s.address)
        .collect();
    assert_eq!(shown, ["a.example"]);
    let edit = |change: &servers::Edit| servers::edit_own(&game, change).unwrap();
    assert_eq!(edit(&add("B", "b.example")), servers::Edited::Changed);
    assert_eq!(edit(&move_to("b.example", 0)), servers::Edited::Changed);
    assert_eq!(edit(&rename("a.example", "Своё")), servers::Edited::Changed);
    assert_eq!(edit(&remove("quick.example")), servers::Edited::Same);
    assert_eq!(ips(&root, a), ["quick.example", "b.example", "a.example"]);
    assert!(servers::edit_own(&game, &add("X", "-Dx=1")).is_err());
    // Nothing of the shared list is written.
    assert!(!root.path().join("game-servers.json").exists());
    // A file it does not understand stays as it is.
    std::fs::write(game.join("servers.dat"), b"junk").unwrap();
    assert!(servers::own_shown(&game).is_err());
    assert!(servers::edit_own(&game, &add("B", "b.example")).is_err());
    assert_eq!(std::fs::read(game.join("servers.dat")).unwrap(), b"junk");

    // One address twice: the row picked is the one changed.
    put_servers(
        &root,
        a,
        &[server("First", "c.example"), server("Second", "C.example")],
    );
    let renamed = servers::Edit::Rename {
        address: "c.example".into(),
        name: "Picked".into(),
        row: Some(1),
    };
    assert_eq!(edit(&renamed), servers::Edited::Changed);
    let removed = servers::Edit::Remove {
        address: "c.example".into(),
        row: Some(1),
    };
    assert_eq!(edit(&removed), servers::Edited::Changed);
    let names: Vec<_> = servers::own_shown(&game)
        .unwrap()
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, ["First"]);
    // A row that no longer holds the address is not changed.
    let stale = servers::Edit::Remove {
        address: "other.example".into(),
        row: Some(0),
    };
    assert_eq!(edit(&stale), servers::Edited::Same);
}

/// the launcher's language goes into the game until the player picks another
/// there; a language the game lacks is never written.
#[test]
fn the_game_follows_the_launcher_language_until_the_player_picks_one() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    put(&root, a, "version:4400\nlang:en_us\nrenderDistance:12\n");
    let all = |_: &str| true;
    let (_, chosen) =
        before_launch_in(&root, a, Some(4400), ALL, &[a], false, Some("ru_ru"), &all).unwrap();
    assert_eq!(chosen, None);
    assert!(file(&root, a).contains("lang:ru_ru\n"));
    // Unchanged in the game: nothing is chosen.
    assert_eq!(after_exit(&root, a, ALL, false), None);
    // The player picks another language in the game.
    put(&root, a, "version:4400\nlang:uk_ua\nrenderDistance:12\n");
    assert_eq!(after_exit(&root, a, ALL, false).as_deref(), Some("uk_ua"));
    // Missed after the game (the launcher closed): the next launch tells it, and the
    // player's pick wins over the launcher's.
    put(&root, a, "version:4400\nlang:de_de\nrenderDistance:12\n");
    let (_, chosen) =
        before_launch_in(&root, a, Some(4400), ALL, &[a], false, Some("ru_ru"), &all).unwrap();
    assert_eq!(chosen.as_deref(), Some("de_de"));
    assert!(file(&root, a).contains("lang:de_de\n"));
    // A game without that language keeps what it has.
    put(&root, b, "lang:en_US\n");
    let no_arabic = |code: &str| code != "ar_sa";
    before_launch_in(
        &root,
        b,
        Some(0),
        ALL,
        &[a],
        false,
        Some("ar_sa"),
        &no_arabic,
    )
    .unwrap();
    let text = file(&root, b);
    assert!(!text.contains("ar_"), "{text}");
    // Before 1.11 the code has capitals.
    before_launch_in(&root, b, Some(0), ALL, &[a], false, Some("ru_ru"), &all).unwrap();
    assert!(file(&root, b).contains("lang:ru_RU\n"));
}

/// The language group off: a file the game made is the player's; a new one starts in
/// the launcher's language.
#[test]
fn without_the_language_group_only_a_new_file_gets_the_language() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    let groups = &[Group::Controls];
    let all = |_: &str| true;
    put(&root, a, "version:4400\nlang:en_us\n");
    before_launch_in(
        &root,
        a,
        Some(4400),
        groups,
        &[a],
        false,
        Some("ru_ru"),
        &all,
    )
    .unwrap();
    assert!(file(&root, a).contains("lang:en_us\n"));
    before_launch_in(
        &root,
        b,
        Some(4400),
        groups,
        &[a],
        false,
        Some("ru_ru"),
        &all,
    )
    .unwrap();
    // A new file has the system's line ends (CRLF on Windows).
    assert!(
        file(&root, b)
            .replace("\r\n", "\n")
            .contains("lang:ru_ru\n")
    );
}

/// Own settings: only a brand-new options.txt, in the form of its version.
#[test]
fn own_settings_get_the_language_only_in_a_new_file() {
    let (_dir, root) = root();
    let (a, b, c) = (id(1), id(2), id(3));
    assert!(language::into_new_file(&root, a, Some(0), "ru_ru").unwrap());
    assert_eq!(file(&root, a).trim(), "lang:ru_RU");
    assert!(language::into_new_file(&root, b, Some(4400), "ar_sa").unwrap());
    assert!(
        file(&root, b)
            .replace("\r\n", "\n")
            .starts_with("version:4400\nlang:ar_sa")
    );
    assert!(!language::into_new_file(&root, a, Some(0), "uk_ua").unwrap());
    assert_eq!(file(&root, a).trim(), "lang:ru_RU");
    // Unknown version: no file; junk code: nothing.
    assert!(!language::into_new_file(&root, c, None, "ru_ru").unwrap());
    assert!(!language::into_new_file(&root, c, Some(0), "../x").unwrap());
    assert!(!root.game_dir(c).join("options.txt").exists());
}

#[test]
fn values_from_other_devices_are_kept_when_well_formed() {
    let (_dir, root) = root();
    let mut came = BTreeMap::new();
    came.insert("soundCategory_music".to_owned(), "0.3".to_owned());
    came.insert("key_key.jump".to_owned(), "key.keyboard.space".to_owned());
    // Not a shared group's setting, not plain, or another line smuggled in.
    came.insert("renderDistance".to_owned(), "32".to_owned());
    came.insert("chatOpacity".to_owned(), "1\nfullscreen:true".to_owned());
    came.insert("a:b".to_owned(), "1".to_owned());
    assert_eq!(take_values(&root, &came).unwrap(), 2);
    let kept = kept_values(&root);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept["soundCategory_music"], "0.3");
    // The same values again change nothing.
    assert_eq!(take_values(&root, &came).unwrap(), 0);
}

/// `options.txt` and `servers.dat` are the game's to swap: a link (to a device
/// that never ends) is never followed and a pipe is never waited on.
#[cfg(unix)]
#[test]
fn a_games_links_and_pipes_are_never_read_as_its_files() {
    let game = tempfile::tempdir().unwrap();
    for name in ["options.txt", "servers.dat"] {
        std::os::unix::fs::symlink("/dev/zero", game.path().join(name)).unwrap();
    }
    assert!(read_options(game.path()).is_err());
    assert!(servers::read(game.path()).is_err());
    for name in ["options.txt", "servers.dat"] {
        std::fs::remove_file(game.path().join(name)).unwrap();
        crate::test_script::fifo(game.path().join(name));
    }
    let (sent, got) = std::sync::mpsc::channel();
    let base = game.path().to_path_buf();
    std::thread::spawn(move || {
        sent.send((read_options(&base).is_err(), servers::read(&base).is_err()))
    });
    let refused = got
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a pipe is never waited on");
    assert_eq!(refused, (true, true));
    std::fs::remove_file(game.path().join("options.txt")).unwrap();
    std::fs::write(game.path().join("options.txt"), "fov:0.5\n").unwrap();
    assert_eq!(
        read_options(game.path()).unwrap().as_deref(),
        Some("fov:0.5\n")
    );
}

#[test]
fn installations_that_never_came_to_play_go_last() {
    let (_dir, root) = root();
    let now = chrono::Utc::now().timestamp();
    let game = |id, back: i64, unplayed| crate::play_history::Entry {
        instance_id: id,
        started_at: now - back,
        seconds: 600,
        new_worlds: 0,
        with_friends: false,
        advancements: 0,
        unplayed,
        clock_ahead: 0,
    };
    for entry in [
        game(id(1), 9000, false),
        game(id(2), 7000, false),
        game(id(3), 5000, true),
        game(id(1), 3000, true),
    ] {
        crate::play_history::add(&root, entry, now);
    }
    assert_eq!(played_order(&root, now), [id(2), id(1), id(3)]);
}

#[test]
fn a_folder_back_from_a_backup_takes_the_shared_values_and_gives_none() {
    let (_dir, root) = root();
    let (a, b) = (id(1), id(2));
    put(&root, a, "version:4400\nfov:0.5\n");
    before_launch(&root, a, Some(4400), ALL, &[a], false).unwrap();
    after_exit(&root, a, ALL, false);
    // The backup's file comes back in place of the folder.
    put(&root, a, "version:4400\nfov:0.9\n");
    forget_written(&root, a);
    before_launch(&root, a, Some(4400), ALL, &[a], false).unwrap();
    assert!(file(&root, a).contains("fov:0.5\n"), "{}", file(&root, a));
    put(&root, b, "version:4400\n");
    before_launch(&root, b, Some(4400), ALL, &[a], false).unwrap();
    assert!(file(&root, b).contains("fov:0.5\n"), "{}", file(&root, b));
}
