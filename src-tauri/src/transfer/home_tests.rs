//! A remembered phone and its computer at home (stage 7): updates,
//! a world going back and junk tokens, over loopback through real iroh
//! connections.

use std::collections::HashSet;
use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::{Endpoint, SecretKey};

use super::give::{self, Ask, Given, Rules};
use super::home::{self, Asked, Computer, HomePhase, Role, Told};
use super::link::{Link, fresh_secret};
use super::manifest::{self, FileEntry, Offer, Source};
use super::pair::{FromComputer, PairOffer, Phones, fresh_token, token_of};
use super::take::{self, Problem};
use super::tests::{computer, offer_of, quiet, state, write};
use super::wire::Refusal;
use super::{ALPN, HOME_ALPN};
use crate::download::CancelToken;
use crate::state::AppState;
use crate::storage::paths::InstanceId;
use crate::tunnel::endpoint::{Reach, bind_for};

type Seen<T> = Arc<Mutex<Vec<T>>>;

/// The computer listening at home for one remembered phone.
struct Home {
    end: Endpoint,
    pair: FromComputer,
    told: Seen<Told>,
    asked: Seen<Asked>,
    cancel: CancelToken,
}

impl Home {
    async fn close(self) {
        self.cancel.cancel();
        self.end.close().await;
    }
}

/// Starts the computer's side for `id` of `pc`; `yes` answers "Take the world
/// from the phone?".
async fn at_home(pc: Arc<AppState>, id: InstanceId, yes: bool) -> Home {
    let end = bind_for(Reach::Loopback, Some(HOME_ALPN), SecretKey::generate())
        .await
        .unwrap();
    let token = fresh_token();
    let mut phones = Phones::load(Path::new("/nonexistent"));
    phones.remember(id, "Poco X8 Pro", &token_of(&token).unwrap());
    let told: Seen<Told> = Arc::default();
    let asked: Seen<Asked> = Arc::default();
    let back_store = pc.data_root().unwrap().path().join("transfer-back");
    let computer = Computer {
        phones: Arc::new(move || phones.clone()),
        offer: {
            let pc = Arc::clone(&pc);
            Arc::new(move |id| {
                let offer = offer_of(&pc, id);
                Box::pin(async move { Ok(offer) })
            })
        },
        ask: {
            let asked = Arc::clone(&asked);
            Arc::new(move |a| {
                asked.lock().unwrap().push(a);
                Box::pin(async move { yes })
            })
        },
        receive: {
            let pc = Arc::clone(&pc);
            Arc::new(move |id, world, session, cancel, tell| {
                let game = pc.data_root().unwrap().game_dir(id);
                let store = back_store.clone();
                Box::pin(async move {
                    home::receive_world(session, &game, &world, &store, &cancel, tell).await
                })
            })
        },
        tell: {
            let told = Arc::clone(&told);
            Arc::new(move |t| told.lock().unwrap().push(t))
        },
    };
    let cancel = CancelToken::new();
    tokio::spawn({
        let (end, cancel) = (end.clone(), cancel.clone());
        async move { home::serve_home(&end, Arc::new(computer), cancel).await }
    });
    // Loopback addresses are not home-network addresses, so the pair is
    // made by hand rather than by `FromComputer::new`.
    let pair = FromComputer {
        schema_version: 1,
        computer: "DESKTOP-AI".into(),
        key: end.id().to_string(),
        addrs: end.addr().ip_addrs().copied().collect::<Vec<SocketAddr>>(),
        token,
        source: id,
        last: Vec::new(),
        waiting: Vec::new(),
    };
    Home {
        end,
        pair,
        told,
        asked,
        cancel,
    }
}

async fn phone_end() -> Endpoint {
    bind_for(Reach::Loopback, None, SecretKey::generate())
        .await
        .unwrap()
}

