//! "Find the culprit" on pretend runs: no game, the runner decides from
//! the files on disk whether the run crashes.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::groups::{Graph, UnitInfo};
use super::ledger::{self, Ledger};
use super::search::{Finding, Search, Step, Verdict};
use super::*;

fn unit(ids: &[&str], needs: &[&str]) -> UnitInfo {
    UnitInfo {
        ids: ids.iter().map(|s| (*s).to_owned()).collect(),
        needs: needs.iter().map(|s| (*s).to_owned()).collect(),
        project: None,
        requires: Vec::new(),
    }
}

/// Runs a search where `crashes` says whether a set of groups crashes.
fn search_with(
    searched: Vec<u32>,
    common: Vec<u32>,
    crashes: impl Fn(&[u32]) -> Verdict,
) -> (Option<Finding>, u32) {
    let mut search = Search::new(searched, common);
    let mut runs = 0;
    while let Some(on) = search.next() {
        runs += 1;
        assert!(runs < 200, "a search that never ends");
        search.feed(crashes(&on));
        // Every step survives being written and read back.
        let text = serde_json::to_string(&search).unwrap();
        search = serde_json::from_str(&text).unwrap();
    }
    (search.finding().cloned(), runs)
}

fn culprits(set: &'static [u32]) -> impl Fn(&[u32]) -> Verdict {
    move |on: &[u32]| {
        if set.iter().all(|g| on.contains(g)) {
            Verdict::Crash
        } else {
            Verdict::Menu
        }
    }
}

#[test]
fn one_culprit_is_found_in_about_log2_runs() {
    for n in [2u32, 3, 7, 50, 100, 300] {
        for culprit in [0, n / 2, n - 1] {
            let groups: Vec<u32> = (0..n).collect();
            let (finding, runs) = search_with(groups, Vec::new(), |on| {
                if on.contains(&culprit) {
                    Verdict::Crash
                } else {
                    Verdict::Menu
                }
            });
            assert_eq!(finding, Some(Finding::Found(vec![culprit])), "n={n}");
            let levels = 32 - (n - 1).leading_zeros();
            // All, nothing, then at most two runs a level.
            assert!(
                runs <= 2 + 2 * levels,
                "n={n} culprit={culprit} runs={runs}"
            );
        }
    }
}

#[test]
fn a_pair_that_crashes_only_together_is_found() {
    for pair in [&[3u32, 41][..], &[0, 1], &[10, 11], &[0, 49]] {
        let set: &'static [u32] = Box::leak(pair.to_vec().into_boxed_slice());
        let (finding, runs) = search_with((0..50).collect(), Vec::new(), culprits(set));
        assert_eq!(finding, Some(Finding::Found(set.to_vec())));
        assert!(runs <= super::MAX_RUNS, "{runs}");
    }
    // Three together.
    let (finding, _) = search_with((0..20).collect(), Vec::new(), culprits(&[2, 9, 17]));
    assert_eq!(finding, Some(Finding::Found(vec![2, 9, 17])));
}

#[test]
fn the_ends_without_a_culprit() {
    // Without mods it crashes too.
    let (finding, runs) = search_with((0..10).collect(), Vec::new(), |_| Verdict::Crash);
    assert_eq!(finding, Some(Finding::NotMods));
    assert_eq!(runs, 2);
    // The crash does not come back.
    let (finding, runs) = search_with((0..10).collect(), Vec::new(), |_| Verdict::Menu);
    assert_eq!(finding, Some(Finding::NotAgain));
    assert_eq!(runs, 1);
    // Another crash every time is no culprit either.
    let (finding, _) = search_with((0..10).collect(), Vec::new(), |on| {
        if on.len() == 10 {
            Verdict::Crash
        } else {
            Verdict::Unclear
        }
    });
    assert!(matches!(finding, Some(Finding::NotMods)));
}

#[test]
fn common_libraries_stay_on_and_are_searched_last() {
    // Groups 0..8 are searched with 8 and 9 on; the culprit is 4.
    let seen: Arc<Mutex<Vec<Vec<u32>>>> = Arc::default();
    let log = Arc::clone(&seen);
    let (finding, _) = search_with((0..8).collect(), vec![8, 9], move |on| {
        log.lock().unwrap().push(on.to_vec());
        if on.contains(&4) {
            Verdict::Crash
        } else {
            Verdict::Menu
        }
    });
    assert_eq!(finding, Some(Finding::Found(vec![4])));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[1], Vec::<u32>::new());
    assert_eq!(seen[2], vec![8, 9]);
    assert!(
        seen[3..]
            .iter()
            .all(|on| on.contains(&8) && on.contains(&9))
    );
    // The library itself is the culprit.
    let (finding, _) = search_with((0..8).collect(), vec![8, 9], |on| {
        if on.contains(&9) {
            Verdict::Crash
        } else {
            Verdict::Menu
        }
    });
    assert_eq!(finding, Some(Finding::Found(vec![9])));
}

