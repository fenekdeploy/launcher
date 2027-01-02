use std::collections::HashSet;
use std::path::Path;

use super::*;

/// An entry not filled in from a release: [`find`] never returns it.
const PLACEHOLDER_SHA256: &str = "PLACEHOLDER-fill-from-SHA256SUMS";
const PLACEHOLDER_SIZE: u64 = 0;

const H: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

const fn pinned(games: &'static [&'static str], target: Target, file: &'static str) -> Jar {
    Jar {
        games,
        target,
        file,
        sha256: H,
        size: 10,
    }
}

const TABLE: &[Jar] = &[
    pinned(
        &["26.3"],
        Target::Fabric,
        "fenekskins-fabric-26.3-0.1.2.jar",
    ),
    pinned(
        &["26.3"],
        Target::NeoForge,
        "fenekskins-neoforge-26.3-0.1.2.jar",
    ),
    pinned(&["26.3"], Target::Forge, "fenekskins-forge-26.3-0.1.2.jar"),
    pinned(&["26.3"], Target::Agent, "fenekskins-agent-26.3-0.1.2.jar"),
    // Not filled in yet.
    Jar {
        games: &["1.21.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.1-0.1.2.jar",
        sha256: PLACEHOLDER_SHA256,
        size: PLACEHOLDER_SIZE,
    },
    pinned(
        &["1.21.1"],
        Target::NeoForge,
        "fenekskins-neoforge-1.21.1-0.1.2.jar",
    ),
    pinned(
        &["1.21.1"],
        Target::Forge,
        "fenekskins-forge-1.21.1-0.1.2.jar",
    ),
    pinned(
        &["1.21.1"],
        Target::Agent,
        "fenekskins-agent-1.21.1-0.1.2.jar",
    ),
    pinned(
        &["1.12.2"],
        Target::Forge,
        "fenekskins-forge-1.12.2-0.1.2.jar",
    ),
];

fn file_for(game: &str, loader: Option<LoaderKind>) -> Option<&'static str> {
    find_in(TABLE, game, loader).map(|j| j.file)
}

#[test]
fn the_table_names_every_release_jar_once() {
    // One pinned jar per build, named and placed as the release has it.
    assert_eq!(JARS.len(), BUILDS.len());
    for (jar, build) in JARS.iter().zip(BUILDS) {
        assert_eq!((jar.games, jar.target), (build.games, build.target));
        // The LabyMod jar may come from another release than the rest (its own
        // pin, checked by the parental Game test); every other jar is in MOD_VERSION's
        // release, made then or carried into it from an older one where its code
        // did not change (amendment 2026-12-03).
        let release = release_of(jar.file).unwrap();
        assert!(
            jar.target == Target::LabyMod || version_at_least(MOD_VERSION, Some(release)),
            "{}",
            jar.file
        );
        assert_eq!(jar.file, build.file(release));
        assert!(is_ours(jar.file));
        let url = jar.url();
        assert_eq!(
            url,
            format!("https://upd.lapi.sh/skins-mod/{release}/{}", jar.file)
        );
        assert!(SourcePolicy::SkinsMod.check(&url).is_ok(), "{url}");
        // Every released jar is filled in from the release's SHA256SUMS.
        assert!(jar.pinned(), "{} is not filled in", jar.file);
    }
    // Each game version and loader finds the jar of its build.
    for game in BUILDS.iter().flat_map(|b| b.games) {
        for loader in [
            None,
            Some(LoaderKind::Fabric),
            Some(LoaderKind::Quilt),
            Some(LoaderKind::NeoForge),
            Some(LoaderKind::Forge),
        ] {
            // Named after its build, in the release it was made in.
            let found = find(game, loader).map(|j| j.file);
            let build = Build::find(game, loader)
                .zip(found)
                .map(|(b, file)| b.file(release_of(file).unwrap()));
            assert_eq!(found.map(str::to_owned), build, "{game} {loader:?}");
            assert_eq!(
                found.is_some(),
                Build::find(game, loader).is_some(),
                "{game} {loader:?}"
            );
        }
    }
    // Versions the mod has no build for, and junk, get nothing.
    for game in [
        "26.3.1",
        "26.5",
        "1.21.1-pre1",
        "1.13.1",
        "1.12",
        "",
        " 26.3",
        "../26.3",
    ] {
        assert_eq!(find(game, Some(LoaderKind::Fabric)), None, "{game:?}");
        assert_eq!(find(game, None), None, "{game:?}");
    }
}

#[test]
fn the_frame_counter_comes_from_its_own_release() {
    // Its release can be newer than the jars': the address is its own release's folder.
    let version = FRAMES
        .file
        .strip_prefix("fenekskins-frames-")
        .and_then(|rest| rest.strip_suffix(".jar"))
        .unwrap();
    let url = FRAMES.url();
    assert_eq!(
        url,
        format!("https://upd.lapi.sh/skins-mod/{version}/{}", FRAMES.file)
    );
    assert!(SourcePolicy::SkinsMod.check(&url).is_ok(), "{url}");
    assert!(FRAMES.pinned());
    assert_eq!(
        release_of("fenekskins-fabric-26.3-1.0.1.jar"),
        Some("1.0.1")
    );
    for junk in [
        "fenekskins-frames.jar",
        "fenekskins-frames-1.0.jar",
        "fenekskins-frames-1.0.x.jar",
        "fenekskins-frames-1..0.jar",
        "fenekskins-frames-1.0.3.zip",
        "fenekskins-frames-../1.0.3.jar",
        "fenekskins-frames-12345.0.0.jar",
    ] {
        assert_eq!(release_of(junk), None, "{junk}");
    }
}

