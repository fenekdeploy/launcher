//! Moving an installation to the phone: both sides over loopback
//! through real iroh connections, and junk from either side.

use std::collections::HashSet;
use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use iroh::{Endpoint, SecretKey};
use uuid::Uuid;

use super::give::{self, Ask, Given, Rules};
use super::link::{Link, fresh_secret};
use super::manifest::{self, Blob, FileEntry, Manifest, Offer, Source};
use super::take::{self, Problem};
use super::wire::{self, Answer, Hello, MAX_ANSWER, MAX_SMALL, Refusal, Sending};
use super::{ALPN, PROTOCOL_VERSION};
use crate::download::CancelToken;
use crate::loader::{LoaderChoice, LoaderKind};
use crate::state::dto::{CreateInstancePayload, MutationRequest};
use crate::state::{AppState, NoopSink};
use crate::storage::paths::{DataRoot, InstanceId};
use crate::tunnel::endpoint::{Reach, bind_for};
use crate::validation::MemoryPolicy;

pub(super) fn state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(
        DataRoot::new(dir.path().to_path_buf()),
        "test",
        MemoryPolicy::from_physical_bytes(16 << 30),
        Box::new(NoopSink),
    );
    (dir, state)
}

pub(super) fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

pub(super) fn fabric() -> LoaderChoice {
    LoaderChoice {
        kind: LoaderKind::Fabric,
        version: "0.16.14".into(),
    }
}

/// A computer's installation: mods, a config, two worlds, what stays.
pub(super) fn computer() -> (tempfile::TempDir, AppState, InstanceId) {
    let (dir, state) = state();
    let id = state
        .create_instance(MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: CreateInstancePayload {
                liteloader: false,
                display_name: "Große Sammlung".into(),
                version_id: "1.21.4".into(),
                loader: Some(fabric()),
            },
        })
        .unwrap()
        .id;
    let root = state.data_root().unwrap();
    let game = root.game_dir(id);
    write(&game.join("mods/sodium.jar"), b"sodium jar");
    write(&game.join("mods/Zoom.LITEMOD"), b"zoom litemod");
    write(&game.join("mods/mine.jar"), &vec![7u8; 700_000]);
    // The same bytes twice: one file in the store, two in the game folder.
    write(&game.join("mods/copy-of-mine.jar"), &vec![7u8; 700_000]);
    write(&game.join("config/sodium.json"), b"{\"fps\":60}");
    write(&game.join("servers.dat"), b"servers");
    write(&game.join("saves/Home/level.dat"), b"level");
    write(
        &game.join("saves/Home/region/r.0.0.mca"),
        &vec![1u8; 300_000],
    );
    write(&game.join("saves/Home/session.lock"), b"lock");
    write(&game.join("saves/Other/level.dat"), b"other level");
    write(&game.join("options.txt"), b"renderDistance:32");
    write(&game.join("logs/latest.log"), b"log");
    write(&game.join("screenshots/a.png"), b"png");
    write(&game.join("mods/.incoming-x"), b"half");
    write(
        &game.join("mods/fenekskins-fabric-1.21.4-0.8.7.jar"),
        b"our skins mod",
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", game.join("config/link.json")).unwrap();
    (dir, state, id)
}

pub(super) fn offer_of(state: &AppState, id: InstanceId) -> Offer {
    let root = state.data_root().unwrap();
    let instance = state.instance(id).unwrap();
    manifest::offer(
        &Source {
            name: &instance.display_name,
            computer: Some("DESKTOP-\u{202e}AI"),
            game: &instance.version_id,
            loader: instance.loader.as_ref(),
            dir: &root.instance_dir(id),
        },
        &CancelToken::new(),
    )
    .unwrap()
}

/// The offer of `id` as it comes, refused or not.
fn try_offer(state: &AppState, id: InstanceId) -> crate::error::LauncherResult<Offer> {
    let root = state.data_root().unwrap();
    let instance = state.instance(id).unwrap();
    manifest::offer(
        &Source {
            name: &instance.display_name,
            computer: None,
            game: &instance.version_id,
            loader: instance.loader.as_ref(),
            dir: &root.instance_dir(id),
        },
        &CancelToken::new(),
    )
}

#[test]
fn folders_that_never_move_do_not_count_as_files() {
    let (_dir, state, id) = computer();
    let root = state.data_root().unwrap();
    let game = root.game_dir(id);
    let dir = root.instance_dir(id);
    let source = Source {
        name: "Pack",
        computer: None,
        game: "1.21.4",
        loader: None,
        dir: &dir,
    };
    let offer = |most| manifest::offer_in(&source, None, most, &CancelToken::new());
    let most = 100;
    let before = offer(most).unwrap().manifest.files;
    for n in 0..=most {
        write(&game.join(format!("screenshots/{n}.png")), b"x");
        write(&game.join(format!("bluemap/web/{n}/tile.json")), b"x");
        write(&game.join(format!("hs_err_pid{n}.log")), b"x");
    }
    assert_eq!(offer(most).unwrap().manifest.files, before);
    // The folders that move still count.
    for n in 0..=most {
        write(&game.join(format!("config/many/{n}.unknown")), b"x");
    }
    assert!(offer(most).is_err());
}