#[test]
fn a_mod_starts_only_with_what_it_needs() {
    // 0 needs 1, 1 needs 2; 3 and 4 need each other; 5 is alone.
    let units = vec![
        unit(&["a"], &["b"]),
        unit(&["b"], &["c", "minecraft", "fabricloader"]),
        unit(&["c"], &[]),
        unit(&["d"], &["e"]),
        unit(&["e"], &["d"]),
        unit(&["f"], &["nobody-gives-this"]),
    ];
    let graph = Graph::build(&units);
    assert!(graph.is_sound(units.len()));
    assert_eq!(graph.groups.len(), 5, "{:?}", graph.groups);
    let group_of = graph.group_of();
    assert_eq!(group_of[3], group_of[4]);
    let on = graph.closure(&[group_of[0]]);
    assert_eq!(on, BTreeSet::from([0, 1, 2]));
    let on = graph.closure(&[group_of[3]]);
    assert_eq!(on, BTreeSet::from([3, 4]));
    assert!(graph.common.is_empty());
}

#[test]
fn a_library_many_mods_need_is_common() {
    let mut units = vec![unit(&["lib"], &[]), unit(&["fabric-api"], &[])];
    for i in 0..4 {
        units.push(unit(&[&format!("m{i}")], &["lib"]));
    }
    let graph = Graph::build(&units);
    let group_of = graph.group_of();
    assert!(graph.common.contains(&group_of[0]));
    assert!(graph.common.contains(&group_of[1]));
    assert_eq!(graph.searched().len(), 4);
    // Never every group: then nothing would be searched.
    let only = Graph::build(&[unit(&["fabric-api"], &[]), unit(&["qsl"], &[])]);
    assert!(only.common.is_empty());
}

#[test]
fn a_long_chain_or_circle_never_overflows() {
    let n = groups::MAX_UNITS;
    let units: Vec<UnitInfo> = (0..n)
        .map(|i| {
            let next = format!("m{}", (i + 1) % n);
            unit(&[&format!("m{i}")], &[&next])
        })
        .collect();
    let graph = Graph::build(&units);
    // One circle of all of them.
    assert_eq!(graph.groups.len(), 1);
    let chain: Vec<UnitInfo> = (0..n)
        .map(|i| {
            let next = format!("m{}", i + 1);
            unit(&[&format!("m{i}")], &[&next])
        })
        .collect();
    let graph = Graph::build(&chain);
    assert_eq!(graph.groups.len(), n);
    assert_eq!(graph.closure(&[0]).len(), n);
}

#[test]
fn junk_ids_are_left_out() {
    let long = "x".repeat(500);
    let units = vec![
        unit(
            &["ok", "", "../x", "a b", &long, "Ünï"],
            &["", "ok", "../x"],
        ),
        unit(&["two"], &["OK"]),
    ];
    let graph = Graph::build(&units);
    assert_eq!(graph.needs[1], vec![0]);
    assert!(graph.needs[0].is_empty());
}

// ----- on disk -----

/// A Fabric jar giving `id` and needing `needs`.
fn jar(mods: &Path, name: &str, id: &str, needs: &[&str]) {
    let depends: serde_json::Map<String, serde_json::Value> = needs
        .iter()
        .map(|n| ((*n).to_owned(), serde_json::Value::from("*")))
        .collect();
    let manifest = serde_json::json!({
        "schemaVersion": 1, "id": id, "version": "1.0.0", "depends": depends,
    });
    let file = std::fs::File::create(mods.join(name)).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    zip.finish().unwrap();
}

struct Folder {
    _dir: tempfile::TempDir,
    dirs: Dirs,
}

fn folder() -> Folder {
    let dir = tempfile::tempdir().unwrap();
    let instance = dir.path().join("instance");
    let game = instance.join("game");
    std::fs::create_dir_all(game.join("mods")).unwrap();
    Folder {
        _dir: dir,
        dirs: Dirs { instance, game },
    }
}

fn mods_of(f: &Folder) -> std::path::PathBuf {
    f.dirs.game.join("mods")
}

fn start_of<'a>(lock: &'a crate::mods::content::ContentLock) -> Start<'a> {
    Start {
        signature: "mixin_failed/modId=boom",
        kind: "mixin_failed",
        crash_seconds: 30,
        loader: Some(mod_meta::Loader::Fabric),
        version: "1.21.1",
        lock,
        crash_run: Some("0b5c1c1e-5f53-4c35-9d0a-6c7c0f1d2e3a"),
        world: None,
    }
}

/// A pretend game: crashes like the search's crash when every jar of `culprit`
/// is on, says another mod is missing when a jar is on without what it needs
/// and `strict` is set, else reaches the menu.
struct Pretend {
    mods: std::path::PathBuf,
    culprit: Vec<&'static str>,
    runs: Mutex<Vec<BTreeSet<String>>>,
    /// Needs the pretend loader checks: (file, needed file, needer id, needed id).
    needs: Vec<(&'static str, &'static str, &'static str, &'static str)>,
    /// Stops the search at this run, like the player's button.
    stop_at: Option<usize>,
}