#[test]
fn each_loader_and_version_gets_its_own_jar() {
    use LoaderKind::{Fabric, Forge, NeoForge, Quilt};
    assert_eq!(
        file_for("26.3", Some(Fabric)),
        Some("fenekskins-fabric-26.3-0.1.2.jar")
    );
    // Quilt runs the Fabric jar.
    assert_eq!(
        file_for("26.3", Some(Quilt)),
        Some("fenekskins-fabric-26.3-0.1.2.jar")
    );
    assert_eq!(
        file_for("26.3", Some(NeoForge)),
        Some("fenekskins-neoforge-26.3-0.1.2.jar")
    );
    assert_eq!(
        file_for("26.3", Some(Forge)),
        Some("fenekskins-forge-26.3-0.1.2.jar")
    );
    assert_eq!(
        file_for("26.3", None),
        Some("fenekskins-agent-26.3-0.1.2.jar")
    );
    assert_eq!(
        file_for("1.21.1", Some(NeoForge)),
        Some("fenekskins-neoforge-1.21.1-0.1.2.jar")
    );
    assert_eq!(
        file_for("1.21.1", Some(Forge)),
        Some("fenekskins-forge-1.21.1-0.1.2.jar")
    );
    assert_eq!(
        file_for("1.21.1", None),
        Some("fenekskins-agent-1.21.1-0.1.2.jar")
    );
    assert_eq!(
        file_for("1.12.2", Some(Forge)),
        Some("fenekskins-forge-1.12.2-0.1.2.jar")
    );
    // A placeholder entry is skipped, for Quilt too.
    assert_eq!(file_for("1.21.1", Some(Fabric)), None);
    assert_eq!(file_for("1.21.1", Some(Quilt)), None);
    // 1.12.2 has Forge only.
    for loader in [Some(Fabric), Some(Quilt), Some(NeoForge), None] {
        assert_eq!(file_for("1.12.2", loader), None, "{loader:?}");
    }
}

#[test]
fn other_versions_and_junk_get_nothing() {
    for game in [
        "26.1",
        "26.2",
        "26.3.1",
        "26.4",
        "1.21",
        "1.21.2",
        "1.21.10",
        "1.21.11",
        "1.12",
        "1.12.1",
        "1.20.1",
        "26.3 ",
        " 26.3",
        "26.3\0",
        "",
        "../26.3",
        "26.3/..",
        "1.21.1-pre1",
        "26.3-rc1",
    ] {
        for loader in [
            None,
            Some(LoaderKind::Fabric),
            Some(LoaderKind::Quilt),
            Some(LoaderKind::Forge),
            Some(LoaderKind::NeoForge),
        ] {
            assert_eq!(file_for(game, loader), None, "{game:?} {loader:?}");
        }
    }
}

#[test]
fn entries_that_are_not_sane_are_skipped() {
    let base = pinned(
        &["26.3"],
        Target::Fabric,
        "fenekskins-fabric-26.3-0.1.2.jar",
    );
    assert!(base.pinned());
    let upper = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";
    for bad in [
        Jar {
            sha256: PLACEHOLDER_SHA256,
            ..base
        },
        Jar { size: 0, ..base },
        Jar {
            size: MAX_JAR_BYTES + 1,
            ..base
        },
        Jar {
            sha256: &H[1..],
            ..base
        },
        Jar {
            sha256: upper,
            ..base
        },
        Jar {
            sha256: "g123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            ..base
        },
        Jar {
            file: "sodium.jar",
            ..base
        },
        Jar {
            file: "fenekskins-../x.jar",
            ..base
        },
        Jar {
            file: "fenekskins-a\\x.jar",
            ..base
        },
        Jar {
            file: "fenekskins-.jar",
            ..base
        },
    ] {
        assert!(!bad.pinned(), "{bad:?}");
    }
}

#[test]
fn only_names_like_ours_count_as_ours() {
    for ours in [
        "fenekskins-fabric-26.3-0.1.2.jar",
        "fenekskins-old.jar",
        "FenekSkins-Fabric-1.21.1-0.0.1.JAR",
    ] {
        assert!(is_ours(ours), "{ours}");
    }
    for other in [
        "fenekskins-.jar",
        "fenekskins.jar",
        "fenekskins-x.jar.disabled",
        "fenekskins-x.zip",
        "my-fenekskins-x.jar",
        "sodium-fabric-0.6.jar",
        ".fenekskins-x.jar",
        "",
    ] {
        assert!(!is_ours(other), "{other}");
    }
    assert!(is_our_temp(
        ".fenekskins-fabric-26.3-0.1.2.jar.tmp-0123abcd"
    ));
    assert!(!is_our_temp(".sodium.jar.tmp-0123abcd"));
    assert!(!is_our_temp("fenekskins-x.jar"));

    // The names before 1.0.0 are only ever removed.
    for old in [
        "launcherskins-fabric-26.3-0.9.3.jar",
        "LauncherSkins-Forge-1.20.1-0.8.3.JAR",
        ".launcherskins-fabric-26.3-0.9.3.jar.tmp-0123abcd",
    ] {
        assert!(was_ours(old), "{old}");
        assert!(!is_ours(old) && !is_our_temp(old), "{old}");
    }
    for other in [
        "launcherskins-.jar",
        "launcherskins.jar",
        "launcherskins-x.jar.disabled",
        "my-launcherskins-x.jar",
        "fenekskins-x.jar",
        "",
    ] {
        assert!(!was_ours(other), "{other}");
    }
}

#[test]
fn the_api_address_is_one_plain_url() {
    assert_eq!(
        api_value(" https://skins.example.test "),
        Some("https://skins.example.test")
    );
    assert_eq!(
        api_value("http://127.0.0.1:8899"),
        Some("http://127.0.0.1:8899")
    );
    for junk in [
        "",
        "   ",
        "skins.example.test",
        "ftp://skins.example.test",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://skins.example.test/a b",
        "https://skins.example.test/\n-javaagent:x.jar",
        "https://skins.example.test/é",
        &format!("https://skins.example.test/{}", "a".repeat(300)),
    ] {
        assert_eq!(api_value(junk), None, "{junk:?}");
    }
}

