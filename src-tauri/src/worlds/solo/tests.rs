//! The player's own world opened for friends: the mod's requests, the second
//! listener behind the real tunnel with the fake worlds service, and what is
//! refused (no ticket, another's nick, the host's nick, a port that is not
//! the game's, junk from the run folder).

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::Endpoint;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::channel::{self, REQUEST};
use super::server::{Requests, SoloServer, nicks_for};
use super::*;
use crate::auth::vault::MemoryStore;
use crate::install::service::BoxFuture;
use crate::secrets::SecretString;
use crate::tunnel::endpoint::{Reach as TunnelReach, bind};
use crate::tunnel::handshake::tests::{handshake, login_start};
use crate::worlds::fake_service::{self, Fake, ROOM};
use crate::worlds::hosting::{Ending, Gate, Rebind};
use crate::worlds::identity::Nick;
use crate::worlds::joining::{self, Route, Visit};
use crate::worlds::service::{Problem, Token, WorldsClient};

const HOST: &str = "11111111-1111-4111-8111-111111111111";
const GUEST: &str = "22222222-2222-4222-8222-222222222222";
const STRANGER: &str = "33333333-3333-4333-8333-333333333333";
const PROTOCOL: i32 = 769;

fn nick(text: &str) -> Nick {
    Nick::parse(text).unwrap()
}

struct Fixed(String);

impl Token for Fixed {
    fn token(&self) -> BoxFuture<'_, Result<SecretString, Problem>> {
        let token = self.0.clone();
        Box::pin(async move { Ok(SecretString::new(token)) })
    }
}

fn client(fake: &Fake, account: &str) -> Arc<WorldsClient> {
    Arc::new(
        WorldsClient::new(
            "test",
            &fake.base,
            Arc::new(MemoryStore::default()),
            Arc::new(Fixed(fake_service::token(account))),
            "Test computer",
        )
        .unwrap(),
    )
}

fn gates(endpoint: Endpoint) -> Vec<Gate> {
    vec![Gate {
        endpoint,
        relay: None,
        rtt_ms: None,
    }]
}

fn loopback() -> Rebind {
    Arc::new(|| Box::pin(async { Ok(gates(bind(TunnelReach::Loopback, true).await?)) }))
}

async fn eventually(mut check: impl FnMut() -> bool) -> bool {
    for _ in 0..300 {
        if check() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

fn requested(share: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(share.join(REQUEST)).unwrap()).unwrap()
}

fn login(name: &str) -> Vec<u8> {
    let mut wire = handshake(PROTOCOL, 2);
    wire.extend(login_start(name));
    wire
}

/// The mark line at the start of a connection, read as the mod reads it.
async fn read_mark(socket: &mut TcpStream) -> Vec<u8> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while line.len() < 256 && socket.read_exact(&mut byte).await.is_ok() {
        line.push(byte[0]);
        if byte[0] == b'\n' {
            break;
        }
    }
    line
}

/// The game's second listener: takes connections and hands them to the test.
async fn listener() -> (u16, mpsc::Receiver<TcpStream>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (to_test, connections) = mpsc::channel(8);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            if to_test.send(socket).await.is_err() {
                break;
            }
        }
    });
    (port, connections)
}

fn solo_server(share: &std::path::Path, port: u16, guests: Arc<Mutex<u32>>) -> Arc<SoloServer> {
    let key = mark::Key::new().unwrap();
    let requests = Arc::new(Requests::new(share.to_owned(), "New World".into(), 0, key));
    Arc::new(SoloServer::new(
        requests,
        nick("Host_Player"),
        port,
        PROTOCOL,
        Box::new(move || *lock(&guests) += 1),
    ))
}