/// The phone's copy of what the computer gave: every listed file outside
/// the worlds, at its path, and the list it came with.
fn phone_had(offer: &Offer, pc_game: &Path, phone_game: &Path) -> Vec<FileEntry> {
    let last: Vec<FileEntry> = offer
        .manifest
        .files
        .iter()
        .filter(|f| !f.path.starts_with("saves/"))
        .cloned()
        .collect();
    for file in &last {
        write(
            &phone_game.join(&file.path),
            &fs::read(pc_game.join(&file.path)).unwrap(),
        );
    }
    last
}

/// Waits for the computer's bar to say done.
async fn done(told: &Seen<Told>, role: Role) {
    for _ in 0..200 {
        if phases(told).contains(&(role, HomePhase::Done)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the computer never finished: {:?}", phases(told));
}

fn phases(told: &Seen<Told>) -> Vec<(Role, HomePhase)> {
    let told = told.lock().unwrap();
    let mut seen: Vec<(Role, HomePhase)> = told.iter().map(|t| (t.role, t.phase)).collect();
    seen.dedup();
    seen
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_takes_only_what_changed_and_leaves_the_phones_worlds() {
    let (_pc_dir, pc, id) = computer();
    let pc = Arc::new(pc);
    let pc_game = pc.data_root().unwrap().game_dir(id);
    let phone_dir = tempfile::tempdir().unwrap();
    let phone_game = phone_dir.path().join("game");
    let mut home = at_home(Arc::clone(&pc), id, true).await;
    home.pair.last = phone_had(&offer_of(&pc, id), &pc_game, &phone_game);
    // The phone played its own world and turned a mod off.
    write(&phone_game.join("saves/Home/level.dat"), b"phone level");
    fs::rename(
        phone_game.join("mods/mine.jar"),
        phone_game.join("mods/mine.jar.disabled"),
    )
    .unwrap();
    // The computer changed a config and a mod, added one and dropped one,
    // and played its world too.
    write(&pc_game.join("config/sodium.json"), b"{\"fps\":120}");
    write(&pc_game.join("mods/mine.jar"), &vec![8u8; 600_000]);
    write(&pc_game.join("mods/new.jar"), b"new mod");
    fs::remove_file(pc_game.join("mods/Zoom.LITEMOD")).unwrap();
    write(&pc_game.join("saves/Home/level.dat"), b"computer level");

    let phone = phone_end().await;
    let session = home::open_home(&phone, &home.pair, "Poco X8 Pro")
        .await
        .unwrap();
    let update = home::changes(&home.pair.last, &session.manifest, &phone_game);
    let mut put: Vec<&str> = update.put.iter().map(|f| f.path.as_str()).collect();
    put.sort_unstable();
    assert_eq!(put, ["config/sodium.json", "mods/mine.jar", "mods/new.jar"]);
    assert_eq!(update.remove, ["mods/Zoom.LITEMOD"]);
    assert_eq!((update.mods, update.configs, update.others), (3, 1, 0));
    assert!(update.bytes < 700_000, "only the changes: {}", update.bytes);

    let store = phone_dir.path().join("store");
    let manifest = take::fetch_wanted(
        session,
        update.wanted.clone(),
        &store,
        &CancelToken::new(),
        quiet(),
        None,
    )
    .await
    .unwrap();
    home::apply_update(
        &update,
        &manifest,
        phone_dir.path(),
        &store,
        &HashSet::new(),
    )
    .unwrap();

    assert_eq!(
        fs::read(phone_game.join("config/sodium.json")).unwrap(),
        b"{\"fps\":120}"
    );
    assert_eq!(
        fs::read(phone_game.join("mods/new.jar")).unwrap(),
        b"new mod"
    );
    assert!(!phone_game.join("mods/Zoom.LITEMOD").exists(), "dropped");
    assert_eq!(
        fs::read(phone_game.join("mods/mine.jar.disabled"))
            .unwrap()
            .len(),
        600_000,
        "a mod turned off stays off"
    );
    assert!(!phone_game.join("mods/mine.jar").exists());
    assert_eq!(
        fs::read(phone_game.join("saves/Home/level.dat")).unwrap(),
        b"phone level",
        "worlds are never touched"
    );
    assert!(!phone_game.join("saves/Other").exists());
    assert!(phone_game.join("mods/sodium.jar").is_file(), "unchanged");
    // Nothing waits in the store or beside the files.
    assert!(fs::read_dir(&store).unwrap().next().is_none());
    assert!(!phone_game.join("mods/.incoming-new.jar").exists());
    // Nothing to do the second time.
    let again = home::open_home(&phone, &home.pair, "Poco X8 Pro")
        .await
        .unwrap();
    let mut pair = home.pair.clone();
    pair.last = again
        .manifest
        .files
        .iter()
        .filter(|f| !f.path.starts_with("saves/"))
        .cloned()
        .collect();
    assert!(home::changes(&pair.last, &again.manifest, &phone_game).nothing());
    drop(again);
    done(&home.told, Role::Giving).await;
    assert!(home.asked.lock().unwrap().is_empty());
    phone.close().await;
    home.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_world_that_waited_comes_at_home() {
    let (_pc_dir, pc, id) = computer();
    let pc = Arc::new(pc);
    let pc_game = pc.data_root().unwrap().game_dir(id);
    let phone_dir = tempfile::tempdir().unwrap();
    let phone_game = phone_dir.path().join("game");
    let mut home = at_home(Arc::clone(&pc), id, true).await;
    home.pair.last = phone_had(&offer_of(&pc, id), &pc_game, &phone_game);

    let phone = phone_end().await;
    let session = home::open_home(&phone, &home.pair, "Poco X8 Pro")
        .await
        .unwrap();
    let worlds = vec!["Home".to_owned()];
    let wanted: std::collections::BTreeMap<String, u64> = take::wanted(&session.manifest, &worlds)
        .into_iter()
        .filter(|(sha, _)| {
            session
                .manifest
                .files
                .iter()
                .any(|f| &f.sha256 == sha && f.path.starts_with("saves/Home/"))
        })
        .collect();
    let store = phone_dir.path().join("store");
    let manifest = take::fetch_wanted(session, wanted, &store, &CancelToken::new(), quiet(), None)
        .await
        .unwrap();
    let target = phone_game.join("saves/Home");
    home::place_world(&manifest, "Home", &Default::default(), &store, &target).unwrap();
    assert_eq!(fs::read(target.join("level.dat")).unwrap(), b"level");
    assert_eq!(
        fs::read(target.join("region/r.0.0.mca")).unwrap().len(),
        300_000
    );
    assert!(!target.join("session.lock").exists());
    // The world was put together beside and renamed in: nothing is left.
    let left: Vec<String> = fs::read_dir(phone_game.join("saves"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["Home"]);
    phone.close().await;
    home.close().await;
}

/// The phone's world, changed: a new level, the same region, one more region.
fn phone_world(phone_dir: &Path) -> Offer {
    let game = phone_dir.join("game");
    write(&game.join("saves/Home/level.dat"), b"phone level");
    write(
        &game.join("saves/Home/region/r.0.0.mca"),
        &vec![1u8; 300_000],
    );
    write(&game.join("saves/Home/region/r.1.0.mca"), b"new region");
    write(&game.join("saves/Home/session.lock"), b"lock");
    write(&game.join("saves/Other/level.dat"), b"not this one");
    write(&game.join("mods/phone.jar"), b"not this either");
    manifest::offer_world(
        &Source {
            name: "Große Sammlung",
            computer: Some("Poco"),
            game: "1.21.4",
            loader: None,
            dir: phone_dir,
        },
        "Home",
        &CancelToken::new(),
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_world_goes_back_with_only_its_changed_files() {
    let (_pc_dir, pc, id) = computer();
    let pc = Arc::new(pc);
    let pc_game = pc.data_root().unwrap().game_dir(id);
    let phone_dir = tempfile::tempdir().unwrap();
    let offer = phone_world(phone_dir.path());
    let paths: Vec<&str> = offer
        .manifest
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert!(
        paths.iter().all(|p| p.starts_with("saves/Home/")),
        "{paths:?}"
    );
    assert!(!paths.contains(&"saves/Home/session.lock"));
    assert!(offer.manifest.lock.is_none() && offer.manifest.icon.is_none());

    let home = at_home(Arc::clone(&pc), id, true).await;
    let phone = phone_end().await;
    home::give_back(
        &phone,
        &home.pair,
        "Poco X8 Pro",
        Arc::new(offer),
        CancelToken::new(),
        quiet(),
    )
    .await
    .unwrap();
    // The phone is done once it sent; the computer then puts the world in.
    done(&home.told, Role::Back).await;

    let world = pc_game.join("saves/Home");
    assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"phone level");
    assert_eq!(
        fs::read(world.join("region/r.1.0.mca")).unwrap(),
        b"new region"
    );
    assert_eq!(
        fs::read(world.join("region/r.0.0.mca")).unwrap().len(),
        300_000
    );
    assert_eq!(
        fs::read(pc_game.join("saves/Other/level.dat")).unwrap(),
        b"other level",
        "the computer's other world stays"
    );
    assert!(!pc_game.join("mods/phone.jar").exists());
    let asked = home.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (
            asked[0].instance,
            asked[0].world.as_str(),
            asked[0].phone.as_str()
        ),
        (id, "Home", "Poco X8 Pro")
    );
    // Only the new level and region came: the old region was there by sum.
    let total = home
        .told
        .lock()
        .unwrap()
        .iter()
        .map(|t| t.total_bytes)
        .max()
        .unwrap();
    assert!(total > 0 && total < 1_000, "{total}");
    assert_eq!(
        phases(&home.told).last(),
        Some(&(Role::Back, HomePhase::Done))
    );
    // Nothing waits beside the world.
    let left: HashSet<String> = fs::read_dir(pc_game.join("saves"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, HashSet::from(["Home".to_owned(), "Other".to_owned()]));
    phone.close().await;
    home.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_world_the_computer_declines_or_a_list_beyond_it_changes_nothing() {
    let (_pc_dir, pc, id) = computer();
    let pc = Arc::new(pc);
    let pc_game = pc.data_root().unwrap().game_dir(id);
    let phone_dir = tempfile::tempdir().unwrap();
    let offer = Arc::new(phone_world(phone_dir.path()));

    let home = at_home(Arc::clone(&pc), id, false).await;
    let phone = phone_end().await;
    let declined = home::give_back(
        &phone,
        &home.pair,
        "Poco",
        Arc::clone(&offer),
        CancelToken::new(),
        quiet(),
    )
    .await;
    assert_eq!(declined, Err(Problem::Refused(Refusal::Declined)));
    assert_eq!(home.asked.lock().unwrap().len(), 1);
    home.close().await;

    // A phone that slips another file into the world's list.
    let home = at_home(Arc::clone(&pc), id, true).await;
    let mut sneaky = phone_world(phone_dir.path());
    let entry = sneaky.manifest.files[0].clone();
    sneaky.manifest.files.push(FileEntry {
        path: "mods/evil.jar".into(),
        ..entry
    });
    let refused = home::give_back(
        &phone,
        &home.pair,
        "Poco",
        Arc::new(sneaky),
        CancelToken::new(),
        quiet(),
    )
    .await;
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(
        fs::read(pc_game.join("saves/Home/level.dat")).unwrap(),
        b"level"
    );
    assert!(
        pc_game.join("saves/Home/session.lock").is_file(),
        "untouched"
    );
    assert!(!pc_game.join("mods/evil.jar").exists());
    phone.close().await;
    home.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_the_computer_does_not_keep_is_refused() {
    let (_pc_dir, pc, id) = computer();
    let home = at_home(Arc::new(pc), id, true).await;
    let phone = phone_end().await;
    let mut stranger = home.pair.clone();
    stranger.token = fresh_token();
    let refused = home::open_home(&phone, &stranger, "Poco").await.err();
    assert_eq!(refused, Some(Problem::Refused(Refusal::Secret)));
    // Not even a token: the computer refuses it the same way.
    stranger.token = "x".repeat(43);
    let refused = home::open_home(&phone, &stranger, "Poco").await.err();
    assert_eq!(refused, Some(Problem::Refused(Refusal::Secret)));
    // Another computer's key at the same address is not the computer.
    let mut other = home.pair.clone();
    other.key = SecretKey::generate().public().to_string();
    let refused = home::open_home(&phone, &other, "Poco").await.err();
    assert_eq!(refused, Some(Problem::NoNetwork));
    assert!(home.told.lock().unwrap().is_empty());
    // The right token still opens.
    assert!(home::open_home(&phone, &home.pair, "Poco").await.is_ok());
    phone.close().await;
    home.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_known_phone_ends_the_count_of_refused_tokens() {
    let (_pc_dir, pc, id) = computer();
    let home = at_home(Arc::new(pc), id, true).await;
    let phone = phone_end().await;
    let mut stranger = home.pair.clone();
    stranger.token = fresh_token();
    // More refusals than pause the computer, never that many in a row.
    for round in 0..3 {
        for _ in 0..home::MAX_WRONG / 2 {
            let refused = home::open_home(&phone, &stranger, "Poco").await.err();
            assert_eq!(refused, Some(Problem::Refused(Refusal::Secret)));
        }
        let opened = tokio::time::timeout(
            Duration::from_secs(20),
            home::open_home(&phone, &home.pair, "Poco"),
        )
        .await;
        let session = opened
            .expect("the computer paused")
            .unwrap_or_else(|e| panic!("round {round}: {e:?}"));
        drop(session);
        // The computer serves one phone at a time: wait until this one is let go.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    phone.close().await;
    home.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn connections_that_never_say_hello_hold_only_a_few_places() {
    let (_pc_dir, pc, id) = computer();
    let home = at_home(Arc::new(pc), id, true).await;
    let phone = phone_end().await;
    let addr = home.pair.endpoint_addr().unwrap();
    let mut stalled = Vec::new();
    for _ in 0..home::PENDING {
        stalled.push(phone.connect(addr.clone(), HOME_ALPN).await.unwrap());
    }
    // Every place is held by a connection that opens no stream: one more is
    // turned away before its handshake ends.
    let refused = tokio::time::timeout(
        Duration::from_secs(10),
        phone.connect(addr.clone(), HOME_ALPN),
    )
    .await;
    assert!(
        matches!(refused, Ok(Err(_))),
        "the extra connection was let in"
    );
    for connection in stalled {
        connection.close(0u32.into(), b"gone");
    }
    // Once they are gone, the remembered phone gets in again.
    let mut opened = None;
    for _ in 0..50 {
        if let Ok(session) = home::open_home(&phone, &home.pair, "Poco").await {
            opened = Some(session);
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(opened.is_some());
    phone.close().await;
    home.close().await;
}

#[cfg(unix)]
#[test]
fn a_world_is_taken_back_only_into_a_real_saves_folder() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    let outside = dir.path().join("outside");
    fs::create_dir_all(outside.join("W")).unwrap();
    fs::create_dir_all(&game).unwrap();
    // Not there yet, or a real folder: taken.
    assert!(home::plain_world(&game, "W"));
    fs::create_dir_all(game.join("saves/W")).unwrap();
    assert!(home::plain_world(&game, "W"));
    // A link for the world or for the saves folder: refused.
    fs::remove_dir(game.join("saves/W")).unwrap();
    std::os::unix::fs::symlink(outside.join("W"), game.join("saves/W")).unwrap();
    assert!(!home::plain_world(&game, "W"));
    fs::remove_dir_all(game.join("saves")).unwrap();
    std::os::unix::fs::symlink(&outside, game.join("saves")).unwrap();
    assert!(!home::plain_world(&game, "W"));
    assert!(outside.join("W").is_dir());
}

fn short() -> Rules {
    Rules {
        wait: Duration::from_secs(20),
        ask: Duration::from_secs(5),
        comeback: Duration::from_secs(20),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_qr_code_gives_the_pair_with_the_list() {
    let (_pc_dir, pc, id) = computer();
    let offer = Arc::new(offer_of(&pc, id));
    let pc_end = bind_for(Reach::Loopback, Some(ALPN), SecretKey::generate())
        .await
        .unwrap();
    let secret = fresh_secret();
    let link = Link {
        key: pc_end.id(),
        addrs: pc_end.addr().ip_addrs().copied().collect(),
        secret,
    };
    let pair = PairOffer {
        key: SecretKey::generate().public().to_string(),
        addrs: vec!["192.168.1.5:40000".into()],
        token: fresh_token(),
        source: id,
    };
    let yes: Ask = Arc::new(|_| Box::pin(async { true }));
    let giving = tokio::spawn({
        let pair = pair.clone();
        async move {
            let given = give::serve_paired(
                &pc_end,
                secret,
                offer,
                Some(pair),
                yes,
                quiet(),
                CancelToken::new(),
                short(),
            )
            .await;
            pc_end.close().await;
            given
        }
    });
    let (_phone_dir, phone_state) = state();
    let store = phone_state.data_root().unwrap().path().join(take::STORE);
    let phone = phone_end().await;
    let session = take::connect(&phone, &link, None, "Poco X8 Pro")
        .await
        .unwrap();
    assert_eq!(session.pair.as_ref(), Some(&pair));
    let kept = FromComputer::new(
        session.pair.as_ref().unwrap(),
        session.manifest.computer.as_deref(),
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(kept.addrs.len(), 1);
    take::fetch(session, &[], &store, &CancelToken::new(), quiet(), None)
        .await
        .unwrap();
    assert_eq!(
        giving.await.unwrap(),
        (Given::Done, Some("Poco X8 Pro".to_owned()))
    );
    phone.close().await;
}

#[test]
fn an_update_brings_back_what_the_phone_lost_and_keeps_what_it_changed() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    let entry = |path: &str, bytes: &[u8]| FileEntry {
        path: path.into(),
        size: bytes.len() as u64,
        sha256: hex::encode(<sha2::Sha256 as sha2::Digest>::digest(bytes)),
    };
    let last = vec![
        entry("mods/lost.jar", b"lost"),
        entry("mods/gone.jar", b"gone"),
        entry("config/edited.json", b"edited"),
        entry("saves/Home/level.dat", b"level"),
    ];
    // The phone lost one mod, and edited a config the computer dropped.
    write(&game.join("mods/gone.jar"), b"gone");
    write(&game.join("config/edited.json"), b"edited on the phone");
    let now = manifest::Manifest {
        name: "Pack".into(),
        computer: None,
        game: "1.21.4".into(),
        loader: None,
        icon: None,
        lock: None,
        files: vec![
            entry("mods/lost.jar", b"lost"),
            entry("saves/Home/level.dat", b"new level"),
        ],
        last_world: None,
    };
    let update = home::changes(&last, &now, &game);
    let put: Vec<&str> = update.put.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(put, ["mods/lost.jar"], "worlds never come in an update");
    assert_eq!(update.remove, ["mods/gone.jar"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_hears_when_the_computer_could_not_put_the_world_in() {
    let (_pc_dir, pc, id) = computer();
    let pc = Arc::new(pc);
    let saves = pc.data_root().unwrap().game_dir(id).join("saves");
    fs::remove_dir_all(&saves).unwrap();
    write(&saves, b"a file where the worlds go");
    let phone_dir = tempfile::tempdir().unwrap();
    let home = at_home(Arc::clone(&pc), id, true).await;
    let phone = phone_end().await;
    let given = home::give_back(
        &phone,
        &home.pair,
        "Poco",
        Arc::new(phone_world(phone_dir.path())),
        CancelToken::new(),
        quiet(),
    )
    .await;
    assert!(given.is_err(), "the phone never says done for it");
    assert!(saves.is_file());
    phone.close().await;
    home.close().await;
}