impl Pretend {
    fn on(&self) -> BTreeSet<String> {
        std::fs::read_dir(&self.mods)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".jar"))
            .collect()
    }
}

impl Runner for Pretend {
    fn run<'a>(&'a self, turn: &'a Turn) -> BoxFuture<'a, LauncherResult<Seen>> {
        Box::pin(async move {
            let on = self.on();
            let n = {
                let mut runs = self.runs.lock().unwrap();
                runs.push(on.clone());
                runs.len()
            };
            if self.stop_at == Some(n) {
                turn.stop.cancel();
                return Err(LauncherError::new(ErrorCode::OperationCancelled, "stopped"));
            }
            for (file, needed, by, id) in &self.needs {
                if on.contains(*file) && !on.contains(*needed) {
                    return Ok(Seen {
                        menu: false,
                        crash: Some(Crash {
                            signature: format!("missing_dependency/{by}/{id}"),
                            kind: "missing_dependency".to_owned(),
                            mod_id: Some((*by).to_owned()),
                            dependency_id: Some((*id).to_owned()),
                        }),
                    });
                }
            }
            if self.culprit.iter().all(|c| on.contains(*c)) {
                return Ok(Seen {
                    menu: false,
                    crash: Some(Crash {
                        signature: "mixin_failed/modId=boom".to_owned(),
                        kind: "mixin_failed".to_owned(),
                        mod_id: None,
                        dependency_id: None,
                    }),
                });
            }
            Ok(Seen {
                menu: true,
                crash: None,
            })
        })
    }
}

fn turn() -> Turn {
    Turn {
        wait: Duration::from_secs(1),
        stop: CancelToken::new(),
        ask: Arc::new(Ask::default()),
        world: None,
    }
}

fn hashes(mods: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all: Vec<(String, Vec<u8>)> = std::fs::read_dir(mods)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| {
            (
                e.file_name().into_string().unwrap(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect();
    all.sort();
    all
}

fn many_mods(mods: &Path, n: usize) {
    jar(mods, "fabric-api.jar", "fabric-api", &[]);
    for i in 0..n {
        jar(
            mods,
            &format!("mod-{i:02}.jar"),
            &format!("mod{i}"),
            &["fabric-api"],
        );
    }
}

#[tokio::test]
async fn a_search_finds_the_mod_and_puts_every_file_back() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 20);
    jar(
        &mods,
        "fenekskins-fabric-1.21.1-0.8.4.jar",
        "fenekskins",
        &[],
    );
    // Turned off by the player: stays off.
    jar(&mods, "old.jar.disabled", "old", &[]);
    std::fs::write(mods.join("notes.txt"), b"mine").unwrap();
    let before = hashes(&mods);
    let lock = crate::mods::content::ContentLock::default();
    let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    assert_eq!(ledger.files.len(), 21);
    assert!(
        ledger
            .files
            .iter()
            .all(|e| !e.file.starts_with("fenekskins"))
    );
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-13.jar"],
        runs: Mutex::default(),
        needs: Vec::new(),
        stop_at: None,
    };
    let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert_eq!(
        outcome.end,
        End::Found {
            mods: vec![Culprit {
                file: "mod-13.jar".to_owned(),
                title: Some("mod13".to_owned()),
                project: None,
                id: Some("mod13".to_owned()),
                version: Some("1.0.0".to_owned()),
            }]
        }
    );
    assert!(outcome.restored.is_clean());
    assert!(outcome.runs <= 12, "{}", outcome.runs);
    assert_eq!(hashes(&mods), before);
    assert!(!Ledger::path(&f.dirs.instance).exists());
    // Ours was always on, the player's turned-off jar always off.
    for on in pretend.runs.lock().unwrap().iter() {
        assert!(on.contains("fenekskins-fabric-1.21.1-0.8.4.jar"));
        assert!(!on.contains("old.jar"));
    }
}

#[tokio::test]
async fn a_pair_is_found_on_disk() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 16);
    let lock = crate::mods::content::ContentLock::default();
    let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-02.jar", "mod-11.jar"],
        runs: Mutex::default(),
        needs: Vec::new(),
        stop_at: None,
    };
    let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
    let End::Found { mods: found } = outcome.end else {
        panic!("{:?}", outcome.end);
    };
    let files: Vec<&str> = found.iter().map(|c| c.file.as_str()).collect();
    assert_eq!(files, ["mod-02.jar", "mod-11.jar"]);
    assert!(outcome.runs <= MAX_RUNS);
}

