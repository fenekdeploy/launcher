use std::fs;

use super::*;
use crate::mods::content::{ContentLock, LockedItem, save_lock};
use crate::net::SourcePolicy;

fn root() -> (tempfile::TempDir, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    (dir, root)
}

fn sha(bytes: &[u8]) -> Sha256 {
    use sha2::Digest as _;
    Sha256::parse(&hex::encode(sha2::Sha256::digest(bytes))).unwrap()
}

fn request(id: InstanceId, path: &str, bytes: &[u8]) -> DownloadRequest {
    DownloadRequest {
        source: SourcePolicy::ModsCatalog,
        url: url::Url::parse("https://files-mods.lapi.sh/f/x").unwrap(),
        path: format!("instances/{id}/game/{path}"),
        size: bytes.len() as u64,
        digest: Digest::Sha256(sha(bytes)),
        label: None,
    }
}

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn locked(root: &DataRoot, id: InstanceId, path: &str, bytes: &[u8]) {
    fs::create_dir_all(root.instance_dir(id)).unwrap();
    let mut lock = ContentLock {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        ..ContentLock::default()
    };
    lock.items.push(LockedItem {
        path: path.to_owned(),
        sha256: sha(bytes).as_str().to_owned(),
        size: bytes.len() as u64,
        project_id: "p".into(),
        version_id: "v".into(),
        kind: "mod".into(),
        title: "Mod".into(),
        version_number: "1".into(),
        published: 0,
        icon: None,
        dependency: false,
        requires: None,
        installed_at: 0,
        source: None,
    });
    save_lock(root, id, &lock).unwrap();
}

#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let (a, b) = (fs::metadata(a).unwrap(), fs::metadata(b).unwrap());
    a.ino() == b.ino() && a.dev() == b.dev()
}

#[test]
fn only_files_the_game_reads_are_shared() {
    for yes in [
        "mods/sodium.jar",
        "mods/sodium.jar.disabled",
        "resourcepacks/Faithful.ZIP",
        "shaderpacks/bsl.zip",
        "saves/My world/datapacks/tweaks.zip",
    ] {
        assert!(shareable(yes), "{yes}");
    }
    for no in [
        "config/sodium.json",
        "mods/notes.txt",
        "mods/sub/mod.jar",
        "mods/.hidden.jar",
        "options.txt",
        "saves/My world/level.dat",
        "saves/My world/region/r.0.0.mca",
        "mods",
        "",
    ] {
        assert!(!shareable(no), "{no}");
    }
}