/// A table with one jar of real content per target, as a release would be.
fn real_table() -> (&'static [Jar], Vec<(&'static str, Vec<u8>)>) {
    let mut jars = Vec::new();
    let mut contents = Vec::new();
    for (game, target, file) in [
        ("26.3", Target::Fabric, "fenekskins-fabric-26.3-0.1.2.jar"),
        ("26.3", Target::Forge, "fenekskins-forge-26.3-0.1.2.jar"),
        ("26.3", Target::Agent, "fenekskins-agent-26.3-0.1.2.jar"),
    ] {
        let bytes = format!("jar of {file}").into_bytes();
        let sha = hex::encode(Sha256Hasher::digest(&bytes));
        jars.push(Jar {
            games: Box::leak(Box::new([game])),
            target,
            file,
            sha256: Box::leak(sha.into_boxed_str()),
            size: bytes.len() as u64,
        });
        contents.push((file, bytes));
    }
    (Box::leak(jars.into_boxed_slice()), contents)
}

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn sync_replaces_our_jars_and_leaves_everything_else() {
    let (table, contents) = real_table();
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join("mods");
    let user = [
        ("sodium-fabric-0.6.jar", "player's mod"),
        ("fenekskins-notes.txt", "player's notes"),
        ("fenekskins-x.jar.disabled", "switched off by the player"),
        ("my-fenekskins-x.jar", "someone else's"),
    ];
    for (name, text) in user {
        put(&mods.join(name), text.as_bytes());
    }
    // A folder named like our jar, with something inside.
    put(&mods.join("fenekskins-x.jar").join("inside.txt"), b"kept");
    // Ours: an old version, another loader's, other case, a stale temp file.
    for name in [
        "fenekskins-fabric-26.3-0.0.9.jar",
        "fenekskins-forge-26.3-0.1.2.jar",
        "FenekSkins-Old.JAR",
        ".fenekskins-fabric-26.3-0.1.2.jar.tmp-0123abcd",
    ] {
        put(&mods.join(name), b"old");
    }
    // The current one, damaged.
    put(&mods.join(contents[0].0), b"damaged");

    sync_mods(
        &mods,
        Some((
            &Pick::of(&table[0], Capabilities::default()),
            &contents[0].1,
        )),
    )
    .unwrap();
    let mut expected: Vec<String> = user.iter().map(|(n, _)| (*n).to_owned()).collect();
    expected.push("fenekskins-x.jar".into());
    expected.push(contents[0].0.into());
    expected.sort();
    assert_eq!(names(&mods), expected);
    assert_eq!(
        std::fs::read(mods.join(contents[0].0)).unwrap(),
        contents[0].1
    );
    for (name, text) in user {
        assert_eq!(std::fs::read(mods.join(name)).unwrap(), text.as_bytes());
    }
    assert_eq!(
        std::fs::read(mods.join("fenekskins-x.jar").join("inside.txt")).unwrap(),
        b"kept"
    );

    // Again: nothing changes.
    sync_mods(
        &mods,
        Some((
            &Pick::of(&table[0], Capabilities::default()),
            &contents[0].1,
        )),
    )
    .unwrap();
    assert_eq!(names(&mods), expected);
}

#[test]
fn sync_without_a_jar_removes_ours_only_and_creates_nothing() {
    let (_, contents) = real_table();
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join("mods");
    sync_mods(&mods, None).unwrap();
    assert!(!mods.exists());

    put(&mods.join(contents[0].0), &contents[0].1);
    put(&mods.join("fenekskins-agent-26.3-0.1.2.jar"), b"x");
    put(&mods.join("sodium.jar"), b"player's");
    put(&mods.join("fenekskins-x.jar").join("a"), b"kept");
    sync_mods(&mods, None).unwrap();
    assert_eq!(names(&mods), ["fenekskins-x.jar", "sodium.jar"]);
}

#[test]
fn sync_into_a_mods_path_that_is_a_file_fails_without_harm() {
    let (table, contents) = real_table();
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join("mods");
    put(&mods, b"not a folder");
    assert!(
        sync_mods(
            &mods,
            Some((
                &Pick::of(&table[0], Capabilities::default()),
                &contents[0].1
            ))
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&mods).unwrap(), b"not a folder");
}

#[cfg(unix)]
#[test]
fn sync_removes_a_link_named_like_ours_but_not_its_target() {
    let (table, contents) = real_table();
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join("mods");
    let elsewhere = dir.path().join("elsewhere.jar");
    put(&elsewhere, b"player's file");
    std::fs::create_dir_all(&mods).unwrap();
    std::os::unix::fs::symlink(&elsewhere, mods.join("fenekskins-old.jar")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, mods.join(contents[0].0)).unwrap();
    sync_mods(
        &mods,
        Some((
            &Pick::of(&table[0], Capabilities::default()),
            &contents[0].1,
        )),
    )
    .unwrap();
    assert_eq!(names(&mods), [contents[0].0]);
    assert!(
        !std::fs::symlink_metadata(mods.join(contents[0].0))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read(mods.join(contents[0].0)).unwrap(),
        contents[0].1
    );
    assert_eq!(std::fs::read(&elsewhere).unwrap(), b"player's file");
}

struct Install {
    _dir: tempfile::TempDir,
    root: DataRoot,
    game: PathBuf,
}

fn install(root_name: &str) -> Install {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join(root_name)).unwrap();
    let game = root.path().join("instances").join("a").join("game");
    std::fs::create_dir_all(&game).unwrap();
    Install {
        _dir: dir,
        root,
        game,
    }
}

