use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::*;
use crate::storage::models::{ArtifactRole, HashAlgorithm, LockedArtifact};
use crate::storage::paths::Sha256;
use crate::storage::reconcile::tests::{lock_for, summary};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn file(path: &Path, len: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7u8; len]).unwrap();
    age(path);
}

/// Makes a file look written two days ago.
fn age(path: &Path) {
    let then = SystemTime::now() - 2 * DAY;
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(then).set_accessed(then))
        .unwrap();
}

fn artifact(role: ArtifactRole, path: &str) -> LockedArtifact {
    LockedArtifact {
        role,
        path: path.into(),
        size: 1,
        algorithm: HashAlgorithm::Sha1,
        digest: "x".into(),
        url: String::new(),
        provenance: None,
    }
}

const USED_CLIENT: &str = "1111111111111111111111111111111111111111";
const OLD_CLIENT: &str = "2222222222222222222222222222222222222222";
const USED_LIB: &str = "3333333333333333333333333333333333333333";
const OLD_LIB: &str = "4444444444444444444444444444444444444444";
const USED_OBJ: &str = "ab11111111111111111111111111111111111111";
const OLD_OBJ: &str = "ab22222222222222222222222222222222222222";

/// A data folder with one installation and things it does and does not use.
fn data() -> (tempfile::TempDir, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let instance = summary(crate::storage::models::InstallationHealth::Ready);
    let mut lock = lock_for(&instance);
    lock.runtime.archive_sha256 = Sha256::parse(&"a".repeat(64)).unwrap();
    lock.artifacts = vec![
        artifact(
            ArtifactRole::Client,
            &format!("shared/clients/{USED_CLIENT}/client.jar"),
        ),
        artifact(
            ArtifactRole::Library,
            &format!("shared/libraries/{USED_LIB}/artifact.jar"),
        ),
        artifact(
            ArtifactRole::AssetObject,
            &format!("shared/assets/objects/ab/{USED_OBJ}"),
        ),
    ];
    let lock_path = root.install_lock(instance.id);
    fs::create_dir_all(lock_path.parent().unwrap()).unwrap();
    crate::storage::document::save(&lock_path, &lock, None).unwrap();

    let shared = dir.path().join("shared");
    file(
        &shared.join(format!("clients/{USED_CLIENT}/client.jar")),
        100,
    );
    file(
        &shared.join(format!("clients/{OLD_CLIENT}/client.jar")),
        1000,
    );
    file(&shared.join("clients/jarmods/own/x/client.jar"), 50);
    file(
        &shared.join(format!("libraries/{USED_LIB}/artifact.jar")),
        100,
    );
    file(
        &shared.join(format!("libraries/{OLD_LIB}/artifact.jar")),
        2000,
    );
    file(&shared.join(format!("assets/objects/ab/{USED_OBJ}")), 10);
    file(&shared.join(format!("assets/objects/ab/{OLD_OBJ}")), 300);
    file(&shared.join("maven/net/x/y.jar"), 5000);
    let runtimes = dir.path().join("runtimes");
    file(
        &runtimes.join(format!(
            "temurin/linux-x64/21/jre/{}/bin/java",
            "a".repeat(64)
        )),
        40,
    );
    file(
        &runtimes.join(format!(
            "mojang/linux-x64/17/jre/{}/bin/java",
            "c".repeat(64)
        )),
        4000,
    );
    file(&runtimes.join("app/bin/java"), 77);
    (dir, root)
}

#[test]
fn sweep_takes_only_what_no_installation_uses() {
    let (dir, root) = data();
    let counted = sweep(&root, true);
    assert_eq!(
        counted,
        Swept {
            bytes: 1000 + 2000 + 300 + 4000,
            files: 4
        }
    );
    assert!(
        dir.path()
            .join(format!("shared/clients/{OLD_CLIENT}"))
            .exists(),
        "dry"
    );

    assert_eq!(sweep(&root, false), counted);
    let shared = dir.path().join("shared");
    assert!(!shared.join(format!("clients/{OLD_CLIENT}")).exists());
    assert!(!shared.join(format!("libraries/{OLD_LIB}")).exists());
    assert!(!shared.join(format!("assets/objects/ab/{OLD_OBJ}")).exists());
    assert!(
        !dir.path()
            .join(format!(
                "runtimes/mojang/linux-x64/17/jre/{}",
                "c".repeat(64)
            ))
            .exists()
    );
    for kept in [
        format!("shared/clients/{USED_CLIENT}/client.jar"),
        "shared/clients/jarmods/own/x/client.jar".into(),
        format!("shared/libraries/{USED_LIB}/artifact.jar"),
        format!("shared/assets/objects/ab/{USED_OBJ}"),
        "shared/maven/net/x/y.jar".into(),
        format!(
            "runtimes/temurin/linux-x64/21/jre/{}/bin/java",
            "a".repeat(64)
        ),
        "runtimes/app/bin/java".into(),
    ] {
        assert!(dir.path().join(&kept).exists(), "{kept}");
    }
    assert_eq!(sweep(&root, true), Swept::default(), "nothing left to take");
}