#[test]
fn a_world_keeps_its_room_and_tells_nothing_of_itself() {
    let a = InstanceId::generate();
    let b = InstanceId::generate();
    let id = world_id(a, "New World");
    assert_eq!(id, world_id(a, "New World"));
    assert_ne!(id, world_id(a, "New World 2"));
    assert_ne!(id, world_id(b, "New World"));
    // The service takes it as a world ID: a hyphenated UUID.
    assert_eq!(
        uuid::Uuid::parse_str(&id).unwrap().hyphenated().to_string(),
        id
    );
    assert!(!id.contains("New"));

    let named = |folder: &str, name: &str| {
        room_name(&channel::World {
            folder: folder.into(),
            name: name.into(),
        })
    };
    assert_eq!(named("New World", "Мой остров"), "Мой остров");
    assert_eq!(named("New World", "  "), "New World");
    assert_eq!(named(&"a".repeat(128), ""), "a".repeat(64));
}

#[test]
fn the_mod_lets_in_members_only_never_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let share = channel::make_folder(dir.path()).unwrap();
    let guests = Arc::new(Mutex::new(0));
    let server = solo_server(&share, 40_000, Arc::clone(&guests));

    // The host's own nick is never on the list, even when the room names it.
    server
        .set_members(&[nick("Host_Player"), nick("Guest_One"), nick("Guest_Two")])
        .unwrap();
    let first = requested(&share);
    assert_eq!(
        first["nicks"],
        serde_json::json!(["Guest_One", "Guest_Two"])
    );
    assert_eq!(first["open"], true);
    assert_eq!(first["folder"], "New World");
    assert_eq!(first["seq"], 1);
    let key = first["key"].as_str().unwrap().to_owned();
    assert_eq!(key.len(), 64);
    // Each connection is marked for its member with the opening's key.
    let line = server.mark(&nick("Guest_One")).unwrap();
    assert_eq!(mark::verify(&key, &line).as_deref(), Some("Guest_One"));
    // The same members again write nothing.
    server
        .set_members(&[nick("Guest_Two"), nick("Guest_One")])
        .unwrap();
    assert_eq!(requested(&share)["seq"], 1);

    // A member taken off the room is taken off the list.
    server.kick(&nick("Guest_One")).unwrap();
    let kicked = requested(&share);
    assert_eq!(kicked["nicks"], serde_json::json!(["Guest_Two"]));
    assert_eq!(kicked["seq"], 2);
    assert_eq!(kicked["key"], key.as_str(), "one key for the whole opening");
    server.kick(&nick("Stranger")).unwrap();
    assert_eq!(requested(&share)["seq"], 2);

    // The host's nick never comes in as a guest; a member does, counted once.
    assert!(server.admitted(HOST, &nick("Host_Player")).is_err());
    assert!(
        server.admitted(HOST, &nick("HOST_player")).is_err(),
        "the game ignores case"
    );
    server.saw(true, &[nick("Guest_Two")], 2);
    assert_eq!(server.has_player(&nick("guest_two")), Some(true));
    assert_eq!(server.has_player(&nick("Stranger")), Some(false));
    server.admitted(GUEST, &nick("Guest_Two")).unwrap();
    assert_eq!(*lock(&guests), 1);
    assert_eq!(server.players(), 2);
    // A member let in again after their nick left the list is listed again.
    server.saw(true, &[nick("Guest_Two")], 3);
    server.admitted(GUEST, &nick("Guest_One")).unwrap();
    let again = requested(&share);
    assert_eq!(
        again["nicks"],
        serde_json::json!(["Guest_One", "Guest_Two"])
    );
    assert_eq!(again["seq"], 3);

    // A world the game left never runs again for this opening.
    assert!(server.running());
    server.saw(false, &[], 2);
    server.saw(true, &[], 2);
    assert!(!server.running());

    // At most 32 nicks reach the mod.
    let many: Vec<Nick> = (0..40).map(|i| nick(&format!("Friend{i:02}"))).collect();
    assert_eq!(nicks_for(&many, &nick("Host_Player"), &[]).len(), 32);
    // Those playing keep their place on a full list.
    let kept = nicks_for(&many, &nick("Host_Player"), &[nick("Friend39")]);
    assert_eq!(kept.len(), 32);
    assert!(kept.contains(&nick("Friend39")));
    // The host is left out whatever the case of their name.
    assert_eq!(
        nicks_for(
            &[nick("host_PLAYER"), nick("Guest_Two")],
            &nick("Host_Player"),
            &[]
        ),
        [nick("Guest_Two")]
    );
    // One player under two cases is listed once.
    assert_eq!(
        nicks_for(
            &[nick("Alex_1"), nick("alex_1"), nick("Guest_Two")],
            &nick("Host_Player"),
            &[]
        )
        .len(),
        2
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_that_is_not_the_games_listener_is_refused() {
    // Something else listening there: it answers no status.
    let (port, mut connections) = listener().await;
    tokio::spawn(async move {
        while let Some(mut socket) = connections.recv().await {
            let _ = socket.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
        }
    });
    let key = mark::Key::new().unwrap();
    assert_eq!(ping(port, key.line(mark::PING)).await, None);
    // Nothing listening at all.
    let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed = free.local_addr().unwrap().port();
    drop(free);
    assert_eq!(ping(closed, key.line(mark::PING)).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_status_ping_is_marked_or_the_game_does_not_answer() {
    use crate::worlds::protocol::{read_packet, write_packet, write_string};
    let key = mark::Key::new().unwrap();
    let hex = key.hex();
    // The mod: a connection without a line signed by the opening's key is
    // closed without a byte.
    let (port, mut connections) = listener().await;
    tokio::spawn(async move {
        while let Some(mut socket) = connections.recv().await {
            let hex = hex.clone();
            tokio::spawn(async move {
                let line = read_mark(&mut socket).await;
                if mark::verify(&hex, &line).as_deref() != Some(mark::PING) {
                    return;
                }
                let mut socket = socket.into_std().unwrap();
                socket.set_nonblocking(false).unwrap();
                let _ = read_packet(&mut socket, 1024).unwrap();
                let _ = read_packet(&mut socket, 1024).unwrap();
                let mut body = Vec::new();
                write_string(
                    &mut body,
                    &format!(
                        r#"{{"version":{{"protocol":{PROTOCOL}}},"players":{{"online":1,"max":8}}}}"#
                    ),
                );
                write_packet(&mut socket, 0, &body).unwrap();
            });
        }
    });
    assert_eq!(ping(port, key.line(mark::PING)).await, Some(PROTOCOL));
    assert_eq!(ping(port, None).await, None);
    let other = mark::Key::new().unwrap();
    assert_eq!(ping(port, other.line(mark::PING)).await, None);
    assert_eq!(ping(port, key.line("Guest_One")).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mods_answers_are_waited_for_and_its_errors_named() {
    let dir = tempfile::tempdir().unwrap();
    let share = channel::make_folder(dir.path()).unwrap();
    let now = now_ms();
    let report = |done: u64, saved: u64, error: &str| {
        format!(
            r#"{{"v":1,"at":{now},"host":"Host_Player","world":{{"folder":"New World","name":"W"}},
            "open":null,"players":[],"done":{done},"saved":{saved},"error":{error}}}"#
        )
    };
    std::fs::write(share.join(channel::GAME), report(1, 1, "null")).unwrap();
    let game = wait_for(&share, 1, Duration::from_secs(1), |g| g.saved >= 1)
        .await
        .unwrap();
    assert_eq!(game.saved, 1);

    // An error for this request fails at once, by its name.
    std::fs::write(
        share.join(channel::GAME),
        report(2, 1, r#""world_changed""#),
    )
    .unwrap();
    let error = wait_for(&share, 2, Duration::from_secs(1), |_| true)
        .await
        .unwrap_err();
    assert_eq!(app::failure_name(&error), "solo_world_changed");

    // A report for an older request, junk, or a stale one is not an answer.
    std::fs::write(share.join(channel::GAME), report(1, 1, "null")).unwrap();
    let error = wait_for(&share, 2, Duration::from_millis(500), |_| true)
        .await
        .unwrap_err();
    assert_eq!(app::failure_name(&error), "solo_no_answer");
    std::fs::write(share.join(channel::GAME), b"{\"v\":1,\"done\":99}").unwrap();
    assert!(
        wait_for(&share, 2, Duration::from_millis(500), |_| true)
            .await
            .is_err()
    );
    let stale = report(3, 3, "null").replace(&now.to_string(), &(now - 60_000).to_string());
    std::fs::write(share.join(channel::GAME), stale).unwrap();
    assert!(
        wait_for(&share, 2, Duration::from_millis(500), |_| true)
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_reaches_the_game_through_the_tunnel_and_nobody_else_does() {
    let fake = fake_service::start(&[
        (HOST, "Host_Player", true),
        (GUEST, "Guest_One", false),
        (STRANGER, "Stranger", false),
    ])
    .await;
    lock(&fake.world).remove(STRANGER);
    let dir = tempfile::tempdir().unwrap();
    let share = channel::make_folder(dir.path()).unwrap();
    let (port, mut connections) = listener().await;
    let guests = Arc::new(Mutex::new(0));
    let server = solo_server(&share, port, Arc::clone(&guests));
    // The mod acts on every request at once.
    server.saw(true, &[], u64::MAX);
    let host_endpoint = bind(TunnelReach::Loopback, true).await.unwrap();
    let host_address = host_endpoint.addr();
    let host = hosting::start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(host_endpoint),
        loopback(),
        ROOM,
        MAX_PLAYERS,
        None,
        Arc::new(|| {}),
    )
    .await
    .expect("hosting starts");
    // The first renewal names the members: the mod lets in the guest only.
    assert_eq!(requested(&share)["nicks"], serde_json::json!(["Guest_One"]));

    // No ticket for one who is not a member.
    let stranger = client(&fake, STRANGER);
    let endpoint = bind(TunnelReach::Loopback, false).await.unwrap();
    let refused = stranger
        .ticket(ROOM, &endpoint.id().to_string(), &Default::default())
        .await
        .unwrap_err();
    assert_eq!(refused, Problem::NotMember);

    // The member joins; a login under another's nick (the host's) on the
    // member's ticket never reaches the game.
    let guest_client = client(&fake, GUEST);
    let room = guest_client.room(ROOM).await.unwrap();
    let guest = joining::join(
        Arc::clone(&guest_client),
        bind(TunnelReach::Loopback, false).await.unwrap(),
        Visit {
            room: &room,
            nick: nick("Guest_One"),
            route: Route::Known(host_address),
            version_name: "1.21.4".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .expect("the guest joins");
    let mut forged = TcpStream::connect(("127.0.0.1", guest.port()))
        .await
        .unwrap();
    forged.write_all(&login("Host_Player")).await.unwrap();
    let mut byte = [0u8; 1];
    let closed = timeout(Duration::from_secs(10), forged.read(&mut byte)).await;
    assert!(matches!(closed, Ok(Ok(0) | Err(_))), "{closed:?}");
    assert!(
        timeout(Duration::from_millis(500), connections.recv())
            .await
            .is_err(),
        "another's nick never reaches the game"
    );
    drop(forged);
    assert!(eventually(|| lock(&fake.world).open_admissions() == 0).await);

    // Under the member's own nick the login reaches the game's listener.
    let mut game = TcpStream::connect(("127.0.0.1", guest.port()))
        .await
        .unwrap();
    let sent = login("Guest_One");
    game.write_all(&sent).await.unwrap();
    let mut at_listener = timeout(Duration::from_secs(10), connections.recv())
        .await
        .expect("the login reaches the game")
        .unwrap();
    // First the line that tells the mod it is the member, from this launcher.
    let key = requested(&share)["key"].as_str().unwrap().to_owned();
    let line = read_mark(&mut at_listener).await;
    assert_eq!(mark::verify(&key, &line).as_deref(), Some("Guest_One"));
    let mut seen = vec![0u8; sent.len()];
    at_listener.read_exact(&mut seen).await.unwrap();
    assert_eq!(seen, sent);
    assert!(*lock(&guests) >= 1);
    assert_eq!(host.status().players, ["Guest_One"]);

    // The host leaves the world: hosting ends and the guest is cut off.
    server.saw(false, &[], u64::MAX);
    assert!(eventually(|| host.ended() == Some(Ending::ServerExited)).await);
    assert!(eventually(|| !guest.connected()).await);
}

#[test]
fn the_games_menus_get_the_button_only_where_the_world_opens() {
    assert_eq!(super::menu_buttons(0), None);
    assert_eq!(super::menu_buttons(8), Some("pause,lan"));
}

#[test]
fn a_phone_hosts_as_many_friends_as_its_tier_held_in_the_lab() {
    use crate::smooth::Tier;
    let big = Some(12 * 1024);
    let eight = Some(7_600);
    let small = Some(5_600);
    assert_eq!(super::phone_guests(Tier::Strong, big), 3);
    assert_eq!(super::phone_guests(Tier::Middle, eight), 2);
    // Light by a slow processor with memory enough: one friend; short of memory: none.
    assert_eq!(super::phone_guests(Tier::Light, eight), 1);
    assert_eq!(super::phone_guests(Tier::Light, small), 0);
    assert_eq!(super::phone_guests(Tier::Light, None), 0);
    // Never more than the mod lets through its door.
    for tier in [Tier::Strong, Tier::Middle, Tier::Light] {
        for mib in [None, small, eight, big] {
            assert!(super::phone_guests(tier, mib) <= super::MAX_PLAYERS);
        }
    }
}

#[test]
fn a_recycled_nick_finds_nothing_of_another_member_in_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let share = channel::make_folder(dir.path()).unwrap();
    let game = dir.path().join("game");
    let save = game.join("saves/New World");
    std::fs::create_dir_all(save.join("playerdata")).unwrap();
    let record = dir.path().join("record/players.json");
    let key = mark::Key::new().unwrap();
    let requests = Arc::new(Requests::new(share.clone(), "New World".into(), 0, key));
    let server = SoloServer::new(
        requests,
        nick("Host_Player"),
        40_001,
        PROTOCOL,
        Box::new(|| {}),
    )
    .with_players(game.clone(), save.clone(), record);
    let (a, b) = (
        "0b9d0c1e-6a5c-4c8f-9a39-1f3c1a1b2c3d",
        "1c8e1d2f-7b6d-4d9a-8b4a-2a4d2b2c3d4e",
    );
    let vic = nick("Vic_Dummy");
    let file = save
        .join("playerdata")
        .join(format!("{}.dat", vic.offline_uuid().hyphenated()));
    server.admitted(a, &vic).unwrap();
    std::fs::write(&file, "A's things").unwrap();
    // A renamed; B took the nick and is let in: A's files are set aside first.
    server.admitted(b, &vic).unwrap();
    assert!(!file.exists());
    // A link the game put in its save is refused, not followed.
    #[cfg(unix)]
    {
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::remove_dir_all(save.join("playerdata")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, save.join("playerdata")).unwrap();
        assert!(server.admitted(a, &nick("New_Vic")).is_err());
    }
}

/// Mods on their way to the catalog are looked at again while their run plays; not
/// while the world is open, nor once each of them came or was found nowhere.
#[test]
fn mods_on_their_way_are_looked_at_again() {
    use crate::worlds::pack::MissingState;
    let of = |state| vec![MissingMod::of("handmade.jar", state)];
    let mut inner = Inner {
        seen: Some(Seen {
            instance: InstanceId::generate(),
            run: "run".to_owned(),
            reach: Reach::Linked,
            share: None,
            game: None,
        }),
        ..Inner::default()
    };
    inner.found_missing("run", of(MissingState::Searching));
    let now = Instant::now();
    assert!(inner.missing_due(now).is_none(), "just looked at");
    let later = now + LOOK_AGAIN;
    assert_eq!(
        inner.missing_due(later),
        Some(("run".to_owned(), of(MissingState::Searching)))
    );
    assert!(inner.missing_due(later).is_none(), "one look at a time");
    let later = later + LOOK_AGAIN;
    inner.opening = true;
    assert!(inner.missing_due(later).is_none(), "it opens");
    inner.opening = false;
    for state in [MissingState::Ready, MissingState::NotFound] {
        inner.missing = Some(("run".to_owned(), of(state)));
        assert!(inner.missing_due(later).is_none(), "{state:?}");
    }
    inner.missing = Some(("another run".to_owned(), of(MissingState::Checking)));
    assert!(inner.missing_due(later).is_none());
}
