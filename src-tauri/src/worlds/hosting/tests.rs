//! A host and a guest on loopback through the real tunnel, with the fake
//! worlds service and a stand-in world server.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::*;
use crate::auth::vault::MemoryStore;
use crate::secrets::SecretString;
use crate::tunnel::endpoint::{Reach, bind};
use crate::tunnel::handshake::tests::{handshake, login_start};
use crate::worlds::fake_service::{self, Fake, ROOM};
use crate::worlds::joining::{self, Route, Visit};
use crate::worlds::service::Token;

const HOST: &str = "11111111-1111-4111-8111-111111111111";
const GUEST: &str = "22222222-2222-4222-8222-222222222222";
const STRANGER: &str = "33333333-3333-4333-8333-333333333333";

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

/// A world server that takes connections and remembers what it was told.
struct TestServer {
    port: u16,
    told: Mutex<Vec<String>>,
    running: Mutex<bool>,
    players: Mutex<u32>,
    /// What the server says of a kicked player still being in: `None` when it
    /// cannot tell.
    stays: Mutex<Option<bool>>,
    /// The guests the last look at the operators named.
    guests: Mutex<Option<Vec<String>>>,
    restarting: Mutex<bool>,
}

impl WorldServer for TestServer {
    fn port(&self) -> u16 {
        self.port
    }
    fn protocol(&self) -> i32 {
        767
    }
    fn running(&self) -> bool {
        *lock(&self.running) || *lock(&self.restarting)
    }
    fn restarting(&self) -> bool {
        *lock(&self.restarting)
    }
    fn players(&self) -> u32 {
        *lock(&self.players)
    }
    fn set_members(&self, members: &[Nick]) -> LauncherResult<()> {
        let names: Vec<&str> = members.iter().map(Nick::as_str).collect();
        lock(&self.told).push(format!("whitelist {}", names.join(",")));
        Ok(())
    }
    fn kick(&self, nick: &Nick) -> LauncherResult<()> {
        lock(&self.told).push(format!("kick {}", nick.as_str()));
        Ok(())
    }
    fn admitted(&self, account: &str, nick: &Nick) -> LauncherResult<()> {
        lock(&self.told).push(format!("admitted {account} {}", nick.as_str()));
        Ok(())
    }
    fn has_player(&self, _nick: &Nick) -> Option<bool> {
        *lock(&self.stays)
    }
    fn operators(&self, guests: &BTreeSet<Nick>) {
        *lock(&self.guests) = Some(guests.iter().map(|n| n.as_str().to_owned()).collect());
    }
}

impl TestServer {
    fn told(&self) -> Vec<String> {
        lock(&self.told).clone()
    }
}

async fn test_server() -> (Arc<TestServer>, mpsc::Receiver<TcpStream>) {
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
    let server = Arc::new(TestServer {
        port,
        told: Mutex::new(Vec::new()),
        running: Mutex::new(true),
        players: Mutex::new(0),
        stays: Mutex::new(None),
        guests: Mutex::new(None),
        restarting: Mutex::new(false),
    });
    (server, connections)
}

fn loopback() -> Rebind {
    Arc::new(|| Box::pin(async { Ok(gates(bind(Reach::Loopback, true).await?)) }))
}

/// One gate on loopback, without a relay.
fn gates(endpoint: Endpoint) -> Vec<Gate> {
    vec![Gate {
        endpoint,
        relay: None,
        rtt_ms: None,
    }]
}

fn login(name: &str) -> Vec<u8> {
    let mut wire = handshake(767, 2);
    wire.extend(login_start(name));
    wire
}