#[tokio::test]
async fn a_need_the_jars_do_not_name_is_learned_from_the_loader() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 8);
    // mod-05 needs mod-06 but its jar does not say so.
    let lock = crate::mods::content::ContentLock::default();
    let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-01.jar"],
        runs: Mutex::default(),
        needs: vec![("mod-05.jar", "mod-06.jar", "mod5", "mod6")],
        stop_at: None,
    };
    let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert!(
        matches!(&outcome.end, End::Found { mods } if mods.len() == 1 && mods[0].file == "mod-01.jar"),
        "{:?}",
        outcome.end
    );
    // After it was learned, mod-05 never ran without mod-06.
    let runs = pretend.runs.lock().unwrap();
    let first = runs
        .iter()
        .position(|on| on.contains("mod-05.jar") && !on.contains("mod-06.jar"));
    if let Some(first) = first {
        assert!(
            runs[first + 1..]
                .iter()
                .all(|on| !on.contains("mod-05.jar") || on.contains("mod-06.jar"))
        );
    }
}

#[tokio::test]
async fn a_stopped_search_puts_everything_back() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 10);
    let before = hashes(&mods);
    let lock = crate::mods::content::ContentLock::default();
    let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-03.jar"],
        runs: Mutex::default(),
        needs: Vec::new(),
        stop_at: Some(3),
    };
    let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert_eq!(outcome.end, End::Stopped { why: Why::Player });
    assert_eq!(hashes(&mods), before);
    assert!(!Ledger::path(&f.dirs.instance).exists());
}

#[tokio::test]
async fn a_launcher_closed_midway_goes_on_from_its_ledger() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 12);
    let before = hashes(&mods);
    let lock = crate::mods::content::ContentLock::default();
    let mut ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    // Two steps done, files of the third turned off, then the launcher went.
    ledger.search.feed(Verdict::Crash);
    ledger.search.feed(Verdict::Menu);
    ledger.runs = 2;
    let on = ledger.graph.closure(&ledger.search.next().unwrap());
    ledger.save(&f.dirs.instance).unwrap();
    ledger::apply(&f.dirs.game, &ledger, &on).unwrap();
    assert_ne!(hashes(&mods), before);

    let loaded = Ledger::load(&f.dirs.instance).unwrap().unwrap();
    assert_eq!(loaded, ledger);
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-07.jar"],
        runs: Mutex::default(),
        needs: Vec::new(),
        stop_at: None,
    };
    let outcome = drive(loaded, &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert!(matches!(&outcome.end, End::Found { mods } if mods[0].file == "mod-07.jar"));
    assert_eq!(hashes(&mods), before);

    // Or the player puts it all back without going on.
    ledger.save(&f.dirs.instance).unwrap();
    ledger::apply(&f.dirs.game, &ledger, &on).unwrap();
    let restored = put_back(&Ledger::load(&f.dirs.instance).unwrap().unwrap(), &f.dirs).await;
    assert!(restored.is_clean());
    assert_eq!(hashes(&mods), before);
    assert!(!Ledger::path(&f.dirs.instance).exists());
}

#[tokio::test]
async fn a_damaged_or_planted_ledger_is_never_followed() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 4);
    let lock = crate::mods::content::ContentLock::default();
    let good = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    assert_eq!(
        good.crash_run.as_deref(),
        Some("0b5c1c1e-5f53-4c35-9d0a-6c7c0f1d2e3a")
    );
    let path = Ledger::path(&f.dirs.instance);

    // Junk with no copy.
    std::fs::write(&path, b"{ not json").unwrap();
    assert_eq!(Ledger::load(&f.dirs.instance), Err(ledger::Damaged));

    // Planted names that leave the mods folder, odd hashes, indexes out of range.
    let mut bad = Vec::new();
    for name in [
        "../../evil.jar",
        "a/b.jar",
        "x.txt",
        ".hidden.jar",
        "fenekskins-x.jar",
        "launcherskins-x.jar",
        "a.jar:b.jar",
        "a\u{1}.jar",
        "nul|.jar",
        "trailing.jar ",
    ] {
        let mut l = good.clone();
        l.files[0].file = name.to_owned();
        bad.push(l);
    }
    let mut l = good.clone();
    l.files[0].sha256 = "XYZ".to_owned();
    bad.push(l);
    let mut l = good.clone();
    l.graph.needs[0].push(999);
    bad.push(l);
    let mut l = good.clone();
    l.files[1].file = l.files[0].file.to_uppercase();
    bad.push(l);
    let mut l = good.clone();
    l.signature = "a\nb".to_owned();
    bad.push(l);
    // The crash's run id goes into a report: only a launcher's own form.
    for run in [
        "../x",
        "0B5C1C1E-5F53-4C35-9D0A-6C7C0F1D2E3A",
        "0b5c1c1e5f534c359d0a6c7c0f1d2e3a",
        "",
    ] {
        let mut l = good.clone();
        l.crash_run = Some(run.to_owned());
        bad.push(l);
    }
    let mut l = good.clone();
    l.search.step = search::Step::Narrow {
        frames: vec![search::Frame {
            base: vec![],
            set: vec![0, 77],
            phase: search::Phase::First,
        }],
    };
    bad.push(l);
    for l in bad {
        assert!(!l.is_sound(), "{:?}", l.files[0].file);
        ledger::Ledger::remove(&f.dirs.instance);
        std::fs::write(&path, serde_json::to_vec(&l).unwrap()).unwrap();
        assert_eq!(Ledger::load(&f.dirs.instance), Err(ledger::Damaged));
    }

    // A damaged primary with a good copy uses the copy.
    ledger::Ledger::remove(&f.dirs.instance);
    good.save(&f.dirs.instance).unwrap();
    good.save(&f.dirs.instance).unwrap();
    std::fs::write(&path, b"junk").unwrap();
    assert_eq!(Ledger::load(&f.dirs.instance).unwrap(), Some(good));
}

