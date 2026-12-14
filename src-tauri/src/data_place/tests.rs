use super::*;
use serde_json::json;

#[test]
fn the_built_in_list_is_sound() {
    let names = names_in(&serde_json::from_str(BUILT_IN).expect("json")).expect("sound");
    assert!(names.len() > 10);
    assert!(names.iter().any(|n| n.cloud == Cloud::YandexDisk));
}

#[test]
fn a_list_with_junk_is_refused_whole() {
    let good = json!({"folders": [{"name": "Yandex.Disk", "cloud": "yandexDisk"}]});
    assert_eq!(names_in(&good).map(|n| n.len()), Some(1));
    for bad in [
        json!({"folders": [{"name": "Yandex.Disk", "cloud": "yandex"}]}),
        json!({"folders": [{"name": "a/b", "cloud": "other"}]}),
        json!({"folders": [{"name": "x", "cloud": "other"}]}),
        json!({"folders": [{"name": "Disk", "cloud": "other", "run": "calc"}]}),
        json!({"folders": [{"name": "Disk", "cloud": "other", "prefix": "yes"}]}),
        json!({"folders": [{"name": 7, "cloud": "other"}]}),
        json!({"folders": "Disk"}),
        json!({"folders": [], "allow": []}),
        json!({"folders": [{"name": "Disk\u{202e}", "cloud": "other"}], "about": 1}),
        json!([]),
    ] {
        assert!(names_in(&bad).is_none(), "{bad}");
    }
    let many: Vec<_> = (0..=data_place::MAX_NAMES)
        .map(|i| json!({"name": format!("cloud{i}"), "cloud": "other"}))
        .collect();
    assert!(names_in(&json!({ "folders": many })).is_none());
}

#[test]
fn keep_is_for_this_folder_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    fs::create_dir_all(&root).unwrap();
    assert!(!kept(&root));
    keep(&root).unwrap();
    assert!(kept(&root));
    // The same file copied with the data to another folder means nothing there.
    let other = dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    fs::copy(root.join(KEPT_FILE), other.join(KEPT_FILE)).unwrap();
    assert!(!kept(&other));
    fs::write(root.join(KEPT_FILE), "junk").unwrap();
    assert!(!kept(&root));
}

fn launcher_data(path: &Path) {
    fs::create_dir_all(path.join("instances/a/game/saves/w")).unwrap();
    fs::write(path.join("settings.json"), "{}").unwrap();
    fs::write(path.join("instances/a/game/saves/w/level.dat"), [0u8; 1000]).unwrap();
}

#[test]
fn the_old_copy_is_measured_and_freed() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("OneDrive/l"), dir.path().join("local"));
    launcher_data(&old);
    launcher_data(&new);
    assert_eq!(leftover(&new), None);
    record_moved_from(&new, &old, Some(Cloud::OneDrive), false).unwrap();
    let found = leftover(&new).unwrap();
    assert_eq!(found.cloud, Some("oneDrive"));
    assert_eq!(found.bytes, 1002);
    // "Not now" forgets it and keeps the folder.
    assert_eq!(free(&new, true).unwrap(), 0);
    assert!(old.join("settings.json").is_file());
    assert_eq!(leftover(&new), None);
    record_moved_from(&new, &old, Some(Cloud::OneDrive), false).unwrap();
    assert_eq!(free(&new, false).unwrap(), 1002);
    assert!(!old.exists());
    assert!(new.join("settings.json").is_file());
    assert_eq!(free(&new, false).unwrap(), 0, "nothing more to free");
}

#[test]
fn a_move_for_room_says_its_old_copy_goes_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("c/l"), dir.path().join("d/l"));
    launcher_data(&old);
    launcher_data(&new);
    record_moved_from(&new, &old, None, true).unwrap();
    let found = leftover(&new).unwrap();
    assert!(found.auto);
    assert_eq!(found.cloud, None);
    record_moved_from(&new, &old, None, false).unwrap();
    assert!(!leftover(&new).unwrap().auto);
}