impl Install {
    fn managed(&self, file: &str) -> PathBuf {
        self.root.path().join(MANAGED_DIR).join(file)
    }

    async fn prepare(
        &self,
        table: &'static [Jar],
        game: &str,
        loader: Option<LoaderKind>,
        enabled: bool,
    ) -> Prepared {
        prepare_with(
            table,
            &self.root,
            None,
            &Setup {
                game_version: game,
                loader,
                enabled,
                game_dir: &self.game,
                listed: None,
            },
            &CancelToken::new(),
        )
        .await
    }
}

#[tokio::test]
async fn a_loader_gets_the_verified_jar_in_mods() {
    let (table, contents) = real_table();
    let i = install("data");
    put(&i.managed(contents[0].0), &contents[0].1);
    // Quilt takes the Fabric jar.
    let prepared = i
        .prepare(table, "26.3", Some(LoaderKind::Quilt), true)
        .await;
    assert_eq!(
        prepared,
        Prepared {
            active: true,
            agent: None,
            version: Some("0.1.2".to_owned()),
            capabilities: builtin_capabilities("26.3", Some(LoaderKind::Quilt)),
            problem: None,
        }
    );
    let mods = i.game.join("mods");
    assert_eq!(names(&mods), [contents[0].0]);
    assert_eq!(
        std::fs::read(mods.join(contents[0].0)).unwrap(),
        contents[0].1
    );

    // Switched off: ours leave, the player's stay.
    put(&mods.join("sodium.jar"), b"player's");
    let prepared = i
        .prepare(table, "26.3", Some(LoaderKind::Quilt), false)
        .await;
    assert_eq!(prepared, Prepared::default());
    assert_eq!(names(&mods), ["sodium.jar"]);
}

#[tokio::test]
async fn a_jar_under_the_old_name_is_removed_on_the_next_start() {
    let (table, contents) = real_table();
    let i = install("data");
    put(&i.managed(contents[0].0), &contents[0].1);
    let mods = i.game.join("mods");
    put(&mods.join("launcherskins-fabric-26.3-0.9.3.jar"), b"old");
    put(
        &mods.join(".launcherskins-fabric-26.3-0.9.3.jar.tmp-0123abcd"),
        b"old",
    );
    put(&mods.join("sodium.jar"), b"player's");
    let old_dir = i.root.path().join("shared").join("launcherskins");
    put(&old_dir.join("launcherskins-fabric-26.3-0.9.3.jar"), b"old");
    let prepared = i
        .prepare(table, "26.3", Some(LoaderKind::Fabric), true)
        .await;
    assert!(prepared.active);
    assert_eq!(names(&mods), [contents[0].0, "sodium.jar"]);
    assert!(!old_dir.exists());

    // Off, or on a version without a jar: still removed.
    put(&mods.join("launcherskins-forge-1.20.1-0.8.3.jar"), b"old");
    let prepared = i
        .prepare(table, "26.3", Some(LoaderKind::Fabric), false)
        .await;
    assert_eq!(prepared, Prepared::default());
    assert_eq!(names(&mods), ["sodium.jar"]);
}

#[tokio::test]
async fn a_jar_that_cannot_be_had_means_a_game_without_it() {
    let (table, contents) = real_table();
    let i = install("data");
    let mods = i.game.join("mods");
    put(&mods.join(contents[1].0), &contents[1].1);
    // Damaged in the managed folder and nothing to download it with.
    put(&i.managed(contents[1].0), b"tampered");
    let prepared = i
        .prepare(table, "26.3", Some(LoaderKind::Forge), true)
        .await;
    assert!(!prepared.active);
    assert!(prepared.problem.is_some());
    assert_eq!(names(&mods), Vec::<String>::new());
    // The damaged file is never copied.
    assert_eq!(
        std::fs::read(i.managed(contents[1].0)).unwrap(),
        b"tampered"
    );
}

#[tokio::test]
async fn an_unsupported_version_has_none_of_ours_in_mods() {
    let (table, _) = real_table();
    let i = install("data");
    let mods = i.game.join("mods");
    put(&mods.join("fenekskins-fabric-26.3-0.1.2.jar"), b"x");
    put(&mods.join("sodium.jar"), b"player's");
    let prepared = i
        .prepare(table, "1.21.4", Some(LoaderKind::Fabric), true)
        .await;
    assert_eq!(prepared, Prepared::default());
    assert_eq!(names(&mods), ["sodium.jar"]);
}

#[tokio::test]
async fn without_a_loader_the_agent_is_passed_from_the_managed_folder() {
    let (table, contents) = real_table();
    let i = install("data");
    let agent = i.managed(contents[2].0);
    put(&agent, &contents[2].1);
    let prepared = i.prepare(table, "26.3", None, true).await;
    assert_eq!(
        prepared,
        Prepared {
            active: true,
            agent: Some(agent.clone()),
            version: Some("0.1.2".to_owned()),
            capabilities: builtin_capabilities("26.3", None),
            problem: None,
        }
    );
    assert!(!i.game.join("mods").exists());

    assert_eq!(
        i.prepare(table, "26.3", None, false).await,
        Prepared::default()
    );
    // A damaged agent is not passed.
    put(&agent, b"tampered");
    let prepared = i.prepare(table, "26.3", None, true).await;
    assert_eq!(prepared.agent, None);
    assert!(prepared.problem.is_some());
}

#[tokio::test]
async fn an_agent_path_with_an_equals_sign_is_not_passed() {
    let (table, contents) = real_table();
    let i = install("a=b");
    put(&i.managed(contents[2].0), &contents[2].1);
    let prepared = i.prepare(table, "26.3", None, true).await;
    assert_eq!(prepared.agent, None);
    assert!(!prepared.active);
    assert!(prepared.problem.is_some());
}