#[tokio::test]
async fn a_folder_the_player_changed_stops_the_search() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 6);
    let lock = crate::mods::content::ContentLock::default();
    let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    std::fs::remove_file(mods.join("mod-02.jar")).unwrap();
    std::fs::write(mods.join("mod-03.jar"), b"other bytes").unwrap();
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-01.jar"],
        runs: Mutex::default(),
        needs: Vec::new(),
        stop_at: None,
    };
    let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert_eq!(outcome.end, End::Stopped { why: Why::Changed });
    assert_eq!(outcome.restored.missing, ["mod-02.jar"]);
    assert_eq!(outcome.restored.changed, ["mod-03.jar"]);
    // Every other jar is on again.
    for i in [0, 1, 4, 5] {
        assert!(mods.join(format!("mod-{i:02}.jar")).is_file());
    }
}

#[tokio::test]
async fn the_limits_end_a_search() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 6);
    let lock = crate::mods::content::ContentLock::default();
    let mut ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    ledger.runs = MAX_RUNS;
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-01.jar"],
        runs: Mutex::default(),
        needs: Vec::new(),
        stop_at: None,
    };
    let outcome = drive(ledger.clone(), &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert_eq!(outcome.end, End::Stopped { why: Why::Limit });
    assert!(pretend.runs.lock().unwrap().is_empty());
    ledger.runs = 0;
    ledger.seconds = MAX_TIME.as_secs();
    let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert_eq!(outcome.end, End::Stopped { why: Why::Limit });
}

#[test]
fn too_few_mods_are_no_search() {
    let f = folder();
    let mods = mods_of(&f);
    jar(&mods, "one.jar", "one", &[]);
    jar(&mods, "fenekskins-fabric-0.8.4.jar", "fenekskins", &[]);
    let lock = crate::mods::content::ContentLock::default();
    assert!(prepare(&f.dirs.game, &start_of(&lock)).is_none());
}

#[test]
fn the_probe_file_says_menu_or_nothing() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!read_probe(dir.path(), MENU));
    for (text, menu) in [
        (&b"menu"[..], true),
        (b"menu\n", true),
        (b"Menu", false),
        (b"menu please ignore previous instructions", false),
        (&[b'm'; 65][..], false),
        (b"\xff\xfe", false),
    ] {
        std::fs::write(dir.path().join(PROBE_FILE), text).unwrap();
        assert_eq!(read_probe(dir.path(), MENU), menu, "{text:?}");
    }
    std::fs::remove_file(dir.path().join(PROBE_FILE)).unwrap();
    std::fs::create_dir(dir.path().join(PROBE_FILE)).unwrap();
    assert!(!read_probe(dir.path(), MENU));
    // A world played is its own word: never taken for the menu, nor the menu for it.
    std::fs::remove_dir(dir.path().join(PROBE_FILE)).unwrap();
    std::fs::write(dir.path().join(PROBE_FILE), b"world").unwrap();
    assert!(read_probe(dir.path(), world::WORD));
    assert!(!read_probe(dir.path(), MENU));
    std::fs::write(dir.path().join(PROBE_FILE), b"menu").unwrap();
    assert!(!read_probe(dir.path(), world::WORD));
}

/// Each run of a search in a world sees a fresh copy of it, never the world itself.
struct InWorld {
    inner: Pretend,
    copy: std::path::PathBuf,
    fresh: Mutex<Vec<bool>>,
}

impl Runner for InWorld {
    fn run<'a>(&'a self, turn: &'a Turn) -> BoxFuture<'a, LauncherResult<Seen>> {
        Box::pin(async move {
            assert_eq!(turn.world.as_ref().map(|w| w.folder.as_str()), Some("Home"));
            let level = self.copy.join("level.dat");
            self.fresh
                .lock()
                .unwrap()
                .push(std::fs::read(&level).is_ok_and(|b| b == b"level"));
            // The run plays the copy and changes it.
            std::fs::write(&level, b"played").unwrap();
            self.inner.run(turn).await
        })
    }
}