#[test]
fn old_jar_mod_builds_go_and_the_locked_one_stays() {
    let (dir, root) = data();
    let used = "5555555555555555555555555555555555555555";
    let old = "6666666666666666666666666666666666666666";
    let own_old = "7777777777777777777777777777777777777777";
    let own_new = "8888888888888888888888888888888888888888";
    let instance = summary(crate::storage::models::InstallationHealth::Ready);
    let mut lock = lock_for(&instance);
    lock.runtime.archive_sha256 = Sha256::parse(&"a".repeat(64)).unwrap();
    lock.artifacts = vec![artifact(
        ArtifactRole::Client,
        &format!("shared/clients/jarmods/{used}/forge.jar"),
    )];
    let lock_path = root.install_lock(instance.id);
    fs::create_dir_all(lock_path.parent().unwrap()).unwrap();
    crate::storage::document::save(&lock_path, &lock, None).unwrap();
    let jarmods = dir.path().join("shared/clients/jarmods");
    file(&jarmods.join(format!("{used}/forge.jar")), 10);
    file(&jarmods.join(format!("{used}/.build-1-2.part")), 20);
    file(&jarmods.join(format!("{old}/forge.jar")), 400);
    file(&jarmods.join(format!("own/{own_old}/client.jar")), 600);
    // Built just now for a start that is on: it stays.
    fs::create_dir_all(jarmods.join(format!("own/{own_new}"))).unwrap();
    fs::write(jarmods.join(format!("own/{own_new}/client.jar")), [1u8; 9]).unwrap();
    fs::write(jarmods.join(format!("{used}/.build-3-4.part")), [1u8; 9]).unwrap();

    let swept = sweep(&root, false);
    assert!(swept.bytes >= 20 + 400 + 600, "{swept:?}");
    assert!(jarmods.join(format!("{used}/forge.jar")).is_file());
    assert!(!jarmods.join(format!("{used}/.build-1-2.part")).exists());
    assert!(jarmods.join(format!("{used}/.build-3-4.part")).is_file());
    assert!(!jarmods.join(old).exists());
    assert!(!jarmods.join(format!("own/{own_old}")).exists());
    assert!(jarmods.join(format!("own/{own_new}/client.jar")).is_file());
    // A folder by another name is never taken.
    assert!(jarmods.join("own/x/client.jar").is_file());
}

#[test]
fn an_unreadable_install_record_stops_the_game_files_sweep() {
    let (dir, root) = data();
    let other = root
        .instances_dir()
        .join("00000000-0000-4000-8000-000000000009");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("install.lock.json"), b"{ not json").unwrap();
    // Looking (the window's count) leaves the record where it is, so a later sweep still
    // sees it and still takes nothing.
    assert_eq!(sweep(&root, true), Swept::default());
    assert!(other.join("install.lock.json").is_file());
    let swept = sweep(&root, false);
    assert_eq!(swept, Swept::default());
    assert!(
        dir.path()
            .join(format!("shared/clients/{OLD_CLIENT}"))
            .exists()
    );
    assert!(
        dir.path()
            .join(format!("shared/assets/objects/ab/{OLD_OBJ}"))
            .exists()
    );
}

#[test]
fn fresh_files_stay_for_an_install_that_may_come_back() {
    let (dir, root) = data();
    let fresh = dir
        .path()
        .join(format!("shared/libraries/{OLD_LIB}/artifact.jar"));
    fs::write(&fresh, b"new").unwrap();
    let obj = dir
        .path()
        .join(format!("shared/assets/objects/ab/{OLD_OBJ}"));
    fs::write(&obj, b"new").unwrap();
    let swept = sweep(&root, false);
    assert_eq!(
        swept,
        Swept {
            bytes: 1000 + 4000,
            files: 2
        }
    );
    assert!(fresh.exists() && obj.exists());
}

#[test]
fn a_world_keeps_every_runtime_of_its_java() {
    let (dir, root) = data();
    let mut kept = kept(&root);
    assert!(kept.majors.is_empty());
    kept.majors.insert(17);
    let swept = sweep_keeping(&root, &kept, false);
    assert_eq!(
        swept,
        Swept {
            bytes: 1000 + 2000 + 300,
            files: 3
        }
    );
    assert!(
        dir.path()
            .join(format!(
                "runtimes/mojang/linux-x64/17/jre/{}",
                "c".repeat(64)
            ))
            .exists()
    );
}