#[tokio::test]
async fn the_real_table_never_hands_out_a_placeholder() {
    let i = install("data");
    for jar in JARS.iter().filter(|j| !j.pinned()) {
        // Even a file sitting in the managed folder is not used.
        put(&i.managed(jar.file), b"anything");
        let loader = match jar.target {
            Target::Fabric => Some(LoaderKind::Fabric),
            Target::NeoForge => Some(LoaderKind::NeoForge),
            Target::Forge => Some(LoaderKind::Forge),
            Target::Agent => None,
            Target::LabyMod => Some(LoaderKind::LabyMod),
        };
        let prepared = prepare(
            &i.root,
            None,
            &Setup {
                game_version: jar.games[0],
                loader,
                enabled: true,
                game_dir: &i.game,
                listed: None,
            },
            &CancelToken::new(),
        )
        .await;
        assert_eq!(prepared, Prepared::default(), "{}", jar.file);
    }
}

#[test]
fn every_game_version_and_target_has_at_most_one_build() {
    let mut seen = HashSet::new();
    for b in BUILDS {
        assert!(!b.games.is_empty(), "{}", b.label);
        // A build is named after its one version, or its first and last.
        let label = match b.games {
            [one] => (*one).to_owned(),
            [first, .., last] => format!("{first}-{last}"),
            [] => unreachable!(),
        };
        assert_eq!(b.label, label);
        for game in b.games {
            assert!(
                seen.insert((*game, b.target.as_str())),
                "{game} {:?}",
                b.target
            );
        }
        assert!(is_ours(&b.file(MOD_VERSION)));
    }
}

#[test]
fn builds_are_found_by_version_and_loader() {
    use LoaderKind::{Fabric, Forge, NeoForge, Quilt};
    let label = |game: &str, loader: Option<LoaderKind>| {
        Build::find(game, loader).map(|b| format!("{}-{}", b.target.as_str(), b.label))
    };
    assert_eq!(
        label("26.1.2", Some(Quilt)).as_deref(),
        Some("fabric-26.1-26.3")
    );
    assert_eq!(label("26.2", None).as_deref(), Some("agent-26.1-26.3"));
    assert_eq!(
        label("1.21.11", Some(Forge)).as_deref(),
        Some("forge-1.21.11")
    );
    assert_eq!(
        label("1.21.3", Some(NeoForge)).as_deref(),
        Some("neoforge-1.21.2-1.21.4")
    );
    assert_eq!(label("1.21.3", None).as_deref(), Some("agent-1.21.3"));
    assert_eq!(
        label("1.21.7", Some(Fabric)).as_deref(),
        Some("fabric-1.21.5-1.21.8")
    );
    // From 1.20.2 the skin is a PlayerSkin: one Fabric jar to 1.21.1, NeoForge from 1.20.5.
    assert_eq!(
        label("1.21", Some(Fabric)).as_deref(),
        Some("fabric-1.20.2-1.21.1")
    );
    assert_eq!(
        label("1.20.3", Some(Quilt)).as_deref(),
        Some("fabric-1.20.2-1.21.1")
    );
    assert_eq!(
        label("1.20.6", Some(NeoForge)).as_deref(),
        Some("neoforge-1.20.5-1.21.1")
    );
    assert_eq!(
        label("1.20.2", Some(NeoForge)).as_deref(),
        Some("neoforge-1.20.2-1.20.4")
    );
    assert_eq!(
        label("1.20.4", Some(Forge)).as_deref(),
        Some("forge-1.20.2-1.20.4")
    );
    assert_eq!(
        label("1.20.6", Some(Forge)).as_deref(),
        Some("forge-1.20.6-1.21")
    );
    assert_eq!(label("1.20.5", None).as_deref(), Some("agent-1.20.5"));
    // Forge 1.21 shares 1.20.6's jar; 1.21.1 has its own.
    assert_eq!(
        label("1.21", Some(Forge)).as_deref(),
        Some("forge-1.20.6-1.21")
    );
    assert_eq!(
        label("1.21.1", Some(Forge)).as_deref(),
        Some("forge-1.21.1")
    );
    // NeoForge for 1.20.1 runs Forge's jar.
    assert_eq!(
        label("1.20.1", Some(NeoForge)).as_deref(),
        Some("forge-1.17.1-1.20.1")
    );
    // One Fabric jar serves 1.15.2 to 1.20.1, one Forge jar 1.17.1 to 1.20.1; Forge 1.16.5
    // has its own, and one serves 1.15.2 to 1.16.4.
    assert_eq!(
        label("1.16.1", Some(Quilt)).as_deref(),
        Some("fabric-1.15.2-1.20.1")
    );
    assert_eq!(
        label("1.15.2", Some(Fabric)).as_deref(),
        Some("fabric-1.15.2-1.20.1")
    );
    assert_eq!(
        label("1.19.2", Some(Forge)).as_deref(),
        Some("forge-1.17.1-1.20.1")
    );
    assert_eq!(
        label("1.16.5", Some(Forge)).as_deref(),
        Some("forge-1.16.5")
    );
    assert_eq!(
        label("1.16.4", Some(Forge)).as_deref(),
        Some("forge-1.15.2-1.16.4")
    );
    // Before 1.15.2 Fabric registers a texture another way: 1.15 and 1.15.1 share a jar,
    // 1.14 to 1.14.4 another. Forge before 1.15.2 is a coremod.
    assert_eq!(
        label("1.15", Some(Quilt)).as_deref(),
        Some("fabric-1.15-1.15.1")
    );
    assert_eq!(
        label("1.14.1", Some(Fabric)).as_deref(),
        Some("fabric-1.14-1.14.4")
    );
    assert_eq!(
        label("1.15.1", Some(Forge)).as_deref(),
        Some("forge-1.15-1.15.1")
    );
    assert_eq!(
        label("1.14.4", Some(Forge)).as_deref(),
        Some("forge-1.14.2-1.14.4")
    );
    assert_eq!(label("1.15.1", None).as_deref(), Some("agent-1.15.1"));
    assert_eq!(label("1.14", None).as_deref(), Some("agent-1.14"));
    assert_eq!(label("1.19.3", None).as_deref(), Some("agent-1.19.3"));
    assert_eq!(label("1.18.2", None).as_deref(), Some("agent-1.18.2"));
    // Forge and the agent for every release from 1.7.10 that Forge has a stable build for.
    for game in [
        "1.13.2", "1.12.2", "1.11.2", "1.10.2", "1.9.4", "1.8.9", "1.7.10",
    ] {
        let forge = format!("forge-{game}");
        let agent = format!("agent-{game}");
        assert_eq!(label(game, Some(Forge)).as_deref(), Some(forge.as_str()));
        assert_eq!(label(game, None).as_deref(), Some(agent.as_str()));
    }
    // The newest test build: Fabric and the agent.
    assert_eq!(
        label("26.4.1", Some(Quilt)).as_deref(),
        Some("fabric-26.4.1")
    );
    assert_eq!(label("26.4.1", None).as_deref(), Some("agent-26.4.1"));
    // A release the slot held keeps its own builds (mod/mc-kept).
    assert_eq!(label("26.4", Some(Fabric)).as_deref(), Some("fabric-26.4"));
    assert_eq!(label("26.4", None).as_deref(), Some("agent-26.4"));
    assert_eq!(
        label("26.4", Some(NeoForge)).as_deref(),
        Some("neoforge-26.4")
    );
    assert_eq!(label("26.4", Some(Forge)).as_deref(), Some("forge-26.4"));
    for (game, loader) in [
        // Before 1.14 the mod is Forge and the agent only.
        ("1.12.2", Some(Fabric)),
        ("1.8.9", Some(Fabric)),
        ("1.8.8", Some(Forge)),
        ("1.7.2", Some(Forge)),
        ("1.18.2", Some(NeoForge)),
        ("1.14.4", Some(NeoForge)),
        // Forge has no stable build for 1.14, 1.14.1 or 1.20.5.
        ("1.14.1", Some(Forge)),
        ("1.20.5", Some(Forge)),
        ("26.4.1", Some(NeoForge)),
        // An older snapshot has no build once a newer one replaced it.
        ("26.4-snapshot-8", None),
        ("26.4-snapshot-8", Some(Fabric)),
        ("1.21.1-pre1", None),
        ("", None),
    ] {
        assert_eq!(label(game, loader), None, "{game} {loader:?}");
    }
}

