use super::*;

#[cfg_attr(not(unix), allow(dead_code))]
fn names() -> Vec<FolderName> {
    [
        ("Yandex.Disk", Cloud::YandexDisk, false),
        ("YandexDisk", Cloud::YandexDisk, false),
        ("OneDrive", Cloud::OneDrive, true),
        ("Dropbox", Cloud::Dropbox, false),
        ("Nextcloud", Cloud::Other, false),
    ]
    .into_iter()
    .filter_map(|(n, c, p)| FolderName::new(n, c, p))
    .collect()
}

#[cfg(unix)]
#[test]
fn cloud_roots_and_names_mark_a_folder() {
    let places = Places {
        cloud_roots: vec![(
            PathBuf::from("/home/kid/Library/CloudStorage/GoogleDrive-x"),
            Cloud::GoogleDrive,
        )],
        network_roots: vec![],
        folder_names: names(),
    };
    let risk = |p: &str| assess(Path::new(p), &places);
    assert_eq!(
        risk("/home/kid/Library/CloudStorage/GoogleDrive-x/games/launcher"),
        Some(Risk::Cloud(Cloud::GoogleDrive))
    );
    assert_eq!(
        risk("/home/kid/Library/CloudStorage/GoogleDrive-x"),
        Some(Risk::Cloud(Cloud::GoogleDrive))
    );
    // A sibling whose name only starts the same is not inside.
    assert_eq!(
        risk("/home/kid/Library/CloudStorage/GoogleDrive-xy/l"),
        None
    );
    assert_eq!(
        risk("/home/kid/Yandex.Disk/Игры/лаунчер"),
        Some(Risk::Cloud(Cloud::YandexDisk))
    );
    assert_eq!(
        risk("/home/kid/YANDEX.DISK/l"),
        Some(Risk::Cloud(Cloud::YandexDisk))
    );
    assert_eq!(
        risk("/home/kid/OneDrive - School/l"),
        Some(Risk::Cloud(Cloud::OneDrive))
    );
    assert_eq!(
        risk("/home/kid/Dropbox (Old)/l"),
        None,
        "Dropbox is an exact name"
    );
    assert_eq!(risk("/home/kid/.local/share/launcher"), None);
    assert_eq!(
        risk("/home/kid/../kid/l"),
        None,
        "a path with .. is not looked into"
    );
}

#[test]
fn junk_in_lists_is_refused() {
    for bad in [
        "",
        "a",
        "a/b",
        "a\\b",
        "c:",
        "..",
        "...",
        " x",
        "x ",
        "x\u{0}y",
        "Disk\u{202e}",
        "\u{200b}Box",
    ] {
        assert!(
            FolderName::new(bad, Cloud::Other, false).is_none(),
            "{bad:?}"
        );
    }
    let long = "x".repeat(MAX_NAME_CHARS + 1);
    assert!(FolderName::new(&long, Cloud::Other, false).is_none());
    assert!(FolderName::new("Облако Mail.Ru", Cloud::Other, false).is_some());
    // Roots that would mark everything never count.
    let places = Places {
        cloud_roots: vec![
            (PathBuf::from("/"), Cloud::Other),
            (PathBuf::from("relative"), Cloud::Other),
            (PathBuf::from(""), Cloud::Other),
        ],
        network_roots: vec![PathBuf::from("/")],
        folder_names: vec![],
    };
    assert_eq!(assess(Path::new("/home/kid/data"), &places), None);
}

#[test]
fn clients_are_named() {
    assert_eq!(
        Cloud::from_client("OneDrive!S-1-5-21-1!Personal"),
        Cloud::OneDrive
    );
    assert_eq!(Cloud::from_client("Dropbox!S-1!dbx"), Cloud::Dropbox);
    assert_eq!(Cloud::from_client("iCloudDrive!S-1"), Cloud::ICloud);
    assert_eq!(
        Cloud::from_client("GoogleDrive-kid@example.org"),
        Cloud::GoogleDrive
    );
    assert_eq!(Cloud::from_client("Box-Box"), Cloud::Box);
    assert_eq!(Cloud::from_client("Nextcloud!S-1"), Cloud::Other);
    assert_eq!(Cloud::from_key("yandexDisk"), Cloud::YandexDisk);
    assert_eq!(Cloud::from_key("<script>"), Cloud::Other);
    for cloud in [Cloud::OneDrive, Cloud::ICloud, Cloud::Box, Cloud::Other] {
        assert_eq!(Cloud::from_key(cloud.key()), cloud);
    }
}

#[cfg(unix)]
#[test]
fn a_link_into_a_cloud_folder_counts() {
    let dir = tempfile_dir();
    let cloud = dir.join("CloudRoot");
    std::fs::create_dir_all(cloud.join("games")).expect("dir");
    let link = dir.join("plain");
    std::os::unix::fs::symlink(cloud.join("games"), &link).expect("link");
    let places = Places {
        cloud_roots: vec![(real(&cloud), Cloud::Dropbox)],
        ..Places::default()
    };
    assert_eq!(
        assess(&link.join("launcher"), &places),
        Some(Risk::Cloud(Cloud::Dropbox))
    );
    assert_eq!(assess(&dir.join("elsewhere"), &places), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_write_probe_leaves_nothing() {
    let dir = tempfile_dir();
    assert!(writable(&dir.join("not-yet").join("deeper")));
    assert_eq!(std::fs::read_dir(&dir).expect("read").count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn the_write_probe_never_follows_or_deletes_what_was_there() {
    let dir = tempfile_dir();
    let victim = dir.join("victim.conf");
    std::fs::write(&victim, b"kept").expect("write");
    let shared = dir.join("shared");
    std::fs::create_dir_all(&shared).expect("dir");
    // Every name the old probe would have used, and a few more, set up beforehand.
    for name in [
        format!(".write-probe-{}", std::process::id()),
        "other".into(),
    ] {
        std::os::unix::fs::symlink(&victim, shared.join(name)).expect("link");
    }
    std::fs::write(shared.join(".write-probe-1"), b"someone's").expect("write");
    assert!(writable(&shared.join("not-yet")));
    assert_eq!(std::fs::read(&victim).expect("read"), b"kept");
    assert_eq!(std::fs::read_dir(&shared).expect("read").count(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_read_only_folder_fails_the_probe() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile_dir();
    let locked = dir.join("locked");
    std::fs::create_dir_all(&locked).expect("dir");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    // Root writes anywhere; the check means something only for a plain user.
    let root = std::fs::write(locked.join("x"), b"x").is_ok();
    if !root {
        assert!(!writable(&locked));
    }
    let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn shares_and_mapped_drives_are_network() {
    let places = Places {
        network_roots: vec![PathBuf::from(r"Z:\")],
        ..Places::default()
    };
    assert_eq!(
        assess(Path::new(r"\\server\games\launcher"), &places),
        Some(Risk::Network)
    );
    assert_eq!(
        assess(Path::new(r"\\?\UNC\server\games\l"), &places),
        Some(Risk::Network)
    );
    assert_eq!(
        assess(Path::new(r"z:\games\launcher"), &places),
        Some(Risk::Network)
    );
    assert_eq!(assess(Path::new(r"C:\Games\launcher"), &places), None);
    let cloud = Places {
        cloud_roots: vec![(PathBuf::from(r"C:\Users\kid\OneDrive"), Cloud::OneDrive)],
        ..Places::default()
    };
    assert_eq!(
        assess(Path::new(r"\\?\c:\users\KID\onedrive\Документы\l"), &cloud),
        Some(Risk::Cloud(Cloud::OneDrive))
    );
}

pub(crate) fn tempfile_dir() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "data-place-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}