#[test]
fn a_huge_sparse_file_is_refused_without_reading_it() {
    let (_dir, state, id) = computer();
    let file = fs::File::create(
        state
            .data_root()
            .unwrap()
            .game_dir(id)
            .join("mods/huge.jar"),
    )
    .unwrap();
    file.set_len(manifest::MAX_TOTAL + 1).unwrap();
    let started = std::time::Instant::now();
    let refused = try_offer(&state, id).err().expect("refused");
    assert!(refused.message.contains("too big"), "{}", refused.message);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn files_that_together_pass_the_bound_are_refused_without_reading_the_last() {
    let (_dir, state, id) = computer();
    let game = state.data_root().unwrap().game_dir(id);
    // What the folder holds already, then one file that alone fits but not with them,
    // in the folder walked last.
    let before = try_offer(&state, id).unwrap();
    let used: u64 = before.manifest.files.iter().map(|f| f.size).sum();
    assert!(used > 0);
    fs::File::create(game.join("config/zz-big.json"))
        .unwrap()
        .set_len(manifest::MAX_TOTAL - used + 1)
        .unwrap();
    let started = std::time::Instant::now();
    let refused = try_offer(&state, id).err().expect("refused");
    assert!(refused.message.contains("too big"), "{}", refused.message);
    assert!(started.elapsed() < Duration::from_secs(10));
}

async fn endpoint(accept: bool) -> Endpoint {
    bind_for(
        Reach::Loopback,
        accept.then_some(ALPN),
        SecretKey::generate(),
    )
    .await
    .unwrap()
}

fn link_to(endpoint: &Endpoint, secret: [u8; 16]) -> Link {
    Link {
        key: endpoint.id(),
        addrs: endpoint
            .addr()
            .ip_addrs()
            .copied()
            .collect::<Vec<SocketAddr>>(),
        secret,
    }
}

fn yes() -> Ask {
    Arc::new(|_| Box::pin(async { true }))
}

pub(super) fn quiet<T>() -> Arc<dyn Fn(T) + Send + Sync> {
    Arc::new(|_| {})
}

fn short() -> Rules {
    Rules {
        wait: Duration::from_secs(20),
        ask: Duration::from_secs(5),
        comeback: Duration::from_secs(20),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_installation_moves_to_the_phone_with_the_chosen_world_only() {
    let (_pc_dir, pc, id) = computer();
    let offer = offer_of(&pc, id);
    let paths: Vec<&str> = offer
        .manifest
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert!(paths.contains(&"mods/mine.jar") && paths.contains(&"saves/Home/level.dat"));
    for stays in [
        "options.txt",
        "logs/latest.log",
        "screenshots/a.png",
        "saves/Home/session.lock",
        "mods/.incoming-x",
        "config/link.json",
    ] {
        assert!(!paths.contains(&stays), "{stays}");
    }
    assert!(!paths.iter().any(|p| p.contains("fenekskins")), "{paths:?}");
    assert_eq!(offer.manifest.loader, Some(fabric()));

    let (pc_end, phone_end) = (endpoint(true).await, endpoint(false).await);
    let secret = fresh_secret();
    let link = link_to(&pc_end, secret);
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let ask: Ask = {
        let asked = Arc::clone(&asked);
        Arc::new(move |phone| {
            asked.lock().unwrap().push(phone);
            Box::pin(async { true })
        })
    };
    let bars = Arc::new(std::sync::Mutex::new(Vec::new()));
    let tell: give::Tell = {
        let bars = Arc::clone(&bars);
        Arc::new(move |g| bars.lock().unwrap().push(g))
    };
    let giving = tokio::spawn({
        let offer = Arc::new(offer);
        async move {
            let given = give::serve(
                &pc_end,
                secret,
                offer,
                ask,
                tell,
                CancelToken::new(),
                short(),
            )
            .await;
            pc_end.close().await;
            given
        }
    });

    let (_phone_dir, phone) = state();
    let root = phone.data_root().unwrap();
    let store = root.path().join(take::STORE);
    let session = take::connect(&phone_end, &link, None, "Poco\u{202e} X8\nPro")
        .await
        .unwrap();
    let worlds: Vec<String> = session
        .manifest
        .worlds()
        .into_iter()
        .map(|w| w.folder)
        .collect();
    assert_eq!(worlds, ["Home", "Other"]);
    assert_eq!(session.manifest.name, "Große Sammlung");
    assert_eq!(session.manifest.computer.as_deref(), Some("DESKTOP-AI"));
    let chosen = vec!["Home".to_owned()];
    let started = std::time::Instant::now();
    let manifest = take::fetch(session, &chosen, &store, &CancelToken::new(), quiet(), None)
        .await
        .unwrap();
    assert_eq!(giving.await.unwrap(), Given::Done);
    // Both sides hang up once "done" is heard: no wait of 5 s at the end.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(asked.lock().unwrap().as_slice(), ["Poco X8 Pro"], "cleaned");
    let last = *bars.lock().unwrap().last().unwrap();
    assert_eq!(last.bytes, last.total_bytes);
    assert!(last.total_bytes > 1_000_000);

    let staging = root.instances_dir().join(".taking-test");
    let harmful: HashSet<String> = {
        use sha1::Digest as _;
        HashSet::from([
            hex::encode(sha1::Sha1::digest(b"sodium jar")),
            hex::encode(sha1::Sha1::digest(b"zoom litemod")),
        ])
    };
    take::assemble(&manifest, &chosen, &store, &staging, &harmful).unwrap();
    let summary = phone
        .add_taken(
            &manifest.name,
            &manifest.game,
            manifest.loader.clone(),
            manifest.mods(),
            &staging,
        )
        .unwrap();
    assert!(!staging.exists(), "one rename");
    let game = root.game_dir(summary.id);
    assert_eq!(
        fs::read(game.join("config/sodium.json")).unwrap(),
        b"{\"fps\":60}"
    );
    assert_eq!(fs::read(game.join("mods/mine.jar")).unwrap().len(), 700_000);
    assert_eq!(
        fs::read(game.join("mods/copy-of-mine.jar")).unwrap().len(),
        700_000
    );
    assert!(game.join("saves/Home/region/r.0.0.mca").is_file());
    assert!(game.join("servers.dat").is_file());
    assert!(
        game.join("mods/sodium.jar.disabled").is_file(),
        "harmful goes in off"
    );
    assert!(!game.join("mods/sodium.jar").exists());
    // In any letter case, and LiteLoader's mods too.
    assert!(game.join("mods/Zoom.LITEMOD.disabled").is_file());
    assert!(!game.join("saves/Other").exists(), "not ticked");
    assert!(!game.join("options.txt").exists());
    let taken = phone.instance(summary.id).unwrap();
    assert_eq!(taken.version_id, "1.21.4");
    assert_eq!(taken.loader, Some(fabric()));
    phone_end.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_secret_is_refused_and_the_third_closes_the_code() {
    let (_pc_dir, pc, id) = computer();
    let offer = Arc::new(offer_of(&pc, id));
    let pc_end = endpoint(true).await;
    let secret = fresh_secret();
    let mut wrong = link_to(&pc_end, fresh_secret());
    let asked: Ask = Arc::new(|_| panic!("never asked for a wrong secret"));
    let giving = tokio::spawn({
        let wrong = wrong.clone();
        async move {
            let _ = wrong;
            let given = give::serve(
                &pc_end,
                secret,
                offer,
                asked,
                quiet(),
                CancelToken::new(),
                short(),
            )
            .await;
            pc_end.close().await;
            given
        }
    });
    for _ in 0..3 {
        let phone_end = endpoint(false).await;
        let got = take::connect(&phone_end, &wrong, None, "Phone").await;
        assert_eq!(got.err(), Some(Problem::Refused(Refusal::Secret)));
        phone_end.close().await;
    }
    assert_eq!(giving.await.unwrap(), Given::WrongSecrets);
    // The code is gone: the right secret no longer reaches anything.
    wrong.secret = secret;
    let phone_end = endpoint(false).await;
    assert_eq!(
        take::connect(&phone_end, &wrong, None, "Phone").await.err(),
        Some(Problem::NoNetwork)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_on_the_computer_gives_nothing() {
    let (_pc_dir, pc, id) = computer();
    let offer = Arc::new(offer_of(&pc, id));
    let (pc_end, phone_end) = (endpoint(true).await, endpoint(false).await);
    let secret = fresh_secret();
    let link = link_to(&pc_end, secret);
    let no: Ask = Arc::new(|_| Box::pin(async { false }));
    let giving = tokio::spawn(async move {
        give::serve(
            &pc_end,
            secret,
            offer,
            no,
            quiet(),
            CancelToken::new(),
            short(),
        )
        .await
    });
    assert_eq!(
        take::connect(&phone_end, &link, None, "Phone").await.err(),
        Some(Problem::Refused(Refusal::Declined))
    );
    assert_eq!(giving.await.unwrap(), Given::Declined);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_nobody_scans_runs_out() {
    let (_pc_dir, pc, id) = computer();
    let offer = Arc::new(offer_of(&pc, id));
    let pc_end = endpoint(true).await;
    let rules = Rules {
        wait: Duration::from_millis(300),
        ask: Duration::from_secs(1),
        comeback: Duration::from_secs(1),
    };
    let given = give::serve(
        &pc_end,
        fresh_secret(),
        offer,
        yes(),
        quiet(),
        CancelToken::new(),
        rules,
    )
    .await;
    assert_eq!(given, Given::Expired);
}

/// Gives the computer's installation to a phone whose store holds `before`.
async fn take_with_store(offer: Offer, store: &Path) -> (Result<Manifest, Problem>, Given) {
    let (pc_end, phone_end) = (endpoint(true).await, endpoint(false).await);
    let secret = fresh_secret();
    let link = link_to(&pc_end, secret);
    let offer = Arc::new(offer);
    let giving = tokio::spawn(async move {
        let given = give::serve(
            &pc_end,
            secret,
            offer,
            yes(),
            quiet(),
            CancelToken::new(),
            short(),
        )
        .await;
        pc_end.close().await;
        given
    });
    let session = take::connect(&phone_end, &link, None, "Phone")
        .await
        .unwrap();
    let worlds = vec!["Home".to_owned()];
    let taken = take::fetch(session, &worlds, store, &CancelToken::new(), quiet(), None).await;
    phone_end.close().await;
    (taken, giving.await.unwrap())
}

fn entry<'a>(offer: &'a Offer, path: &str) -> &'a FileEntry {
    offer
        .manifest
        .files
        .iter()
        .find(|f| f.path == path)
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_stopped_half_way_resumes_and_a_wrong_part_is_never_kept() {
    let (_pc_dir, pc, id) = computer();
    let offer = offer_of(&pc, id);
    let jar = entry(&offer, "mods/mine.jar").clone();
    let world = entry(&offer, "saves/Home/region/r.0.0.mca").clone();
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    // Half of the jar came last time; the world's part holds wrong bytes.
    write(
        &store.join(format!("{}.part", jar.sha256)),
        &vec![7u8; 350_000],
    );
    write(
        &store.join(format!("{}.part", world.sha256)),
        &vec![9u8; 1000],
    );
    let (taken, given) = take_with_store(offer, &store).await;
    assert_eq!(taken.err(), Some(Problem::BadFile));
    assert_ne!(given, Given::Done);
    assert!(!store.join(&world.sha256).exists());
    assert!(
        !store.join(format!("{}.part", world.sha256)).exists(),
        "wrong part removed"
    );

    // The next scan finishes it, the right files not coming again.
    let offer = offer_of(&pc, id);
    let (taken, given) = take_with_store(offer, &store).await;
    taken.unwrap();
    assert_eq!(given, Given::Done);
    assert_eq!(
        fs::read(store.join(&jar.sha256)).unwrap(),
        vec![7u8; 700_000]
    );
    assert!(store.join(&world.sha256).is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_changed_after_it_was_summed_is_not_sent() {
    let (_pc_dir, pc, id) = computer();
    let offer = offer_of(&pc, id);
    let root = pc.data_root().unwrap();
    write(&root.game_dir(id).join("mods/mine.jar"), b"changed since");
    let dir = tempfile::tempdir().unwrap();
    let (taken, _) = take_with_store(offer, &dir.path().join("store")).await;
    assert_eq!(taken.err(), Some(Problem::BadFile));
}

/// A file swapped for a link or a pipe after it was summed is not sent, and the
/// computer answers at once rather than waiting on the pipe.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_file_swapped_for_a_link_or_a_pipe_after_it_was_summed_is_not_sent() {
    for pipe in [false, true] {
        let (_pc_dir, pc, id) = computer();
        let offer = offer_of(&pc, id);
        let root = pc.data_root().unwrap();
        let jar = root.game_dir(id).join("mods/mine.jar");
        let elsewhere = root.path().join("elsewhere.jar");
        std::fs::copy(&jar, &elsewhere).unwrap();
        std::fs::remove_file(&jar).unwrap();
        if pipe {
            crate::test_script::fifo(&jar);
        } else {
            std::os::unix::fs::symlink(&elsewhere, &jar).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let taken = tokio::time::timeout(
            Duration::from_secs(30),
            take_with_store(offer, &dir.path().join("store")),
        )
        .await
        .expect("the computer waited on the file");
        assert!(taken.0.is_err(), "pipe: {pipe}");
    }
}

/// A computer that is not ours: answers with `manifest` and serves every file
/// with `body`, whatever it was asked.
async fn hostile(manifest: serde_json::Value, body: Vec<u8>, size: u64) -> (Endpoint, Link) {
    let pc_end = endpoint(true).await;
    let secret = fresh_secret();
    let link = link_to(&pc_end, secret);
    let end = pc_end.clone();
    tokio::spawn(async move {
        let connection = end.accept().await.unwrap().await.unwrap();
        let (mut send, mut recv) = connection.accept_bi().await.unwrap();
        let _: Hello = wire::read_frame(&mut recv, MAX_SMALL).await.unwrap();
        let answer = serde_json::json!({"accepted": true, "manifest": manifest});
        wire::write_frame(&mut send, &answer, MAX_ANSWER)
            .await
            .unwrap();
        while let Ok((mut s, mut r)) = connection.accept_bi().await {
            let body = body.clone();
            tokio::spawn(async move {
                let _: Result<wire::Get, _> = wire::read_frame(&mut r, MAX_SMALL).await;
                let sending = Sending { found: true, size };
                wire::write_frame(&mut s, &sending, MAX_SMALL)
                    .await
                    .unwrap();
                let _ = s.write_all(&body).await;
                let _ = s.finish();
            });
        }
    });
    (pc_end, link)
}

fn list(files: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"name": "Pack", "game": "1.21.4", "files": files})
}

fn sum(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(bytes))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_longer_than_promised_or_of_another_sum_is_refused() {
    for (body, promised) in [
        (b"0123456789".to_vec(), b"01234".to_vec()),
        (b"abcde".to_vec(), b"01234".to_vec()),
    ] {
        let files = serde_json::json!([{
            "path": "mods/a.jar", "size": promised.len(), "sha256": sum(&promised)
        }]);
        let (_pc, link) = hostile(list(files), body, promised.len() as u64).await;
        let phone_end = endpoint(false).await;
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("store");
        let session = take::connect(&phone_end, &link, None, "Phone")
            .await
            .unwrap();
        let taken = take::fetch(session, &[], &store, &CancelToken::new(), quiet(), None).await;
        assert_eq!(taken.err(), Some(Problem::BadFile));
        assert_eq!(fs::read_dir(&store).unwrap().count(), 0, "nothing kept");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hostile_list_is_refused_before_anything_comes() {
    let good = sum(b"x");
    let file = |path: &str| serde_json::json!({"path": path, "size": 1, "sha256": good});
    let lists = [
        list(serde_json::json!([file("../evil.jar")])),
        list(serde_json::json!([file("/etc/passwd")])),
        list(serde_json::json!([file("mods\\..\\x.jar")])),
        list(serde_json::json!([file("config/run.exe")])),
        list(serde_json::json!([file("config/x.jar")])),
        list(serde_json::json!([file("options.txt")])),
        list(serde_json::json!([file("saves/W/session.lock")])),
        list(serde_json::json!([file("logs/latest.log")])),
        list(serde_json::json!([file("mods/A.jar"), file("mods/a.jar")])),
        list(serde_json::json!([
            file("config/x"),
            file("config/x/y.json")
        ])),
        list(serde_json::json!([{"path": "mods/a.jar", "size": 1, "sha256": "zz"}])),
        list(
            serde_json::json!([{"path": "mods/a.jar", "size": 40_000_000_000u64, "sha256": good}]),
        ),
        serde_json::json!({"name": "\u{202e}\n", "game": "1.21.4", "files": []}),
        serde_json::json!({"name": "P", "game": "1.21.4/../x", "files": []}),
        serde_json::json!({"name": "P", "game": "1.21.4", "files": [], "extra": 1}),
        serde_json::json!({"name": "P", "game": "1.21.4", "files": [],
            "icon": {"size": 50_000_000, "sha256": good}}),
    ];
    for manifest in lists {
        let (_pc, link) = hostile(manifest.clone(), Vec::new(), 1).await;
        let phone_end = endpoint(false).await;
        let got = take::connect(&phone_end, &link, None, "Phone").await;
        assert_eq!(got.err(), Some(Problem::BadList), "{manifest}");
    }
    // Too many files.
    let many: Vec<_> = (0..=manifest::MAX_FILES)
        .map(|n| file(&format!("config/{n}.json")))
        .collect();
    let (_pc, link) = hostile(list(serde_json::Value::Array(many)), Vec::new(), 1).await;
    let phone_end = endpoint(false).await;
    assert_eq!(
        take::connect(&phone_end, &link, None, "Phone").await.err(),
        Some(Problem::BadList)
    );
}

#[test]
fn a_bidi_mark_or_a_line_break_never_reaches_the_screen() {
    assert_eq!(
        wire::clean_name("Poco\u{202e} X8\u{2066}\nPro\u{200b}", 64).as_deref(),
        Some("Poco X8 Pro")
    );
    assert_eq!(wire::clean_name("\u{202e}\n ", 64), None);
    // The right-to-left letter mark turns text around as well.
    assert_eq!(
        wire::clean_name("\u{061c}Pixel\u{061c} 9", 64).as_deref(),
        Some("Pixel 9")
    );
    assert_eq!(
        wire::clean_name(&"é".repeat(100), 64)
            .unwrap()
            .chars()
            .count(),
        64
    );
    let checked = Manifest {
        name: "A\u{202e}B".into(),
        computer: None,
        game: "1.21.4".into(),
        loader: None,
        icon: None,
        lock: Some(Blob {
            size: 10,
            sha256: sum(b"x"),
        }),
        files: vec![],
        last_world: Some("Gone".into()),
    }
    .check()
    .unwrap();
    assert_eq!(checked.name, "AB");
    assert_eq!(checked.last_world, None, "not a world of the list");
}

#[test]
fn a_link_round_trips_and_junk_links_are_refused() {
    let key = SecretKey::generate().public();
    let secret = fresh_secret();
    let link = Link {
        key,
        addrs: vec![
            "192.168.1.20:41234".parse().unwrap(),
            "[fd12::5]:41234".parse().unwrap(),
            "10.0.0.3:41234".parse().unwrap(),
            // Never put into a code.
            "8.8.8.8:41234".parse().unwrap(),
            "127.0.0.1:41234".parse().unwrap(),
        ],
        secret,
    };
    let text = link.text();
    assert!(text.starts_with("https://fenek.to/take#"));
    assert!(text.len() <= 256);
    assert!(crate::auth::qr::encode(&text).is_some());
    let back = Link::parse(&text).unwrap();
    assert_eq!(back.key, key);
    assert_eq!(back.secret, secret);
    assert_eq!(back.addrs.len(), 3);
    assert!(!format!("{back:?}").contains(&super::link::secret_text(&secret)));

    // Many addresses: only what fits the code.
    let many = Link {
        addrs: (1..=20)
            .map(|n| {
                format!("[fd00:1234:5678:9abc:def0:1234:5678:{n:x}]:65000")
                    .parse()
                    .unwrap()
            })
            .collect(),
        ..link.clone()
    };
    let text = many.text();
    assert!(text.len() <= 256, "{}", text.len());
    assert!(Link::parse(&text).is_some());

    let k = text
        .split_once('#')
        .unwrap()
        .1
        .split_once('.')
        .unwrap()
        .0
        .to_owned();
    let s = super::link::secret_text(&secret);
    for junk in [
        String::new(),
        format!("http://fenek.to/take#{k}.192.168.1.2:1.{s}"),
        format!("https://evil.example/take#{k}.192.168.1.2:1.{s}"),
        format!("https://fenek.to/take#{k}.8.8.8.8:443.{s}"),
        format!("https://fenek.to/take#{k}.127.0.0.1:443.{s}"),
        format!("https://fenek.to/take#{k}.[2001:db8::1]:443.{s}"),
        format!("https://fenek.to/take#{k}.192.168.1.2:0.{s}"),
        format!("https://fenek.to/take#{k}.192.168.1.2:1,192.168.1.2:1.{s}"),
        format!("https://fenek.to/take#{k}.192.168.1.2:1.{s}A"),
        format!("https://fenek.to/take#{k}.192.168.1.2:1"),
        format!("https://fenek.to/take#AAAA.192.168.1.2:1.{s}"),
        format!(
            "https://fenek.to/take#{k}.192.168.1.2:1.{s}{}",
            "x".repeat(300)
        ),
        format!(
            "https://fenek.to/take#{k}.{}.{s}",
            (1..=9)
                .map(|n| format!("10.0.0.{n}:1"))
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!("https://fenek.to/take#{k}.192.168.1.2:1\u{202e}.{s}"),
    ] {
        assert!(Link::parse(&junk).is_none(), "{junk}");
    }
    assert!(super::link::home_network("172.31.0.1".parse().unwrap()));
    assert!(!super::link::home_network("172.32.0.1".parse().unwrap()));
    assert!(!super::link::home_network("fe80::1".parse().unwrap()));
}

#[tokio::test]
async fn hostile_frames_are_refused() {
    async fn parse<T: for<'de> serde::Deserialize<'de>>(json: &str) -> Result<T, wire::FrameError> {
        let mut frame = (json.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(json.as_bytes());
        wire::read_frame(&mut frame.as_slice(), MAX_SMALL).await
    }
    let hello =
        format!("{{\"protocolVersion\":{PROTOCOL_VERSION},\"secret\":\"s\",\"phone\":\"p\"}}");
    assert!(parse::<Hello>(&hello).await.is_ok());
    let extra = hello.replace('{', "{\"path\":\"/etc\",");
    assert_eq!(
        parse::<Hello>(&extra).await.err(),
        Some(wire::FrameError::Json)
    );
    let twice = hello.replace('{', "{\"phone\":\"q\",");
    assert_eq!(
        parse::<Hello>(&twice).await.err(),
        Some(wire::FrameError::Json)
    );
    let mut huge = (u32::MAX).to_be_bytes().to_vec();
    huge.push(b'{');
    assert_eq!(
        wire::read_frame::<Hello>(&mut huge.as_slice(), MAX_SMALL)
            .await
            .err(),
        Some(wire::FrameError::Length)
    );
    let answer: Answer = parse("{\"accepted\":false,\"refusal\":\"secret\"}")
        .await
        .unwrap();
    assert_eq!(answer.refusal, Some(Refusal::Secret));
    assert!(
        parse::<Answer>("{\"accepted\":true,\"refusal\":\"nope\"}")
            .await
            .is_err()
    );
    // The phone's words after the list.
    let taking: wire::Control = parse("{\"bytes\":5,\"files\":1}").await.unwrap();
    assert!(matches!(taking, wire::Control::Taking(_)));
    assert!(
        parse::<wire::Control>("{\"bytes\":5,\"files\":1,\"x\":1}")
            .await
            .is_err()
    );
}

#[test]
fn a_take_nobody_came_back_for_leaves_the_store_after_a_week() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join(take::STORE);
    write(&store.join("old"), b"old");
    write(&store.join("old.part"), b"old part");
    write(&store.join("new.part"), b"new part");
    fs::create_dir_all(store.join("folder")).unwrap();
    let week_ago = std::time::SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60);
    for name in ["old", "old.part"] {
        fs::File::options()
            .write(true)
            .open(store.join(name))
            .unwrap()
            .set_modified(week_ago)
            .unwrap();
    }
    take::prune(&store, take::STORE_KEEP);
    assert!(!store.join("old").exists());
    assert!(!store.join("old.part").exists());
    assert!(store.join("new.part").is_file());
    assert!(store.join("folder").is_dir());
    // No store yet: nothing to do.
    take::prune(&dir.path().join("missing"), take::STORE_KEEP);
}

/// Gives `offer` once and says what the computer's bar showed last.
fn give_once(
    pc_end: Endpoint,
    secret: [u8; 16],
    offer: Offer,
) -> tokio::task::JoinHandle<(Given, Option<give::Giving>)> {
    let bars = Arc::new(std::sync::Mutex::new(Vec::new()));
    let tell: give::Tell = {
        let bars = Arc::clone(&bars);
        Arc::new(move |g| bars.lock().unwrap().push(g))
    };
    tokio::spawn(async move {
        let given = give::serve(
            &pc_end,
            secret,
            Arc::new(offer),
            Arc::new(|_| Box::pin(async { true })),
            tell,
            CancelToken::new(),
            short(),
        )
        .await;
        pc_end.close().await;
        let last = bars.lock().unwrap().last().copied();
        (given, last)
    })
}

/// Stage 5: what the catalog serves comes from it, and what it does not
/// bring comes from the computer after all.
#[tokio::test(flavor = "multi_thread")]
async fn catalog_files_come_from_the_catalog_and_the_rest_from_the_computer() {
    use std::sync::atomic::Ordering;
    let (_pc_dir, pc, id) = computer();
    let offer = offer_of(&pc, id);
    let jar = offer
        .manifest
        .files
        .iter()
        .find(|f| f.path == "mods/mine.jar")
        .cloned()
        .unwrap();
    let jar_bytes = fs::read(pc.data_root().unwrap().game_dir(id).join("mods/mine.jar")).unwrap();

    for brings in [true, false] {
        let (pc_end, phone_end) = (endpoint(true).await, endpoint(false).await);
        let secret = fresh_secret();
        let link = link_to(&pc_end, secret);
        let giving = give_once(pc_end, secret, offer_of(&pc, id));
        let (_phone_dir, phone) = state();
        let store = phone.data_root().unwrap().path().join(take::STORE);
        let session = take::connect(&phone_end, &link, None, "Poco")
            .await
            .unwrap();
        let total: u64 = take::wanted(&session.manifest, &[]).values().sum();
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let elsewhere = take::Elsewhere {
            sums: [(jar.sha256.clone(), jar.size)].into(),
            run: Box::new({
                let (store, sha, bytes, ran) = (
                    store.clone(),
                    jar.sha256.clone(),
                    jar_bytes.clone(),
                    Arc::clone(&ran),
                );
                move |have| {
                    Box::pin(async move {
                        ran.store(true, Ordering::Relaxed);
                        if brings {
                            fs::write(store.join(&sha), &bytes).unwrap();
                            have.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                        }
                    })
                }
            }),
        };
        let manifest = take::fetch(
            session,
            &[],
            &store,
            &CancelToken::new(),
            quiet(),
            Some(elsewhere),
        )
        .await
        .unwrap();
        assert!(ran.load(Ordering::Relaxed));
        let (given, last) = giving.await.unwrap();
        assert_eq!(given, Given::Done);
        let last = last.unwrap();
        // The computer's bar counts only what it was asked for.
        let asked = if brings { total - jar.size } else { total };
        assert_eq!(last.total_bytes, asked, "brings {brings}");
        assert_eq!(fs::read(store.join(&jar.sha256)).unwrap(), jar_bytes);
        let staging = phone
            .data_root()
            .unwrap()
            .instances_dir()
            .join(".taking-test");
        take::assemble(&manifest, &[], &store, &staging, &HashSet::new()).unwrap();
        assert_eq!(
            fs::read(staging.join("game/mods/mine.jar")).unwrap(),
            jar_bytes
        );
        phone_end.close().await;
    }
}

/// Asks nothing twice: how often the player on the computer was asked.
fn counting() -> (Ask, Arc<std::sync::atomic::AtomicU32>) {
    let asked = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count = Arc::clone(&asked);
    let ask: Ask = Arc::new(move |_| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async { true })
    });
    (ask, asked)
}

fn no_catalog() -> Option<take::Elsewhere> {
    None
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_connection_is_made_again_and_the_file_goes_on() {
    let (_pc_dir, pc, id) = computer();
    let big = vec![9u8; 40_000_000];
    let game = pc.data_root().unwrap().game_dir(id);
    write(&game.join("mods/big.jar"), &big);
    let offer = Arc::new(offer_of(&pc, id));
    let sum = entry(&offer, "mods/big.jar").sha256.clone();
    let (pc_end, phone_end) = (endpoint(true).await, endpoint(false).await);
    let secret = fresh_secret();
    let link = link_to(&pc_end, secret);
    let (ask, asked) = counting();
    let giving = tokio::spawn(async move {
        give::serve(
            &pc_end,
            secret,
            offer,
            ask,
            quiet(),
            CancelToken::new(),
            short(),
        )
        .await
    });

    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().to_path_buf();
    let session = take::connect(&phone_end, &link, None, "Phone")
        .await
        .unwrap();
    // The connection goes once the big file has begun, as Wi-Fi does.
    let (connection, part) = (
        session.connection.clone(),
        store.join(format!("{sum}.part")),
    );
    let cut = tokio::spawn(async move {
        while !fs::metadata(&part).is_ok_and(|m| m.len() > 0) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        connection.close(crate::tunnel::endpoint::LOST.into(), b"cut");
    });
    let way = take::Way {
        endpoint: phone_end,
        link,
        relay: None,
        phone: "Phone".into(),
    };
    take::fetch_lasting(
        session,
        &way,
        &[],
        &store,
        &CancelToken::new(),
        quiet(),
        no_catalog,
        Duration::from_secs(20),
    )
    .await
    .unwrap();
    cut.await.unwrap();
    assert_eq!(giving.await.unwrap(), Given::Done);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(fs::read(store.join(&sum)).unwrap(), big);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_same_phone_comes_back_and_only_in_time() {
    let (_pc_dir, pc, id) = computer();
    let offer = Arc::new(offer_of(&pc, id));
    let pc_end = endpoint(true).await;
    let secret = fresh_secret();
    let link = link_to(&pc_end, secret);
    let (ask, asked) = counting();
    let rules = Rules {
        comeback: Duration::from_secs(3),
        ..short()
    };
    let giving = tokio::spawn(async move {
        give::serve(
            &pc_end,
            secret,
            offer,
            ask,
            quiet(),
            CancelToken::new(),
            rules,
        )
        .await
    });
    let phone = endpoint(false).await;
    let session = take::connect(&phone, &link, None, "Phone").await.unwrap();
    session
        .connection
        .close(crate::tunnel::endpoint::LOST.into(), b"cut");
    // Another phone with the code's secret, and one without it.
    let other = endpoint(false).await;
    assert_eq!(
        take::connect(&other, &link, None, "Other").await.err(),
        Some(Problem::Refused(Refusal::Busy))
    );
    let guess = Link {
        secret: fresh_secret(),
        ..link.clone()
    };
    assert_eq!(
        take::connect(&other, &guess, None, "Other").await.err(),
        Some(Problem::Refused(Refusal::Secret))
    );
    // Away for longer than the computer waits.
    assert_eq!(giving.await.unwrap(), Given::Dropped);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// Connections that say nothing are heard beside the phone, not before it.
#[tokio::test(flavor = "multi_thread")]
async fn silent_connections_do_not_keep_the_phone_from_coming_back() {
    let (_pc_dir, pc, id) = computer();
    let offer = Arc::new(offer_of(&pc, id));
    let pc_end = endpoint(true).await;
    let address = pc_end.addr();
    let secret = fresh_secret();
    let link = link_to(&pc_end, secret);
    let (ask, _) = counting();
    let giving = tokio::spawn(async move {
        give::serve(
            &pc_end,
            secret,
            offer,
            ask,
            quiet(),
            CancelToken::new(),
            short(),
        )
        .await
    });
    let phone = endpoint(false).await;
    let session = take::connect(&phone, &link, None, "Phone").await.unwrap();
    session
        .connection
        .close(crate::tunnel::endpoint::LOST.into(), b"cut");
    let other = endpoint(false).await;
    let mut silent = Vec::new();
    for _ in 0..3 {
        silent.push(other.connect(address.clone(), super::ALPN).await.unwrap());
    }
    // One of them alone would hold the computer for ten seconds.
    let again = tokio::time::timeout(
        Duration::from_secs(8),
        take::connect(&phone, &link, None, "Phone"),
    )
    .await
    .expect("the phone waits behind silent connections")
    .unwrap();
    again.connection.close(1u32.into(), b"enough");
    assert_eq!(giving.await.unwrap(), Given::Dropped);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_side_that_hangs_up_is_not_waited_for() {
    let (_pc_dir, pc, id) = computer();
    let offer = Arc::new(offer_of(&pc, id));
    const AWAY: Duration = Duration::from_secs(120);
    let rules = Rules {
        comeback: AWAY,
        ..short()
    };
    let started = std::time::Instant::now();
    for computer_stops in [false, true] {
        let (pc_end, phone) = (endpoint(true).await, endpoint(false).await);
        let secret = fresh_secret();
        let link = link_to(&pc_end, secret);
        let cancel = CancelToken::new();
        let (stop, offer) = (cancel.clone(), Arc::clone(&offer));
        let giving = tokio::spawn(async move {
            let given = give::serve(&pc_end, secret, offer, yes(), quiet(), cancel, rules).await;
            // As the launcher does: the phone hears that the computer hung up.
            pc_end.close().await;
            given
        });
        let session = take::connect(&phone, &link, None, "Phone").await.unwrap();
        if computer_stops {
            let closed = session.connection.clone();
            stop.cancel();
            closed.closed().await;
            let way = take::Way {
                endpoint: phone,
                link,
                relay: None,
                phone: "Phone".into(),
            };
            let dir = tempfile::tempdir().unwrap();
            let taken = take::fetch_lasting(
                session,
                &way,
                &[],
                dir.path(),
                &CancelToken::new(),
                quiet(),
                no_catalog,
                AWAY,
            )
            .await;
            assert_eq!(taken.err(), Some(Problem::Dropped));
            assert_eq!(giving.await.unwrap(), Given::Stopped);
        } else {
            session.connection.close(2u32.into(), b"stopped");
            assert_eq!(giving.await.unwrap(), Given::Dropped);
        }
    }
    // A busy computer may take its time; a wait for the other side would be longer.
    assert!(started.elapsed() < AWAY);
}