/// CI builds the signed list from `mod/builds.json`: it names the same builds,
/// unless `mod/VERSION` is already the next release, whose builds the file then
/// describes until that release is pinned here.
#[test]
fn the_builds_file_for_the_signed_list_matches_the_builds() {
    let file: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../mod/builds.json")).unwrap();
    if include_str!("../../../mod/VERSION").trim() != MOD_VERSION {
        // Each game version still has one build per target, under a plain label.
        let mut seen = HashSet::new();
        for build in &file {
            let target = build["target"].as_str().unwrap();
            assert!(["fabric", "neoforge", "forge", "agent", "labymod"].contains(&target));
            let label = build["label"].as_str().unwrap();
            assert!(
                is_ours(&format!("fenekskins-{target}-{label}-0.0.0.jar")),
                "{label}"
            );
            for game in build["games"].as_array().unwrap() {
                let game = game.as_str().unwrap();
                assert!(game.len() <= 16, "{game}");
                assert!(seen.insert((target, game)), "{target} {game} twice");
            }
        }
        return;
    }
    let ours: Vec<serde_json::Value> = BUILDS
        .iter()
        .map(|b| {
            serde_json::json!({
                "target": b.target.as_str(),
                "label": b.label,
                "games": b.games,
            })
        })
        .collect();
    assert_eq!(file, ours, "mod/builds.json and BUILDS differ");
}

#[tokio::test]
async fn the_frame_counter_is_used_only_when_pinned_and_verified() {
    let cancel = CancelToken::new();
    let i = install("data");
    let bytes = b"frames agent".to_vec();
    let jar = Jar {
        games: &[],
        target: Target::Agent,
        file: "fenekskins-frames-0.9.0.jar",
        sha256: Box::leak(hex::encode(Sha256Hasher::digest(&bytes)).into_boxed_str()),
        size: bytes.len() as u64,
    };
    let unpinned = Jar { sha256: "", ..jar };
    assert_eq!(
        frames_agent_of(&unpinned, &i.root, None, &cancel).await,
        None
    );
    // Missing and nothing to download it with.
    assert_eq!(frames_agent_of(&jar, &i.root, None, &cancel).await, None);
    put(&i.managed(jar.file), &bytes);
    assert_eq!(
        frames_agent_of(&jar, &i.root, None, &cancel).await,
        Some(i.managed(jar.file))
    );
    put(&i.managed(jar.file), b"tampered!!!!");
    assert_eq!(frames_agent_of(&jar, &i.root, None, &cancel).await, None);
    // `-javaagent:<jar>=<file>` would be cut at a `=` in the jar's path.
    let odd = install("da=ta");
    put(&odd.managed(jar.file), &bytes);
    assert_eq!(frames_agent_of(&jar, &odd.root, None, &cancel).await, None);
}