#[test]
fn a_kept_file_is_linked_instead_of_downloaded() {
    let (_dir, root) = root();
    let bytes = b"mod bytes";
    put(&root.depot_file(&sha(bytes)), bytes);
    let id = InstanceId::generate();
    let left = take(&root, vec![request(id, "mods/a.jar", bytes)]);
    assert!(left.is_empty());
    let placed = root.game_dir(id).join("mods/a.jar");
    assert_eq!(fs::read(&placed).unwrap(), bytes);
    #[cfg(unix)]
    assert_eq!(
        same_file(&placed, &root.depot_file(&sha(bytes))),
        crate::sandbox::LINKS_SHARED
    );
    // Nothing is left on its way into place.
    let names: Vec<_> = fs::read_dir(root.game_dir(id).join("mods"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1);
}

#[test]
fn a_changed_store_file_is_dropped_and_downloaded() {
    let (_dir, root) = root();
    let bytes = b"mod bytes";
    let kept = root.depot_file(&sha(bytes));
    put(&kept, b"mod bytez");
    let id = InstanceId::generate();
    let left = take(&root, vec![request(id, "mods/a.jar", bytes)]);
    assert_eq!(left.len(), 1);
    assert!(!kept.exists());
    assert!(!root.game_dir(id).join("mods/a.jar").exists());
}

#[test]
fn a_file_another_installation_has_is_taken_and_kept() {
    let (_dir, root) = root();
    let bytes = b"pack mod";
    let first = InstanceId::generate();
    locked(&root, first, "mods/a.jar", bytes);
    // Turned off there: still found.
    put(&root.game_dir(first).join("mods/a.jar.disabled"), bytes);
    let second = InstanceId::generate();
    let left = take(&root, vec![request(second, "mods/b.jar", bytes)]);
    assert!(left.is_empty());
    assert_eq!(
        fs::read(root.game_dir(second).join("mods/b.jar")).unwrap(),
        bytes
    );
    assert!(root.depot_file(&sha(bytes)).is_file());
    // A copy of its own: the other installation's game, in the sandbox, keeps the
    // right to write its own file.
    #[cfg(unix)]
    {
        let taken = root.game_dir(second).join("mods/b.jar");
        let theirs = root.game_dir(first).join("mods/a.jar.disabled");
        assert!(!same_file(&theirs, &taken));
    }
}

#[test]
fn a_record_that_lies_is_not_believed() {
    let (_dir, root) = root();
    let bytes = b"pack mod";
    let first = InstanceId::generate();
    locked(&root, first, "mods/a.jar", bytes);
    put(&root.game_dir(first).join("mods/a.jar"), b"something else");
    let second = InstanceId::generate();
    let left = take(&root, vec![request(second, "mods/a.jar", bytes)]);
    assert_eq!(left.len(), 1);
    assert!(!root.game_dir(second).join("mods/a.jar").exists());
}

/// What the other installation's game left in place of its file: a link to a file
/// outside, a link in place of its folder, a pipe or a huge file. Each is refused at
/// once, and nothing of it reaches this installation.
#[cfg(unix)]
#[test]
fn another_installation_s_link_pipe_or_huge_file_is_never_copied() {
    let bytes = b"pack mod";
    let outside = tempfile::tempdir().unwrap();
    let host = outside.path().join("host.jar");
    put(&host, bytes);
    type Plant = fn(&Path, &Path);
    let cases: [(&str, Plant); 4] = [
        ("link", |game, host| {
            fs::create_dir_all(game.join("mods")).unwrap();
            std::os::unix::fs::symlink(host, game.join("mods/a.jar")).unwrap();
        }),
        ("folder", |game, host| {
            fs::create_dir_all(game).unwrap();
            std::os::unix::fs::symlink(host.parent().unwrap(), game.join("mods")).unwrap();
            fs::copy(host, host.with_file_name("a.jar")).unwrap();
        }),
        ("pipe", |game, _| {
            fs::create_dir_all(game.join("mods")).unwrap();
            let made = std::process::Command::new("mkfifo")
                .arg(game.join("mods/a.jar"))
                .status()
                .unwrap();
            assert!(made.success());
        }),
        ("huge", |game, _| {
            fs::create_dir_all(game.join("mods")).unwrap();
            let file = fs::File::create(game.join("mods/a.jar")).unwrap();
            file.set_len(300 << 20).unwrap();
        }),
    ];
    for (case, plant) in cases {
        let (_dir, root) = root();
        let first = InstanceId::generate();
        locked(&root, first, "mods/a.jar", bytes);
        plant(&root.game_dir(first), &host);
        let second = InstanceId::generate();
        let started = std::time::Instant::now();
        let left = take(&root, vec![request(second, "mods/b.jar", bytes)]);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{case}"
        );
        assert_eq!(left.len(), 1, "{case}");
        let mods = root.game_dir(second).join("mods");
        let there = fs::read_dir(&mods).map(|e| e.count()).unwrap_or(0);
        assert_eq!(there, 0, "{case}");
        assert!(!root.depot_file(&sha(bytes)).exists(), "{case}");
    }
}

#[test]
fn other_files_and_present_ones_are_left_to_the_download() {
    let (_dir, root) = root();
    let bytes = b"config";
    put(&root.depot_file(&sha(bytes)), bytes);
    let id = InstanceId::generate();
    let there = request(id, "mods/there.jar", bytes);
    put(&root.game_dir(id).join("mods/there.jar"), b"old");
    let left = take(
        &root,
        vec![request(id, "config/a.zip", bytes), there.clone()],
    );
    assert_eq!(left.len(), 2);
    assert!(!root.game_dir(id).join("config/a.zip").exists());
    assert_eq!(
        fs::read(root.game_dir(id).join("mods/there.jar")).unwrap(),
        b"old"
    );
    // Not a game folder at all.
    let mut archive = request(id, "mods/x.jar", bytes);
    archive.path = format!("instances/{id}/pack/archive.zip");
    assert_eq!(take(&root, vec![archive]).len(), 1);
}

#[test]
fn a_downloaded_file_is_kept_and_an_unnamed_one_swept() {
    let (_dir, root) = root();
    let (used, unused) = (b"used".as_slice(), b"unused".as_slice());
    let id = InstanceId::generate();
    locked(&root, id, "mods/used.jar", used);
    for (name, bytes) in [("used.jar", used), ("unused.jar", unused)] {
        put(&root.game_dir(id).join("mods").join(name), bytes);
    }
    keep(
        &root,
        &[
            request(id, "mods/used.jar", used),
            request(id, "mods/unused.jar", unused),
            request(id, "config/c.zip", unused),
        ],
    );
    assert!(root.depot_file(&sha(used)).is_file());
    assert!(root.depot_file(&sha(unused)).is_file());
    let leftover = root.depot_dir().join("ab").join(".incoming-1");
    put(&leftover, b"half");
    let (files, bytes) = sweep(&root);
    assert_eq!((files, bytes), (2, (unused.len() + 4) as u64));
    assert!(root.depot_file(&sha(used)).is_file());
    assert!(!root.depot_file(&sha(unused)).exists());
    assert!(!root.depot_dir().join("ab").exists());
    // The installation keeps its own file.
    assert_eq!(
        fs::read(root.game_dir(id).join("mods/unused.jar")).unwrap(),
        unused
    );
}