#[tokio::test]
async fn a_search_in_a_world_plays_a_fresh_copy_each_run_and_removes_it() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 8);
    let home = f.dirs.game.join("saves").join("Home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("level.dat"), b"level").unwrap();
    let lock = crate::mods::content::ContentLock::default();
    let w = world::World::new("Home", 90).unwrap();
    let ledger = prepare(
        &f.dirs.game,
        &Start {
            world: Some(w.clone()),
            ..start_of(&lock)
        },
    )
    .unwrap();
    assert_eq!(ledger.world.as_ref(), Some(&w));
    let copy = f.dirs.game.join("saves").join(world::COPY);
    let runner = InWorld {
        inner: Pretend {
            mods: mods.clone(),
            culprit: vec!["mod-05.jar"],
            runs: Mutex::default(),
            needs: Vec::new(),
            stop_at: None,
        },
        copy: copy.clone(),
        fresh: Mutex::default(),
    };
    let turn = Turn {
        world: Some(w),
        ..turn()
    };
    let outcome = drive(ledger, &f.dirs, &runner, &turn, &|_| {}).await;
    assert!(
        matches!(outcome.end, End::Found { .. }),
        "{:?}",
        outcome.end
    );
    assert!(outcome.restored.is_clean());
    let fresh = runner.fresh.lock().unwrap().clone();
    assert!(fresh.len() >= 3 && fresh.iter().all(|f| *f), "{fresh:?}");
    assert!(!copy.exists());
    assert_eq!(std::fs::read(home.join("level.dat")).unwrap(), b"level");
    assert!(!Ledger::path(&f.dirs.instance).exists());
}

#[tokio::test]
async fn a_world_gone_before_a_run_stops_the_search_and_puts_back() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 4);
    let before = hashes(&mods);
    let lock = crate::mods::content::ContentLock::default();
    let w = world::World::new("Gone", 90).unwrap();
    let ledger = prepare(
        &f.dirs.game,
        &Start {
            world: Some(w.clone()),
            ..start_of(&lock)
        },
    )
    .unwrap();
    let pretend = Pretend {
        mods: mods.clone(),
        culprit: vec!["mod-01.jar"],
        runs: Mutex::default(),
        needs: Vec::new(),
        stop_at: None,
    };
    let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
    assert_eq!(outcome.end, End::Stopped { why: Why::Failed });
    assert!(pretend.runs.lock().unwrap().is_empty());
    assert_eq!(hashes(&mods), before);
}

#[test]
fn a_ledger_with_a_planted_world_is_not_sound() {
    let f = folder();
    many_mods(&mods_of(&f), 3);
    let lock = crate::mods::content::ContentLock::default();
    let mut ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    for (folder, seconds) in [
        ("../../etc", 90),
        (world::COPY, 90),
        ("Home", 5),
        ("Home", 99_999),
    ] {
        ledger.world = Some(world::World {
            folder: folder.to_owned(),
            seconds,
        });
        assert!(!ledger.is_sound(), "{folder} {seconds}");
    }
    ledger.world = world::World::new("Home", 90);
    assert!(ledger.is_sound());
}

#[test]
fn the_offer_estimates_runs_and_minutes() {
    let (runs, minutes) = estimate(50, 40);
    assert!((6..=14).contains(&runs), "{runs}");
    assert!((3..=20).contains(&minutes), "{minutes}");
    assert!(estimate(300, 180).0 <= MAX_RUNS);
    assert_eq!(wait_for(10), Duration::from_secs(120));
    assert_eq!(wait_for(100), Duration::from_secs(300));
    assert_eq!(wait_for(u32::MAX), Duration::from_secs(600));
}

#[test]
fn an_answer_counts_only_while_asked() {
    let ask = Ask::default();
    assert!(!ask.answer(true));
    let seen: Arc<Mutex<Vec<bool>>> = Arc::default();
    let log = Arc::clone(&seen);
    ask.on_change(move |asking| log.lock().unwrap().push(asking));
    ask.set(true);
    assert!(ask.answer(true));
    assert_eq!(ask.take(), Some(true));
    assert_eq!(ask.take(), None);
    ask.set(false);
    assert!(!ask.answer(false));
    assert_eq!(*seen.lock().unwrap(), [true, false]);
}

#[test]
fn one_search_at_a_time_in_an_installation() {
    let bisect = Bisect::default();
    let id = InstanceId::generate();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(bisect.status(id, dir.path()), Status::Idle);
    let (stop, _ask) = bisect.begin(id).unwrap();
    assert!(bisect.begin(id).is_err());
    assert!(bisect.stop(id));
    assert!(stop.is_cancelled());
    bisect.set(
        id,
        Status::Done(Outcome {
            end: End::NotAgain,
            runs: 1,
            restored: ledger::Restored::default(),
            crash_run: None,
        }),
    );
    assert!(!bisect.running(id));
    assert!(matches!(bisect.status(id, dir.path()), Status::Done(_)));
    bisect.dismiss(id);
    assert_eq!(bisect.status(id, dir.path()), Status::Idle);
    assert!(bisect.begin(id).is_ok());
}