#[test]
fn the_guard_is_in_every_loaders_jar_from_1_16_5() {
    use LoaderKind::*;
    for (game, loader) in [
        ("26.3", Some(Fabric)),
        ("26.3", Some(NeoForge)),
        ("26.3", Some(Forge)),
        ("1.21.11", Some(Quilt)),
        ("1.21.4", Some(NeoForge)),
        ("1.20.4", Some(Forge)),
        ("1.20.1", Some(Forge)),
        ("1.20.1", Some(NeoForge)),
        ("1.18.2", Some(Fabric)),
        ("1.17.1", Some(Forge)),
        ("1.17.1", Some(Fabric)),
    ] {
        assert!(guarded_build(game, loader), "{game} {loader:?}");
    }
    for (game, loader) in [
        ("1.16.5", Some(Fabric)),
        ("1.16.5", Some(Forge)),
        ("1.15.2", Some(Fabric)),
        ("1.16.4", Some(Forge)),
        ("1.12.2", Some(Forge)),
        ("1.7.10", Some(Forge)),
        ("26.3", None),
        ("1.20.1", Some(OptiFine)),
        ("1.12.2", Some(Cleanroom)),
    ] {
        assert!(!guarded_build(game, loader), "{game} {loader:?}");
    }
    // Not before a release of the mod that has it.
    assert_eq!(guards("26.3", Some(Fabric)), GUARD_FROM.is_some());
    // Forge 1.7.10 to 1.12.2: the coremod's guard, from its own release.
    for game in ["1.12.2", "1.11.2", "1.10.2", "1.9.4", "1.8.9", "1.7.10"] {
        assert!(legacy_guarded_build(game, Some(Forge)), "{game}");
        assert_eq!(
            guards(game, Some(Forge)),
            GUARD_FROM.is_some() && LEGACY_GUARD_FROM.is_some(),
            "{game}"
        );
    }
    // 1.16: no SLF4J for the guard's log, and Fabric's level ticks block entities itself;
    // from their own release.
    for (game, loader) in [
        ("1.16.5", Some(Fabric)),
        ("1.16.4", Some(Fabric)),
        ("1.16", Some(Fabric)),
        ("1.16.5", Some(Forge)),
    ] {
        assert!(guarded_1_16_build(game, loader), "{game} {loader:?}");
        assert_eq!(
            guards(game, loader),
            GUARD_FROM.is_some() && GUARD_1_16_FROM.is_some(),
            "{game} {loader:?}"
        );
    }
    for (game, loader) in [
        ("1.15.2", Some(Fabric)),
        ("1.16.4", Some(Forge)),
        ("1.16.5", None),
        ("1.17.1", Some(Fabric)),
    ] {
        assert!(!guarded_1_16_build(game, loader), "{game} {loader:?}");
    }
    // The game with no loader: the agents from 1.16 on, from their own release.
    for game in [
        "26.4.1", "26.3", "26.1", "1.21.11", "1.21.5", "1.20.1", "1.17", "1.16.5", "1.16",
        "1.12.2", "1.9.4", "1.8.9", "1.7.10",
    ] {
        assert!(agent_guarded_build(game, None), "{game}");
        assert_eq!(
            guards(game, None),
            GUARD_FROM.is_some() && AGENT_GUARD_FROM.is_some(),
            "{game}"
        );
    }
    for (game, loader) in [
        ("26.3", Some(Fabric)),
        ("1.15.2", None),
        ("1.13.2", None),
        ("1.12.2", Some(OptiFine)),
        ("1.20.1", Some(OptiFine)),
        ("1.20.1", Some(Fabric)),
    ] {
        assert!(!agent_guarded_build(game, loader), "{game} {loader:?}");
    }
    for (game, loader) in [
        ("1.12.2", None),
        ("1.12.2", Some(Cleanroom)),
        ("1.12.2", Some(OptiFine)),
        ("1.13.2", Some(Forge)),
        ("1.16.4", Some(Forge)),
        ("1.7.2", Some(Forge)),
        ("1.20.1", Some(Forge)),
    ] {
        assert!(!legacy_guarded_build(game, loader), "{game} {loader:?}");
    }
    // From 1.0.81 every jar of ours but LabyMod's agent.
    for (game, loader) in [
        ("1.15.2", Some(Fabric)),
        ("1.15.2", Some(Forge)),
        ("1.14.4", Some(Quilt)),
        ("1.14.4", None),
        ("1.13.2", Some(Forge)),
        ("1.13.2", None),
        ("1.12.2", Some(Forge)),
        ("26.3", Some(Fabric)),
    ] {
        assert!(any_guarded_build(game, loader), "{game} {loader:?}");
    }
    for (game, loader) in [
        ("1.14.4", Some(OptiFine)),
        ("1.12.2", Some(Cleanroom)),
        ("1.7.2", Some(Forge)),
        ("1.21.11", Some(LabyMod)),
    ] {
        assert!(!any_guarded_build(game, loader), "{game} {loader:?}");
    }
}

#[test]
fn a_world_is_searched_in_only_where_quick_play_opens_it_and_the_jar_counts_ticks() {
    use LoaderKind::*;
    for (game, loader) in [
        ("26.3", Some(Fabric)),
        ("26.3", Some(NeoForge)),
        ("1.21.11", Some(Quilt)),
        ("1.21.1", Some(NeoForge)),
        ("1.20.4", Some(NeoForge)),
        ("1.20.1", Some(Fabric)),
        ("1.20", Some(Forge)),
    ] {
        assert!(world_probe_build(game, loader), "{game} {loader:?}");
    }
    for (game, loader) in [
        // No Quick Play before 1.20, no loader means no mods to search.
        ("1.19.4", Some(Fabric)),
        ("1.18.2", Some(Forge)),
        ("1.12.2", Some(Forge)),
        // Forge there crashes in a world opened at once.
        ("1.20.4", Some(Forge)),
        ("26.3", None),
        ("1.20.1", Some(OptiFine)),
    ] {
        assert!(!world_probe_build(game, loader), "{game} {loader:?}");
    }
    // Before 1.20 the mod opens the world, in every loader's jar.
    for (game, loader) in [
        ("1.19.4", Some(Fabric)),
        ("1.18.2", Some(Forge)),
        ("1.16.5", Some(Quilt)),
        ("1.14.4", Some(Forge)),
        ("1.13.2", Some(Forge)),
        ("1.8.9", Some(Forge)),
        ("1.7.10", Some(Forge)),
    ] {
        assert!(world_open_build(game, loader), "{game} {loader:?}");
    }
    for (game, loader) in [
        ("1.20.1", Some(Fabric)),
        ("1.20.4", Some(Forge)),
        ("1.12.2", None),
        ("1.12.2", Some(OptiFine)),
        ("1.12.2", Some(Cleanroom)),
        ("1.7.2", Some(Forge)),
    ] {
        assert!(!world_open_build(game, loader), "{game} {loader:?}");
    }
    assert_eq!(
        probes_worlds("26.3", Some(Fabric)),
        WORLD_PROBE_FROM.is_some()
    );
}