// Up to 30 s: a busy CI machine can miss a reconnect and wait out the 2 s
// and 4 s backoff before the next one. True results return at once.
async fn eventually(mut check: impl FnMut() -> bool) -> bool {
    for _ in 0..300 {
        if check() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_plays_in_the_hosts_world_until_removed() {
    let fake =
        fake_service::start(&[(HOST, "Host_Player", true), (GUEST, "Guest_One", false)]).await;
    let (server, mut connections) = test_server().await;
    let host_endpoint = bind(Reach::Loopback, true).await.unwrap();
    let host_address = host_endpoint.addr();
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(host_endpoint),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .expect("hosting starts");
    assert_eq!(
        server.told().first().map(String::as_str),
        Some("whitelist Guest_One,Host_Player"),
        "the whitelist is set before the first guest"
    );

    // The guest joins and its game logs in through the tunnel.
    let guest_client = client(&fake, GUEST);
    let room = guest_client.room(ROOM).await.unwrap();
    let guest = joining::join(
        Arc::clone(&guest_client),
        bind(Reach::Loopback, false).await.unwrap(),
        Visit {
            room: &room,
            nick: Nick::parse("Guest_One").unwrap(),
            route: Route::Known(host_address.clone()),
            version_name: "1.21.1".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .expect("the guest joins");
    let mut game = TcpStream::connect(("127.0.0.1", guest.port()))
        .await
        .unwrap();
    let sent = login("Guest_One");
    game.write_all(&sent).await.unwrap();
    let mut at_server = timeout(Duration::from_secs(10), connections.recv())
        .await
        .expect("the login reaches the server")
        .unwrap();
    let mut seen = vec![0u8; sent.len()];
    at_server.read_exact(&mut seen).await.unwrap();
    assert_eq!(seen, sent);
    assert!(
        server
            .told()
            .contains(&format!("admitted {GUEST} Guest_One"))
    );
    assert_eq!(host.status().players, ["Guest_One"]);
    assert_eq!(lock(&fake.world).open_admissions(), 1);
    // Each renewal brings the operators in step with the admitted guests.
    assert!(
        eventually(|| lock(&server.guests).as_deref() == Some(&["Guest_One".to_owned()][..])).await
    );
    // The renewals tell the service how many play, the host's game included.
    *lock(&server.players) = 2;
    assert!(eventually(|| lock(&fake.world).reported_players == Some(2)).await);
    // On loopback there is no relay: the game data goes directly.
    assert_eq!(guest.path(), Some(joining::PathKind::Direct));
    // The service hears the guest's ping and that they play past the relay.
    assert!(eventually(|| !lock(&fake.world).reported_guests.is_empty()).await);
    let told = lock(&fake.world).reported_guests.clone();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["id"], lock(&fake.world).admissions[0].id.as_str());
    assert_eq!(told[0]["direct"], true);
    assert!(told[0]["ms"].as_u64().is_some_and(|ms| ms <= 10_000));

    // A second game of the same account is refused: one place per account.
    let mut second = TcpStream::connect(("127.0.0.1", guest.port()))
        .await
        .unwrap();
    second.write_all(&login("Guest_One")).await.unwrap();
    let mut byte = [0u8; 1];
    let closed = timeout(Duration::from_secs(10), second.read(&mut byte)).await;
    assert!(matches!(closed, Ok(Ok(0) | Err(_))), "{closed:?}");
    assert!(
        timeout(Duration::from_millis(500), connections.recv())
            .await
            .is_err()
    );
    assert_eq!(guest.refused(), Some(Some(Refusal::AlreadyConnected)));

    // The member is removed: the next renewal kicks them, updates the
    // whitelist and cuts their stream off the server whatever the server
    // does; their place is released when their connection ends.
    lock(&fake.world).remove(GUEST);
    assert!(eventually(|| server.told().contains(&"kick Guest_One".to_owned())).await);
    assert!(server.told().contains(&"whitelist Host_Player".to_owned()));
    let mut rest = [0u8; 64];
    let cut = timeout(Duration::from_secs(10), at_server.read(&mut rest)).await;
    assert!(matches!(cut, Ok(Ok(0) | Err(_))), "{cut:?}");
    drop(at_server);
    drop(game);
    assert!(eventually(|| lock(&fake.world).open_admissions() == 0).await);
    assert!(eventually(|| host.status().players.is_empty()).await);
    assert!(eventually(|| lock(&server.guests).as_ref().is_some_and(Vec::is_empty)).await);

    // Stopping ends the session at the service and cuts the tunnel.
    host.stop().await;
    assert!(lock(&fake.world).session.as_ref().unwrap().3);
    assert!(eventually(|| !guest.connected()).await);
    assert_eq!(host.ended(), Some(Ending::Stopped));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_member_still_in_the_world_ends_hosting() {
    let fake =
        fake_service::start(&[(HOST, "Host_Player", true), (GUEST, "Guest_One", false)]).await;
    let (server, mut connections) = test_server().await;
    let host_endpoint = bind(Reach::Loopback, true).await.unwrap();
    let host_address = host_endpoint.addr();
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(host_endpoint),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .expect("hosting starts");
    let guest_client = client(&fake, GUEST);
    let room = guest_client.room(ROOM).await.unwrap();
    let guest = joining::join(
        Arc::clone(&guest_client),
        bind(Reach::Loopback, false).await.unwrap(),
        Visit {
            room: &room,
            nick: Nick::parse("Guest_One").unwrap(),
            route: Route::Known(host_address),
            version_name: "1.21.1".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .expect("the guest joins");
    let mut game = TcpStream::connect(("127.0.0.1", guest.port()))
        .await
        .unwrap();
    game.write_all(&login("Guest_One")).await.unwrap();
    let _at_server = timeout(Duration::from_secs(10), connections.recv())
        .await
        .expect("the login reaches the server")
        .unwrap();

    // The server keeps the player after the kick (a mod that missed the
    // request): hosting ends and the service hears it.
    *lock(&server.stays) = Some(true);
    lock(&fake.world).remove(GUEST);
    assert!(eventually(|| server.told().contains(&"kick Guest_One".to_owned())).await);
    assert!(eventually(|| host.ended() == Some(Ending::GuestStayed)).await);
    assert!(eventually(|| lock(&fake.world).session.as_ref().is_some_and(|s| s.3)).await);
    assert!(eventually(|| !guest.connected()).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_get_no_ticket_and_lost_sessions_end_hosting() {
    let fake =
        fake_service::start(&[(HOST, "Host_Player", true), (STRANGER, "Stranger", false)]).await;
    lock(&fake.world).remove(STRANGER);
    let (server, _connections) = test_server().await;
    let host_endpoint = bind(Reach::Loopback, true).await.unwrap();
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(host_endpoint),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .unwrap();

    let stranger = client(&fake, STRANGER);
    let endpoint = bind(Reach::Loopback, false).await.unwrap();
    let refused = stranger
        .ticket(ROOM, &endpoint.id().to_string(), &Default::default())
        .await
        .unwrap_err();
    assert_eq!(refused, Problem::NotMember);

    // Another start of the room elsewhere supersedes this one.
    lock(&fake.world).session.as_mut().unwrap().3 = true;
    assert!(eventually(|| host.ended() == Some(Ending::SessionLost)).await);

    // A server that exits ends hosting too.
    let fake = fake_service::start(&[(HOST, "Host_Player", true)]).await;
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(bind(Reach::Loopback, true).await.unwrap()),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .unwrap();
    *lock(&server.running) = false;
    assert!(eventually(|| host.ended() == Some(Ending::ServerExited)).await);
    assert!(
        eventually(|| lock(&fake.world).session.as_ref().unwrap().3).await,
        "told the service"
    );
}

#[test]
fn refusals_follow_the_service() {
    assert_eq!(refusal_of(Problem::TicketInvalid), Refusal::TicketInvalid);
    assert_eq!(refusal_of(Problem::Banned), Refusal::NotMember);
    assert_eq!(
        refusal_of(Problem::AlreadyConnected),
        Refusal::AlreadyConnected
    );
    assert_eq!(refusal_of(Problem::RoomFull), Refusal::RoomFull);
    assert_eq!(refusal_of(Problem::SessionEnded), Refusal::WrongSession);
    assert_eq!(refusal_of(Problem::Network), Refusal::Unavailable);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_plays_again_after_quitting_the_game() {
    let fake =
        fake_service::start(&[(HOST, "Host_Player", true), (GUEST, "Guest_One", false)]).await;
    let (server, mut connections) = test_server().await;
    let host_endpoint = bind(Reach::Loopback, true).await.unwrap();
    let host_address = host_endpoint.addr();
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(host_endpoint),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .expect("hosting starts");
    let guest_client = client(&fake, GUEST);
    let room = guest_client.room(ROOM).await.unwrap();
    let guest = joining::join(
        Arc::clone(&guest_client),
        bind(Reach::Loopback, false).await.unwrap(),
        Visit {
            room: &room,
            nick: Nick::parse("Guest_One").unwrap(),
            route: Route::Known(host_address.clone()),
            version_name: "1.21.1".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .expect("the guest joins");

    for round in 0..3 {
        let mut game = TcpStream::connect(("127.0.0.1", guest.port()))
            .await
            .unwrap();
        let sent = login("Guest_One");
        game.write_all(&sent).await.unwrap();
        let mut at_server = timeout(Duration::from_secs(10), connections.recv())
            .await
            .unwrap_or_else(|_| panic!("login {round} reaches the server"))
            .unwrap();
        let mut seen = vec![0u8; sent.len()];
        at_server.read_exact(&mut seen).await.unwrap();
        assert_eq!(seen, sent);
        // The player quits: the game closes its socket, then the server.
        drop(game);
        drop(at_server);
        assert!(eventually(|| lock(&fake.world).open_admissions() == 0).await);
        assert!(guest.connected(), "round {round}: the tunnel stays");
        // Longer than the tunnel's idle timeout would allow without keep-alive.
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(guest.connected(), "round {round}: still there");
        if round == 1 {
            // The network drops: the tunnel comes back by itself.
            guest.cut();
            assert!(eventually(|| !guest.connected()).await);
            assert!(eventually(|| guest.connected() && !guest.reconnecting()).await);
        }
    }
    // The host closes the world: the guest stops trying.
    host.stop().await;
    assert!(eventually(|| guest.gave_up()).await);
    assert!(!guest.connected());
}

/// The network went away for both sides at once: the guest, back first, hears that no one
/// hosts the room, and still gives the host its time to open it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_guests_own_time_offline_does_not_count_against_the_host() {
    let fake =
        fake_service::start(&[(HOST, "Host_Player", true), (GUEST, "Guest_One", false)]).await;
    let (server, _connections) = test_server().await;
    let host_endpoint = bind(Reach::Loopback, true).await.unwrap();
    let host_address = host_endpoint.addr();
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(host_endpoint),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .unwrap();
    let guest_client = client(&fake, GUEST);
    let room = guest_client.room(ROOM).await.unwrap();
    let guest = joining::join(
        Arc::clone(&guest_client),
        bind(Reach::Loopback, false).await.unwrap(),
        Visit {
            room: &room,
            nick: Nick::parse("Guest_One").unwrap(),
            route: Route::Known(host_address),
            version_name: "1.21.1".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .unwrap();

    lock(&fake.world).stalled = true;
    guest.cut();
    assert!(eventually(|| guest.reconnecting()).await);
    // Longer than the host's time, which the guest spends without the service.
    tokio::time::sleep(joining::HOST_GRACE * 2).await;
    drop(host);
    let asked = |world: &fake_service::World| {
        world
            .calls
            .iter()
            .filter(|call| call.ends_with("/tickets"))
            .count()
    };
    let before = {
        let mut world = lock(&fake.world);
        world.session.as_mut().unwrap().3 = true;
        world.stalled = false;
        asked(&world)
    };
    assert!(eventually(|| asked(&lock(&fake.world)) > before).await);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!guest.gave_up(), "the host gets its time from now on");
    assert!(
        eventually(|| guest.gave_up()).await,
        "and the guest ends once it is over"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lapsed_lease_cuts_guests_off_and_opens_a_new_session() {
    let fake =
        fake_service::start(&[(HOST, "Host_Player", true), (GUEST, "Guest_One", false)]).await;
    let (server, _connections) = test_server().await;
    let host_endpoint = bind(Reach::Loopback, true).await.unwrap();
    let host_address = host_endpoint.addr();
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(host_endpoint),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .unwrap();
    let first = host.status().session;
    let guest_client = client(&fake, GUEST);
    let room = guest_client.room(ROOM).await.unwrap();
    let guest = joining::join(
        Arc::clone(&guest_client),
        bind(Reach::Loopback, false).await.unwrap(),
        Visit {
            room: &room,
            nick: Nick::parse("Guest_One").unwrap(),
            route: Route::Known(host_address.clone()),
            version_name: "1.21.1".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .unwrap();
    assert!(guest.connected());

    // The service stops answering: the lease runs out on this computer's
    // clocks, not on a late answer, and the guest is cut off.
    lock(&fake.world).stalled = true;
    assert!(eventually(|| host.status().reopening).await);
    assert_eq!(host.ended(), None, "the world keeps running");
    assert!(eventually(|| !guest.connected()).await);
    // The world is opening again: the guest's game waits, it is not told closed.
    assert_eq!(guest.rejoin_state(), crate::worlds::rejoin::State::Away);

    // Back again: a new session on a fresh endpoint, never the lapsed one.
    lock(&fake.world).stalled = false;
    assert!(eventually(|| !host.status().reopening).await);
    assert_eq!(host.ended(), None);
    assert_ne!(host.status().session, first);
    assert_ne!(host.endpoint().id(), host_address.id);
    let live = lock(&fake.world).session.clone().unwrap();
    assert_eq!(live.0, host.status().session);
    assert_eq!(live.2, host.endpoint().id().to_string());

    // A new guest reaches the new endpoint.
    let again = joining::join(
        Arc::clone(&guest_client),
        bind(Reach::Loopback, false).await.unwrap(),
        Visit {
            room: &guest_client.room(ROOM).await.unwrap(),
            nick: Nick::parse("Guest_One").unwrap(),
            route: Route::Known(host.endpoint().addr()),
            version_name: "1.21.1".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .expect("the guest joins the new session");
    assert!(again.connected());
    host.stop().await;
    assert_eq!(host.ended(), Some(Ending::Stopped));
}

#[tokio::test(flavor = "multi_thread")]
async fn hosting_stopped_while_reopening_stays_stopped() {
    let fake = fake_service::start(&[(HOST, "Host_Player", true)]).await;
    let (server, _connections) = test_server().await;
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(bind(Reach::Loopback, true).await.unwrap()),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .unwrap();
    lock(&fake.world).stalled = true;
    assert!(eventually(|| host.status().reopening).await);
    host.stop().await;
    assert_eq!(host.ended(), Some(Ending::Stopped));
    lock(&fake.world).stalled = false;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        host.ended(),
        Some(Ending::Stopped),
        "no session after a stop"
    );
    assert!(!host.status().reopening);

    // A server that exits while the service is away ends hosting too.
    let fake = fake_service::start(&[(HOST, "Host_Player", true)]).await;
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(bind(Reach::Loopback, true).await.unwrap()),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .unwrap();
    lock(&fake.world).stalled = true;
    assert!(eventually(|| host.status().reopening).await);
    *lock(&server.running) = false;
    assert!(eventually(|| host.ended() == Some(Ending::ServerExited)).await);
}

#[test]
fn a_lease_counts_on_both_clocks_and_fails_closed() {
    assert!(Granted::now().left() > LEASE / 2);
    // The computer slept: the wall clock moved on, the monotonic one did not.
    let slept = Granted {
        at: Instant::now(),
        wall: SystemTime::now() - Duration::from_secs(3600),
    };
    assert_eq!(slept.left(), Duration::ZERO);
    // The clock was turned back.
    let turned = Granted {
        at: Instant::now(),
        wall: SystemTime::now() + Duration::from_secs(60),
    };
    assert_eq!(turned.left(), Duration::ZERO);
    // A small correction is not a lapse.
    let corrected = Granted {
        at: Instant::now(),
        wall: SystemTime::now() + Duration::from_millis(500),
    };
    assert!(corrected.left() > Duration::ZERO);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_comes_in_through_the_gate_the_service_names() {
    let fake =
        fake_service::start(&[(HOST, "Host_Player", true), (GUEST, "Guest_One", false)]).await;
    let (server, mut connections) = test_server().await;
    let first = bind(Reach::Loopback, true).await.unwrap();
    let second = bind(Reach::Loopback, true).await.unwrap();
    let (first_key, second_key) = (first.id().to_string(), second.id().to_string());
    let second_address = second.addr();
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        vec![
            Gate {
                endpoint: first,
                relay: Some("https://relay.lapi.sh".into()),
                rtt_ms: Some(20),
            },
            Gate {
                endpoint: second,
                relay: Some("https://relay-asia.lapi.sh".into()),
                rtt_ms: None,
            },
        ],
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .expect("hosting starts");
    // The service hears of both gates; the session is named by the first.
    {
        let world = lock(&fake.world);
        assert_eq!(world.session.as_ref().unwrap().2, first_key);
        assert_eq!(
            world.gates,
            [
                serde_json::json!({"relay": "https://relay.lapi.sh", "endpoint": first_key, "rttMs": 20}),
                serde_json::json!({"relay": "https://relay-asia.lapi.sh", "endpoint": second_key}),
            ]
        );
    }

    // The service sends the guest to the second gate: its game plays there.
    lock(&fake.world).ticket_gate = Some(1);
    let guest_client = client(&fake, GUEST);
    let room = guest_client.room(ROOM).await.unwrap();
    let guest = joining::join(
        Arc::clone(&guest_client),
        bind(Reach::Loopback, false).await.unwrap(),
        Visit {
            room: &room,
            nick: Nick::parse("Guest_One").unwrap(),
            route: Route::Known(second_address),
            version_name: "1.21.1".into(),
        },
        Arc::new(|| {}),
    )
    .await
    .expect("the guest joins through the second gate");
    let mut game = TcpStream::connect(("127.0.0.1", guest.port()))
        .await
        .unwrap();
    let sent = login("Guest_One");
    game.write_all(&sent).await.unwrap();
    let mut at_server = timeout(Duration::from_secs(10), connections.recv())
        .await
        .expect("the login reaches the server")
        .unwrap();
    let mut seen = vec![0u8; sent.len()];
    at_server.read_exact(&mut seen).await.unwrap();
    assert_eq!(seen, sent);
    assert_eq!(host.status().players, ["Guest_One"]);
    assert!(eventually(|| host.status().pings.contains_key("Guest_One")).await);

    // A guest who would host with a much smaller largest ping is named; a
    // small gain is not.
    lock(&fake.world).best_host = Some((Some(0), 120, 190));
    let named = Some(BetterHost {
        nick: "Guest_One".into(),
        worst_ms: 120,
        now_ms: 190,
    });
    assert!(eventually(|| host.status().better_host == named).await);
    lock(&fake.world).best_host = Some((Some(0), 180, 190));
    assert!(eventually(|| host.status().better_host.is_none()).await);
    lock(&fake.world).best_host = Some((None, 90, 90));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(host.status().better_host, None, "the host itself is best");

    drop(at_server);
    drop(game);
    host.stop().await;
    guest.leave().await;
}

#[test]
fn advancements_go_to_the_feed_named_where_the_title_is_known() {
    use super::super::host::Made;
    use super::super::output::AdvancementKind;
    let made = |nick: &str, kind, title: &str| Made {
        nick: Nick::parse(nick).unwrap(),
        kind,
        title: title.to_owned(),
    };
    let names = Names {
        by_title: HashMap::from([(
            "Diamonds!".to_owned(),
            "minecraft:story/mine_diamond".to_owned(),
        )]),
        local: BTreeMap::from([(
            "minecraft:story/mine_diamond".to_owned(),
            "Алмазы!".to_owned(),
        )]),
    };
    let sent = made_for_feed(
        vec![
            made("Steve", AdvancementKind::Advancement, "Diamonds!"),
            made("Alex", AdvancementKind::Goal, "A Modded Goal"),
        ],
        Some(&names),
    );
    assert_eq!(
        sent,
        [
            service::Advancement {
                nick: "Steve".into(),
                kind: "advancement",
                advancement: Some("minecraft:story/mine_diamond".into()),
                title: "Алмазы!".into(),
            },
            service::Advancement {
                nick: "Alex".into(),
                kind: "goal",
                advancement: None,
                title: "A Modded Goal".into(),
            },
        ]
    );
    let unnamed = made_for_feed(
        vec![made("Steve", AdvancementKind::Challenge, "Diamonds!")],
        None,
    );
    assert_eq!(unnamed[0].advancement, None);
    assert_eq!(unnamed[0].title, "Diamonds!");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_room_waits_for_a_restarting_server_and_the_service_hears_it() {
    let fake = fake_service::start(&[(HOST, "Host_Player", true)]).await;
    let (server, _connections) = test_server().await;
    let host = start(
        client(&fake, HOST),
        Arc::clone(&server) as Arc<dyn WorldServer>,
        gates(bind(Reach::Loopback, true).await.unwrap()),
        loopback(),
        ROOM,
        8,
        None,
        Arc::new(|| {}),
    )
    .await
    .unwrap();
    // The server crashed and another starts: the room stays.
    *lock(&server.restarting) = true;
    *lock(&server.running) = false;
    assert!(
        eventually(|| lock(&fake.world).reported_restarting == Some(true)).await,
        "the service hears the restart"
    );
    assert_eq!(host.ended(), None);
    assert!(!lock(&fake.world).session.as_ref().unwrap().3);
    // Back: the service hears it once, then nothing more is said.
    *lock(&server.running) = true;
    *lock(&server.restarting) = false;
    assert!(eventually(|| lock(&fake.world).reported_restarting == Some(false)).await);
    assert!(eventually(|| lock(&fake.world).reported_restarting.is_none()).await);
    assert_eq!(host.ended(), None);
    // A restart that does not happen ends the room with the server.
    *lock(&server.running) = false;
    assert!(eventually(|| host.ended() == Some(Ending::ServerExited)).await);
}