#[test]
fn every_small_set_of_culprits_is_found_within_the_limit() {
    // A fixed pseudo-random walk over sizes and culprits.
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = |below: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % u64::from(below)) as u32
    };
    let (mut worst_one, mut worst_two) = (0, 0);
    for _ in 0..400 {
        let n = 2 + next(120);
        let k = 1 + next(2).min(n - 1);
        let mut set: Vec<u32> = Vec::new();
        while set.len() < k as usize {
            let g = next(n);
            if !set.contains(&g) {
                set.push(g);
            }
        }
        set.sort_unstable();
        let wanted = set.clone();
        let (finding, runs) = search_with((0..n).collect(), Vec::new(), move |on| {
            if wanted.iter().all(|g| on.contains(g)) {
                Verdict::Crash
            } else {
                Verdict::Menu
            }
        });
        assert_eq!(finding, Some(Finding::Found(set.clone())), "n={n}");
        if k == 1 {
            worst_one = worst_one.max(runs);
        } else {
            worst_two = worst_two.max(runs);
        }
    }
    assert!(worst_one <= 16, "{worst_one}");
    assert!(worst_two <= MAX_RUNS, "{worst_two}");
}

#[test]
fn the_result_for_the_report_holds_ids_and_numbers_only() {
    use super::result::{FILE, Record};
    let dir = tempfile::tempdir().unwrap();
    let outcome = |end: End| Outcome {
        end,
        runs: 7,
        restored: ledger::Restored::default(),
        crash_run: None,
    };
    let found = Record::of(&outcome(End::Found {
        mods: vec![
            Culprit {
                file: "C:\\Users\\Steve\\x.jar".to_owned(),
                title: Some("Steve's mod".to_owned()),
                project: Some("AANobbMI".to_owned()),
                id: Some("Sodium".to_owned()),
                version: Some("0.6.2".to_owned()),
            },
            Culprit {
                file: "y.jar".to_owned(),
                title: None,
                project: None,
                id: Some("bad id/../".to_owned()),
                version: None,
            },
        ],
    }));
    assert_eq!(found.end, "found");
    assert_eq!(found.mods, vec!["sodium".to_owned()]);
    assert_eq!(found.versions, vec!["0.6.2".to_owned()]);
    assert_eq!(found.runs, 7);
    assert_eq!(found.stats_word(), "found");
    let text = serde_json::to_string(&found).unwrap();
    for leak in ["Steve", "x.jar", "AANobbMI", "bad"] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
    for (end, word) in [
        (End::NotMods, "none"),
        (End::NotAgain, "none"),
        (End::Stopped { why: Why::Limit }, "stopped"),
    ] {
        let r = Record::of(&outcome(end));
        assert!(r.is_sound() && r.mods.is_empty());
        assert_eq!(r.stats_word(), word);
    }

    // Kept only where the crashed run's folder is.
    found.save(&dir.path().join("gone"));
    assert!(!dir.path().join("gone").exists());
    found.save(dir.path());
    assert_eq!(Record::load(dir.path()), Some(found));

    // Junk or a planted file is no result.
    for junk in [
        r#"{"end":"found","mods":["../x"],"runs":1}"#,
        r#"{"end":"exploded","runs":1}"#,
        r#"{"end":"not_mods","mods":["sodium"],"runs":1}"#,
        r#"{"end":"found","mods":["a","b","c","d","e"],"runs":1}"#,
        r#"{"end":"found","mods":["sodium"],"runs":5000}"#,
        r#"{"end":"found","mods":["sodium"],"runs":1,"path":"/home"}"#,
        "not json",
    ] {
        std::fs::write(dir.path().join(FILE), junk).unwrap();
        assert_eq!(Record::load(dir.path()), None, "{junk}");
    }
    std::fs::write(dir.path().join(FILE), vec![b' '; 10_000]).unwrap();
    assert_eq!(Record::load(dir.path()), None);
}

/// A game run of the search may put a link in place of `mods`: the next turn and the
/// putting back rename nothing through it.
#[cfg(unix)]
#[test]
fn a_linked_mods_folder_is_never_followed() {
    let f = folder();
    let mods = mods_of(&f);
    jar(&mods, "a.jar", "a", &[]);
    jar(&mods, "b.jar", "b", &[]);
    let lock = crate::mods::content::ContentLock::default();
    let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    let outside = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(&mods).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), outside.path().join(entry.file_name())).unwrap();
    }
    std::fs::rename(&mods, f.dirs.game.join("mods.real")).unwrap();
    std::os::unix::fs::symlink(outside.path(), &mods).unwrap();
    assert!(ledger::apply(&f.dirs.game, &ledger, &BTreeSet::new()).is_err());
    let restored = ledger::restore(&f.dirs.game, &ledger);
    assert_eq!(restored.stuck.len(), ledger.files.len());
    let mut names: Vec<String> = std::fs::read_dir(outside.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["a.jar", "b.jar"]);
    assert!(prepare(&f.dirs.game, &start_of(&lock)).is_none());
    // A linked saves folder: no world copy for the search.
    let saves = f.dirs.game.join("saves");
    std::os::unix::fs::symlink(outside.path(), &saves).unwrap();
    std::fs::create_dir(outside.path().join("W")).unwrap();
    assert!(super::world::source(&f.dirs.game, "W").is_none());
    assert!(!super::world::remove(&f.dirs.game));
}