#[test]
fn the_parental_control_is_in_the_jars_from_1_20_2() {
    use LoaderKind::Fabric;
    for label in [
        "1.20.2",
        "1.20.2-1.21.1",
        "1.21",
        "1.21.11",
        "26.1-26.3",
        "26.4.1",
    ] {
        assert!(parental_build(label), "{label}");
    }
    for label in [
        "1.20.1",
        "1.15.2-1.20.1",
        "1.17.1-1.20.1",
        "1.12.2",
        "1.7.10",
        "",
        "x",
    ] {
        assert!(!parental_build(label), "{label}");
    }
    // Not before the release that brings it is pinned.
    let pinned = mod_meta::compare(MOD_VERSION, PARENTAL_FROM.unwrap_or("99"))
        .is_some_and(|o| o != std::cmp::Ordering::Less);
    assert_eq!(parental_in_game("1.21.4", Some(Fabric)), pinned);
    assert_eq!(parental_in_game("1.21.4", None), pinned);
    // The older jars from the release that brings it to them.
    let old = mod_meta::compare(MOD_VERSION, PARENTAL_OLD_FROM.unwrap_or("99"))
        .is_some_and(|o| o != std::cmp::Ordering::Less);
    for (game, loader) in [
        ("1.20.1", Some(Fabric)),
        ("1.16.5", Some(LoaderKind::Forge)),
        ("1.12.2", Some(LoaderKind::Forge)),
        ("1.7.10", None),
    ] {
        assert_eq!(parental_in_game(game, loader), old, "{game}");
    }
    // A game the mod has no jar for never gets it.
    assert!(!parental_in_game("b1.7.3", None));
}

#[test]
fn labymod_under_the_parental_control_needs_our_checked_agent_jar() {
    // Every LabyMod game the parental control allows has the agent seen working inside
    // LabyMod and its pinned LabyMod jar; any other game is refused.
    for game in crate::loader::labymod::game_versions() {
        let laby = Some(LoaderKind::LabyMod);
        let pinned = find(&game, laby).is_some_and(|j| j.target == Target::LabyMod);
        let checked = crate::loader::labymod::agent_checked(&game);
        assert_eq!(
            labymod_under_parental(&game),
            pinned && checked && parental_in_game(&game, laby),
            "{game}"
        );
        if !pinned || !checked {
            assert!(!labymod_under_parental(&game), "{game}");
        }
    }
    // A game LabyMod does not run is never allowed.
    assert!(!labymod_under_parental("1.2.5"));
}

#[test]
fn labymod_under_the_parental_control_takes_the_signed_lists_jar() {
    // A LabyMod game whose agent jar comes only from the signed list (no built-in jar,
    // as for a game checked after this launcher was built) is allowed when that jar has
    // the parental control, and refused when it has not.
    let listed = |game: &str, features: &[&str]| -> list::List {
        serde_json::from_value(serde_json::json!({
            "kind": "skins-mod",
            "channel": "stable",
            "serial": 1,
            "version": "99.0.0",
            "jars": [{
                "target": "labymod",
                "games": [game],
                "file": format!("fenekskins-labymod-{game}-99.0.0.jar"),
                "sha256": "0".repeat(64),
                "size": 1,
                "features": features,
            }],
        }))
        .unwrap()
    };
    // A new build ships with no game checked under parental control until the Game test
    // passes on it again: then every game is refused, whatever the list's jar has.
    let Some(game) = crate::loader::labymod::list().parental.first().cloned() else {
        for game in crate::loader::labymod::game_versions() {
            let parental = listed(&game, &["parental"]);
            assert!(
                !labymod_under_parental_in(&[], Some(&parental), &game),
                "{game}"
            );
        }
        return;
    };
    let parental = listed(&game, &["parental"]);
    assert!(labymod_under_parental_in(&[], Some(&parental), &game));
    assert!(!labymod_under_parental_in(
        &[],
        Some(&listed(&game, &[])),
        &game
    ));
    assert!(!labymod_under_parental_in(&[], None, &game));
    // Never for a game LabyMod's agent was not checked in, whatever the list says.
    assert!(!labymod_under_parental_in(&[], Some(&parental), "1.2.5"));
}

#[cfg(unix)]
#[test]
fn a_linked_mods_folder_is_not_followed() {
    let (table, contents) = real_table();
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("fenekskins-old-1.0.0.jar"), b"theirs").unwrap();
    let mods = dir.path().join("mods");
    std::os::unix::fs::symlink(&outside, &mods).unwrap();
    let pick = Pick::of(&table[0], Capabilities::default());
    assert!(sync_mods(&mods, Some((&pick, &contents[0].1))).is_err());
    assert!(sync_mods(&mods, None).is_err());
    assert_eq!(names(&outside), ["fenekskins-old-1.0.0.jar"]);
}