#[test]
fn junk_names_are_never_taken() {
    let (dir, root) = data();
    let shared = dir.path().join("shared");
    for junk in [
        "clients/notahash/client.jar",
        "clients/../escape.jar",
        "libraries/444444444444444444444444444444444444444/short.jar",
        "assets/objects/zz/zz22222222222222222222222222222222222222",
        "assets/objects/ab/cd22222222222222222222222222222222222222",
        "assets/objects/ab/readme.txt",
    ] {
        let path = shared.join(junk);
        if fs::create_dir_all(path.parent().unwrap()).is_ok() && fs::write(&path, b"x").is_ok() {
            age(&path);
        }
    }
    sweep(&root, false);
    for junk in [
        "clients/notahash/client.jar",
        "libraries/444444444444444444444444444444444444444/short.jar",
        "assets/objects/zz/zz22222222222222222222222222222222222222",
        "assets/objects/ab/cd22222222222222222222222222222222222222",
        "assets/objects/ab/readme.txt",
    ] {
        assert!(shared.join(junk).exists(), "{junk}");
    }
}

#[cfg(unix)]
#[test]
fn links_are_not_followed_out_of_the_data_folder() {
    let (dir, root) = data();
    let outside = tempfile::tempdir().unwrap();
    let precious = outside.path().join("precious.txt");
    fs::write(&precious, b"keep me").unwrap();
    let link = dir
        .path()
        .join("shared/clients/5555555555555555555555555555555555555555");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    sweep(&root, false);
    assert!(precious.exists());
}

#[test]
fn unfinished_pieces_go() {
    let (_dir, root) = data();
    let piece = root.partial_downloads_dir().join("x.part");
    file(&piece, 4096);
    let counted = sweep(&root, true);
    assert!(counted.bytes >= 4096);
    sweep(&root, false);
    assert!(!piece.exists());
}

#[test]
fn shared_folder_reads_only_hash_folders() {
    assert_eq!(
        shared_folder(&format!("shared/clients/{USED_CLIENT}/x.jar")).as_deref(),
        Some(format!("shared/clients/{USED_CLIENT}").as_str())
    );
    assert_eq!(shared_folder("shared/clients/jarmods/own/x"), None);
    assert_eq!(shared_folder("shared/maven/a/b.jar"), None);
    assert_eq!(shared_folder("instances/x"), None);
}

#[test]
fn disk_names_and_places() {
    assert!(plain_disk("ext4") && plain_disk("NTFS") && plain_disk("apfs"));
    assert!(!plain_disk("smbfs") && !plain_disk("nfs4") && !plain_disk("tmpfs"));
    if cfg!(target_os = "linux") {
        assert!(offered_mount(Path::new("/media/me/Games")));
        assert!(offered_mount(Path::new("/mnt/data")));
        assert!(!offered_mount(Path::new("/mnt")));
        assert!(!offered_mount(Path::new("/")));
        assert!(!offered_mount(Path::new("/boot/efi")));
        assert_eq!(
            disk_name(Path::new("/media/me/Games"), "/dev/sdb1"),
            "Games"
        );
        assert_eq!(disk_name(Path::new("/mnt/data"), "Big"), "Big");
    }
}

#[test]
fn a_plain_file_among_installations_is_skipped() {
    let (_dir, root) = data();
    fs::write(root.instances_dir().join(".DS_Store"), b"x").unwrap();
    fs::write(root.instances_dir().join("desktop.ini"), b"x").unwrap();
    assert_eq!(sweep(&root, true).files, 4);
}

#[test]
fn an_unreadable_world_keeps_every_runtime() {
    let (dir, root) = data();
    let world = root
        .worlds_dir()
        .join("00000000-0000-4000-8000-000000000007");
    fs::create_dir_all(&world).unwrap();
    fs::write(world.join("world.json"), b"{ not json").unwrap();
    let swept = sweep(&root, false);
    assert_eq!(swept.files, 3, "game files go, Java stays");
    assert!(
        dir.path()
            .join(format!(
                "runtimes/mojang/linux-x64/17/jre/{}",
                "c".repeat(64)
            ))
            .exists()
    );
}

#[test]
fn the_home_hint_offers_a_much_roomier_disk_or_warns_when_nearly_full() {
    let disk = |name: &str, gib: u64| OtherDisk {
        mount: format!("{name}\\"),
        name: name.to_owned(),
        free: gib * GIB,
    };
    let c = || Some("C:".to_owned());
    // Room enough: nothing said, whatever the other disks.
    assert_eq!(hint_from(10 * GIB, c(), &[disk("D:", 500)]), None);
    // Nearly full with a disk 20 GiB roomier: the move is offered.
    let moved = hint_from(4 * GIB, c(), &[disk("D:", 380), disk("E:", 30)]).unwrap();
    assert_eq!(moved.other.map(|d| d.name), Some("D:".to_owned()));
    // A disk not roomy enough is not offered; 7 GiB free is no warning yet.
    assert_eq!(hint_from(7 * GIB, c(), &[disk("D:", 26)]), None);
    // Under 5 GiB with nowhere to go: a warning alone.
    let low = hint_from(3 * GIB, c(), &[]).unwrap();
    assert_eq!((low.free, low.other), (3 * GIB, None));
}