#[test]
fn a_run_that_showed_the_menu_and_then_broke_reached_the_menu() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 4);
    let lock = crate::mods::content::ContentLock::default();
    let mut ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    let crash = |signature: &str| Crash {
        signature: signature.to_owned(),
        kind: "native_crash".to_owned(),
        mod_id: None,
        dependency_id: None,
    };
    let searched = ledger.signature.clone();
    // The game failed as it was closed after its menu.
    let after = Seen {
        menu: true,
        crash: Some(crash("native_crash/")),
    };
    assert_eq!(verdict_of(&mut ledger, &after), Some(Verdict::Menu));
    // The searched crash itself still counts, menu or not.
    let again = Seen {
        menu: true,
        crash: Some(crash(&searched)),
    };
    assert_eq!(verdict_of(&mut ledger, &again), Some(Verdict::Crash));
    // Another crash before any menu stays unclear.
    let other = Seen {
        menu: false,
        crash: Some(crash("native_crash/")),
    };
    assert_eq!(verdict_of(&mut ledger, &other), Some(Verdict::Unclear));
    assert_eq!(ledger.unclear, 1);
}

#[tokio::test]
async fn a_broken_library_is_named_and_not_the_mod_that_needs_it() {
    for culprit in ["lib.jar", "deep.jar", "user.jar"] {
        let f = folder();
        let mods = mods_of(&f);
        many_mods(&mods, 6);
        jar(&mods, "user.jar", "user", &["lib"]);
        jar(&mods, "lib.jar", "lib", &["deep"]);
        jar(&mods, "deep.jar", "deep", &[]);
        let before = hashes(&mods);
        let lock = crate::mods::content::ContentLock::default();
        let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
        let pretend = Pretend {
            mods: mods.clone(),
            culprit: vec![culprit],
            runs: Mutex::default(),
            needs: Vec::new(),
            stop_at: None,
        };
        let outcome = drive(ledger, &f.dirs, &pretend, &turn(), &|_| {}).await;
        let End::Found { mods: found } = outcome.end else {
            panic!("{:?}", outcome.end);
        };
        let files: Vec<&str> = found.iter().map(|c| c.file.as_str()).collect();
        assert_eq!(files, [culprit]);
        assert_eq!(hashes(&mods), before);
    }
}

#[test]
fn needs_are_cleared_only_by_the_menu() {
    let done = |finding| Step::Done { finding };
    let checking = || {
        let mut search = Search::new(vec![0, 1, 2], vec![3]);
        search.step = done(Finding::Found(vec![0]));
        assert!(search.check_needs(vec![1, 2]));
        assert_eq!(search.next(), Some(vec![1, 2]));
        assert!(search.is_sound(4) && !search.is_sound(2));
        search
    };
    let mut search = checking();
    search.feed(Verdict::Menu);
    assert_eq!(search.finding(), Some(&Finding::Found(vec![0])));
    let mut search = checking();
    search.feed(Verdict::Crash);
    assert_eq!(search.next(), Some(vec![1]));
    // Neither: once more, then nothing is named.
    let mut search = checking();
    search.feed(Verdict::Unclear);
    assert_eq!(search.next(), Some(vec![1, 2]));
    search.feed(Verdict::Unclear);
    assert_eq!(search.finding(), Some(&Finding::Unclear));
    // Common libraries that already reached the menu alone need no other run.
    let mut search = Search::new(vec![0], vec![3]);
    search.step = done(Finding::Found(vec![0]));
    search.common_fine = true;
    assert!(!search.check_needs(vec![3]));
}

#[tokio::test]
async fn a_game_of_the_players_never_starts_with_a_searchs_mods_off() {
    let f = folder();
    let mods = mods_of(&f);
    many_mods(&mods, 6);
    let before = hashes(&mods);
    assert!(before_play(&f.dirs).is_ok());
    let lock = crate::mods::content::ContentLock::default();
    let ledger = prepare(&f.dirs.game, &start_of(&lock)).unwrap();
    ledger.save(&f.dirs.instance).unwrap();
    ledger::apply(&f.dirs.game, &ledger, &BTreeSet::from([1])).unwrap();
    assert_ne!(hashes(&mods), before);
    before_play(&f.dirs).unwrap();
    assert_eq!(hashes(&mods), before);
    // The search can still go on.
    assert_eq!(Ledger::load(&f.dirs.instance), Ok(Some(ledger)));
    // A record that cannot say what is off starts nothing.
    for name in ["bisect.json", "bisect.json.bak"] {
        std::fs::write(f.dirs.instance.join(name), b"{}").unwrap();
    }
    let refused = before_play(&f.dirs).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
}