#[test]
fn only_an_apart_launcher_folder_is_freed() {
    let dir = tempfile::tempdir().unwrap();
    let new = dir.path().join("local");
    launcher_data(&new);
    // Not launcher data: kept, whatever the record says.
    let photos = dir.path().join("photos");
    fs::create_dir_all(&photos).unwrap();
    fs::write(photos.join("cat.jpg"), "cat").unwrap();
    record_moved_from(&new, &photos, None, false).unwrap();
    assert_eq!(leftover(&new), None);
    assert_eq!(free(&new, false).unwrap(), 0);
    assert!(photos.join("cat.jpg").is_file());
    // The folder in use, or one holding it, is never freed.
    for inside in [new.clone(), dir.path().to_path_buf()] {
        fs::write(dir.path().join("settings.json"), "{}").unwrap();
        fs::create_dir_all(dir.path().join("instances")).unwrap();
        record_moved_from(&new, &inside, None, false).unwrap();
        assert_eq!(free(&new, false).unwrap(), 0);
        assert!(new.join("settings.json").is_file());
    }
    // The launcher's own folder holds the pointer to the new one: never freed whole, only
    // the data the move copied.
    let own = dir.path().join("FenekData");
    launcher_data(&own);
    fs::write(own.join(crate::location::POINTER_FILE), "{}").unwrap();
    fs::create_dir_all(own.join("instances/a")).unwrap();
    fs::write(own.join("instances/a/big.jar"), vec![0u8; 4096]).unwrap();
    fs::create_dir_all(own.join("EBWebView")).unwrap();
    fs::write(own.join("EBWebView/cache"), "web").unwrap();
    fs::write(own.join("install-choices.json"), "{}").unwrap();
    record_moved_from(&new, &own, None, true).unwrap();
    let left = leftover(&new).expect("own folder's data is offered");
    assert!(left.bytes >= 4096, "{}", left.bytes);
    assert!(left.auto);
    assert!(free(&new, false).unwrap() >= 4096);
    assert!(!own.join("instances").exists());
    assert!(!own.join("settings.json").exists());
    assert!(own.join(crate::location::POINTER_FILE).is_file());
    assert!(own.join("EBWebView/cache").is_file());
    assert!(own.join("install-choices.json").is_file());
    assert_eq!(leftover(&new), None);
    // Moving back fills the own folder again.
    let (_, kind) = crate::location::check_target(&new, &own).unwrap();
    assert_eq!(kind, crate::location::TargetState::Empty);
    // A relative or broken record.
    fs::write(new.join(MOVED_FROM_FILE), r#"{"path":"rel"}"#).unwrap();
    assert_eq!(leftover(&new), None);
    fs::write(new.join(MOVED_FROM_FILE), "x".repeat(10_000)).unwrap();
    assert_eq!(leftover(&new), None);
}

#[cfg(unix)]
#[test]
fn freeing_does_not_follow_links_out() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("old"), dir.path().join("new"));
    launcher_data(&old);
    launcher_data(&new);
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep.txt"), "keep").unwrap();
    std::os::unix::fs::symlink(&outside, old.join("link")).unwrap();
    record_moved_from(&new, &old, None, false).unwrap();
    free(&new, false).unwrap();
    assert!(!old.exists());
    assert!(outside.join("keep.txt").is_file());
}

#[test]
fn a_cloud_folder_by_name_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Yandex.Disk").join("launcher");
    fs::create_dir_all(&root).unwrap();
    assert_eq!(risk_of(&root, true), Some(Risk::Cloud(Cloud::YandexDisk)));
    let view = view(&root);
    assert_eq!(
        view.risk,
        Some(RiskView {
            kind: "cloud",
            cloud: Some("yandexDisk"),
            kept: false
        })
    );
    let plain = dir.path().join("games");
    fs::create_dir_all(&plain).unwrap();
    assert_eq!(risk_of(&plain, true), None);
}
