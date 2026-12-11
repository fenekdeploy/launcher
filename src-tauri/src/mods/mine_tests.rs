use super::*;

const PACK: &str = "0a0a0a0a-0000-4000-8000-000000000001";
const ROOM: &str = "0a0a0a0a-0000-4000-8000-000000000002";
const FILE: &str = "0a0a0a0a-0000-4000-8000-000000000003";
const SHA1: &str = "0123456789abcdef0123456789abcdef01234567";

fn item(path: &str, project: Option<&str>) -> ContentItem {
    let (folder, name) = path.split_once('/').unwrap();
    ContentItem {
        path: path.to_owned(),
        folder: folder.to_owned(),
        name: name.to_owned(),
        world: None,
        enabled: true,
        size: 10,
        directory: false,
        project_id: project.map(str::to_owned),
        version_id: None,
        title: None,
        version_number: None,
        icon: None,
        dependency: false,
        source: None,
        from_pack: false,
        pinned: false,
        from: None,
        held: false,
        launcher_mod: false,
    }
}

fn own(id: &str, kind: &str, who: Option<&str>, sha1: Option<&str>) -> OwnPack {
    OwnPack {
        id: id.to_owned(),
        slug: String::new(),
        title: format!("{kind} title"),
        status: "ready".to_owned(),
        versions: 1,
        latest: Some("1.0.0".to_owned()),
        kind: kind.to_owned(),
        who: who.map(str::to_owned),
        version: None,
        downloads: 3,
        icon: None,
        checking: false,
        sha1: sha1.map(str::to_owned),
    }
}

fn code(project: &str, code: &str) -> Share {
    Share {
        code: code.to_owned(),
        version: String::new(),
        project: project.to_owned(),
        title: "Friends pack".to_owned(),
        created: 0,
        updated: 0,
        game: None,
        loader: None,
        mods: None,
        file: None,
    }
}

fn local(print: &str, room: Option<&str>, shown: Option<&str>) -> Local {
    let items = vec![
        item("mods/sodium.jar", Some(PACK)),
        item("mods/mine.jar", None),
    ];
    Local {
        id: InstanceId::generate(),
        name: "With mods".to_owned(),
        items,
        own: vec![("mods/mine.jar".to_owned(), SHA1.to_owned())],
        print: print.to_owned(),
        room: room.map(|p| (p.to_owned(), "aaaa".to_owned())),
        shown: shown.map(|p| (p.to_owned(), "aaaa".to_owned())),
        room_who: room.map(|_| "friends".to_owned()),
    }
}

#[test]
fn a_shown_pack_says_changed_when_its_installation_s_files_did() {
    let here = local("bbbb", None, Some(PACK));
    let mine = join(vec![own(PACK, "modpack", None, None)], Vec::new(), &[here]);
    let row = &mine.shared[0];
    assert_eq!(row.who, "all");
    assert!(row.changed);
    assert!(row.instance_id.is_some());
    // Its installation is shared, so only its own file is left to share.
    assert_eq!(mine.ready.len(), 1);
    assert_eq!(mine.ready[0].kind, "mod");
}

#[test]
fn a_pack_shared_by_a_code_keeps_its_people_and_is_unchanged_with_the_same_files() {
    let here = local("aaaa", Some(ROOM), None);
    let mine = join(Vec::new(), vec![code(ROOM, "K7QM3XRP")], &[here]);
    let row = &mine.shared[0];
    assert_eq!(row.status, "room");
    assert_eq!(row.who, "friends");
    assert_eq!(row.code.as_deref(), Some("K7QM3XRP"));
    assert!(!row.changed);
}

#[test]
fn an_own_file_is_found_on_disk_by_its_sha1_and_not_offered_again() {
    let here = local("aaaa", None, None);
    let mine = join(
        vec![own(FILE, "mod", Some("friends"), Some(SHA1))],
        vec![code(FILE, "ABCD2345")],
        &[here],
    );
    assert_eq!(mine.shared.len(), 1, "the code names the same file");
    let row = &mine.shared[0];
    assert_eq!(row.path.as_deref(), Some("mods/mine.jar"));
    assert_eq!(row.code.as_deref(), Some("ABCD2345"));
    // The installation itself was never shared: it is offered, the file not.
    assert_eq!(mine.ready.len(), 1);
    assert_eq!(mine.ready[0].kind, "modpack");
    assert_eq!(mine.ready[0].files, 2);
    assert_eq!(mine.ready[0].own, 1);
}

#[test]
fn the_print_follows_the_files_and_leaves_turned_off_ones_out() {
    let lock = content::ContentLock::default();
    let items = vec![item("mods/a.jar", None), item("resourcepacks/b.zip", None)];
    let own = vec![("mods/a.jar".to_owned(), SHA1.to_owned())];
    let before = print(&lock, &items, &own);
    assert_eq!(before.len(), 16);
    let mut off = items.clone();
    off[1].enabled = false;
    assert_ne!(print(&lock, &off, &own), before);
    let changed = vec![("mods/a.jar".to_owned(), "f".repeat(40))];
    assert_ne!(print(&lock, &items, &changed), before);
    let mut reordered = items.clone();
    reordered.reverse();
    assert_eq!(print(&lock, &reordered, &own), before);
}

#[test]
fn a_removed_pack_is_not_listed() {
    let mut gone = own(PACK, "modpack", None, None);
    gone.status = "removed".to_owned();
    assert!(join(vec![gone], Vec::new(), &[]).shared.is_empty());
}

#[test]
fn a_copy_of_a_shared_file_elsewhere_is_not_offered_and_a_copy_of_an_unshared_one_once() {
    let first = local("aaaa", None, None);
    let second = local("aaaa", None, None);
    // Shared: neither copy is offered.
    let mine = join(
        vec![own(FILE, "mod", Some("friends"), Some(SHA1))],
        Vec::new(),
        &[first, second],
    );
    assert!(mine.ready.iter().all(|r| r.kind == "modpack"));
    // Not shared: offered once, from the first installation.
    let mine = join(
        Vec::new(),
        Vec::new(),
        &[local("aaaa", None, None), local("aaaa", None, None)],
    );
    assert_eq!(mine.ready.iter().filter(|r| r.kind == "mod").count(), 1);
}

#[test]
fn only_a_file_that_can_go_as_one_is_an_own_file() {
    let off = ContentItem {
        enabled: false,
        ..item("mods/off.jar", None)
    };
    let big = ContentItem {
        size: super::super::own_file::MAX_FILE + 1,
        ..item("mods/big.jar", None)
    };
    let zipped = item("mods/lib.zip", None);
    let pack = item("resourcepacks/fresh.zip", None);
    for (it, ok) in [(off, false), (big, false), (zipped, false), (pack, true)] {
        assert_eq!(super::shareable(&it), ok, "{}", it.path);
    }
}
