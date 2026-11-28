//! Debug builds on a phone only: the phone lab's tunnel test (stage 7).
//! The play test writes `lab-tunnel-target`
//! beside the launcher's log with the port of a world server the phone reaches on
//! 127.0.0.1 (the runner computer's, through `adb reverse`) and that server's protocol.
//! This then does on the phone what a friend's world does: a host endpoint forwards to
//! that server, a guest endpoint of its own connects to it over the phone's network
//! (iroh, no relay: the relay lets in only the worlds service's keys) and a guest
//! listener takes the game. It writes `lab-tunnel` with the listener's port and what
//! the phone's network gave: its DNS (the relay's name through the resolver the tunnel
//! uses) and the relay's own answer over HTTPS. The game then joins `127.0.0.1:<port>`.
//! Fixed words and numbers only.

#![cfg_attr(not(target_os = "android"), allow(dead_code))] // the tests build it on computers too

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::EndpointId;

use crate::error::LauncherError;
use crate::install::service::BoxFuture;
use crate::tunnel::endpoint::{self, Reach};
use crate::tunnel::frame::{ALPN, AdmissionRequest, Refusal};
use crate::tunnel::guest::{
    self, Grant, GuestListener, RoomStatus, StatusSnapshot, Target, Tickets,
};
use crate::tunnel::host::{self, Admit, Admitted, TunnelHost};
use crate::worlds::identity::Nick;

const TARGET: &str = "lab-tunnel-target";
const RESULT: &str = "lab-tunnel";
const EVERY: Duration = Duration::from_secs(1);
const CONNECT: Duration = Duration::from_secs(30);
const LOOKUP: Duration = Duration::from_secs(10);
/// The most a target file may be.
const MOST: u64 = 64;

/// What the play test asked for: `target <port> protocol <number>`.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    port: u16,
    protocol: i32,
}

fn parse(text: &str) -> Option<Asked> {
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    let ["target", port, "protocol", protocol] = words.as_slice() else {
        return None;
    };
    let digits = |w: &str| !w.is_empty() && w.len() <= 5 && w.bytes().all(|b| b.is_ascii_digit());
    if !digits(port) || !digits(protocol) {
        return None;
    }
    let port: u16 = port.parse().ok().filter(|p| *p >= 1024)?;
    let protocol: i32 = protocol
        .parse()
        .ok()
        .filter(|p| (47..=10_000).contains(p))?;
    Some(Asked { port, protocol })
}

/// A running tunnel: dropping it closes the listener, the host and both endpoints.
pub struct Open {
    pub port: u16,
    _listener: GuestListener,
    _host: TunnelHost,
    _endpoints: (iroh::Endpoint, iroh::Endpoint),
}

/// Opens a tunnel from a guest listener to the world server on 127.0.0.1:`server_port`,
/// as a friend's world does, for the player `nick`.
async fn open(
    reach: Reach,
    server_port: u16,
    protocol: i32,
    nick: Nick,
) -> Result<Open, &'static str> {
    let host_endpoint = endpoint::bind(reach.clone(), true)
        .await
        .map_err(|_| "no host endpoint")?;
    let mut address = host_endpoint.addr();
    // The phone's own addresses come once its interfaces were read.
    let waited = Instant::now();
    while address.ip_addrs().next().is_none() && waited.elapsed() < CONNECT {
        tokio::time::sleep(Duration::from_millis(250)).await;
        address = host_endpoint.addr();
    }
    if address.ip_addrs().next().is_none() {
        return Err("the host endpoint has no address");
    }
    // A fresh secret ticket each time: the host endpoint listens on the phone's network,
    // and the player's name alone is easy to guess.
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|_| "no random ticket")?;
    let ticket: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    let tunnel = host::serve(
        vec![host_endpoint.clone()],
        Arc::new(Member {
            nick: nick.clone(),
            ticket: ticket.clone(),
        }) as Arc<dyn Admit>,
        server_port,
        protocol,
    );
    let guest_endpoint = endpoint::bind(reach, false)
        .await
        .map_err(|_| "no guest endpoint")?;
    let connection = tokio::time::timeout(CONNECT, guest_endpoint.connect(address, ALPN))
        .await
        .map_err(|_| "the tunnel did not connect in time")?
        .map_err(|_| "the tunnel did not connect")?;
    let listener = guest::listen(Target {
        connection: Arc::new(std::sync::Mutex::new(connection)),
        nick: nick.clone(),
        version_name: "lab".into(),
        tickets: Arc::new(Ticket(ticket)),
        status: Arc::new(Status),
    })
    .await
    .map_err(|_| "no guest listener")?;
    Ok(Open {
        port: listener.port(),
        _listener: listener,
        _host: tunnel,
        _endpoints: (host_endpoint, guest_endpoint),
    })
}

/// The one member: the player, let in by this tunnel's own ticket.
struct Member {
    nick: Nick,
    ticket: String,
}

impl Admit for Member {
    fn admit<'a>(
        &'a self,
        _peer: EndpointId,
        request: &'a AdmissionRequest,
    ) -> BoxFuture<'a, Result<Admitted, Refusal>> {
        Box::pin(async move {
            let same = request.ticket.len() == self.ticket.len()
                && request
                    .ticket
                    .bytes()
                    .zip(self.ticket.bytes())
                    .fold(0u8, |diff, (a, b)| diff | (a ^ b))
                    == 0;
            if !same {
                return Err(Refusal::TicketInvalid);
            }
            Ok(Admitted {
                connection_id: "lab".into(),
                nick: self.nick.clone(),
            })
        })
    }

    fn released(&self, _connection_id: &str) {}
}

struct Ticket(String);

impl Tickets for Ticket {
    fn ticket(&self) -> BoxFuture<'_, Result<Grant, LauncherError>> {
        Box::pin(async move {
            Ok(Grant {
                ticket: self.0.clone(),
                session_id: "lab".into(),
                host_epoch: "1".into(),
            })
        })
    }
}

struct Status;

impl RoomStatus for Status {
    fn snapshot(&self) -> Option<StatusSnapshot> {
        Some(StatusSnapshot {
            observed_at: Instant::now(),
            name: "lab".into(),
            online: 0,
            max: 8,
        })
    }
}

/// What the phone's network gave for the relay: its name through the tunnel's own
/// resolver, and its answer over HTTPS.
async fn network(app_version: &str) -> String {
    let relays = crate::worlds::relays::default_list();
    let dns = match relays
        .first()
        .and_then(|relay| relay.url.host_str().map(str::to_owned))
    {
        Some(name) => match endpoint::resolver().lookup_ipv4_ipv6(name, LOOKUP).await {
            Ok(found) => {
                let (v4, v6) = found.fold((0, 0), |(v4, v6), ip| {
                    if ip.is_ipv4() {
                        (v4 + 1, v6)
                    } else {
                        (v4, v6 + 1)
                    }
                });
                if v4 + v6 > 0 {
                    format!("ok v4 {v4} v6 {v6}")
                } else {
                    "empty".to_owned()
                }
            }
            Err(_) => "failed".to_owned(),
        },
        None => "no relay".to_owned(),
    };
    let answered = match crate::worlds::relays::RelayTimes::new(app_version) {
        Ok(times) => times.times(&relays).await.len(),
        Err(_) => 0,
    };
    // Why a relay did not answer, in the network layer's fixed words.
    let why = match relays.first() {
        Some(relay) if answered == 0 => format!(" ({})", why_not(app_version, relay).await),
        _ => String::new(),
    };
    format!("dns {dns} relay {answered} of {}{why}", relays.len())
}

/// One request to the relay's `/ping` as the relay times ask it, with more time: what
/// failed, as fixed words.
async fn why_not(app_version: &str, relay: &crate::worlds::relays::Relay) -> String {
    let client = reqwest::Client::builder()
        .no_gzip()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .user_agent(format!("Launcher/{app_version}"))
        .build();
    let Ok(client) = client else {
        return "no client".to_owned();
    };
    let ping = format!("{}/ping", relay.url.as_str().trim_end_matches('/'));
    let started = Instant::now();
    match client.get(&ping).send().await {
        Ok(answer) => format!(
            "status {} in {} ms",
            answer.status().as_u16(),
            started.elapsed().as_millis()
        ),
        Err(error) => format!(
            "{} after {} ms",
            crate::net::transport_cause(&error),
            started.elapsed().as_millis()
        ),
    }
}

fn read_target(logs: &Path) -> Option<Asked> {
    let path = logs.join(TARGET);
    let size = std::fs::metadata(&path).ok()?.len();
    let text = (size <= MOST)
        .then(|| std::fs::read_to_string(&path).ok())
        .flatten();
    let _ = std::fs::remove_file(&path);
    text.as_deref().and_then(parse)
}

/// Waits for the play test's target and keeps the tunnel open until the launcher ends.
pub fn start(logs: PathBuf, app_version: String) {
    tauri::async_runtime::spawn(async move {
        let mut kept: Option<Open> = None;
        loop {
            tokio::time::sleep(EVERY).await;
            let Some(asked) = read_target(&logs) else {
                continue;
            };
            // A new target replaces the tunnel before it.
            drop(kept.take());
            let net = network(&app_version).await;
            let nick = Nick::parse(crate::launch::notoken::DEFAULT_NAME);
            let text = match nick {
                Ok(nick) => match open(
                    Reach::Network(iroh::RelayMode::Disabled),
                    asked.port,
                    asked.protocol,
                    nick,
                )
                .await
                {
                    Ok(open) => {
                        let line = format!("ready {} {net}\n", open.port);
                        kept = Some(open);
                        line
                    }
                    Err(why) => format!("failed {why}; {net}\n"),
                },
                Err(_) => format!("failed no player name; {net}\n"),
            };
            let _ = std::fs::write(logs.join(RESULT), text);
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::worlds::protocol::{write_packet, write_string, write_varint};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn only_a_plain_target_is_read() {
        assert_eq!(
            parse("target 25601 protocol 769\n"),
            Some(Asked {
                port: 25601,
                protocol: 769
            })
        );
        for junk in [
            "",
            "target 25601",
            "target 80 protocol 769",
            "target 70000 protocol 769",
            "target 25601 protocol 12",
            "target 25601 protocol 769 extra",
            "target +25601 protocol 769",
            "target 25601 protocol -769",
            "host 25601 protocol 769",
        ] {
            assert_eq!(parse(junk), None, "{junk:?} was read");
        }
    }

    #[test]
    fn a_large_or_junk_target_file_is_taken_away_unread() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(TARGET),
            "target 25601 protocol 769 ".repeat(9),
        )
        .unwrap();
        assert_eq!(read_target(dir.path()), None);
        assert!(!dir.path().join(TARGET).exists());
        std::fs::write(dir.path().join(TARGET), "target 25601 protocol 769").unwrap();
        assert_eq!(read_target(dir.path()).map(|a| a.port), Some(25601));
    }

    /// The game's handshake and Login Start for 1.21.4 (protocol 769).
    fn login(nick: &Nick, port: u16) -> Vec<u8> {
        let mut body = Vec::new();
        write_varint(&mut body, 769);
        write_string(&mut body, "127.0.0.1");
        body.extend_from_slice(&port.to_be_bytes());
        write_varint(&mut body, 2);
        let mut wire = Vec::new();
        write_packet(&mut wire, 0x00, &body).unwrap();
        let mut body = Vec::new();
        write_string(&mut body, nick.as_str());
        body.extend_from_slice(nick.offline_uuid().as_bytes());
        write_packet(&mut wire, 0x00, &body).unwrap();
        wire
    }

    #[tokio::test]
    async fn the_player_reaches_the_server_through_the_tunnel_and_another_name_does_not() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server_port = server.local_addr().unwrap().port();
        let nick = Nick::parse(crate::launch::notoken::DEFAULT_NAME).unwrap();
        let open = open(Reach::Loopback, server_port, 769, nick.clone())
            .await
            .unwrap();
        let wire = login(&nick, open.port);
        let mut game = tokio::net::TcpStream::connect(("127.0.0.1", open.port))
            .await
            .unwrap();
        game.write_all(&wire).await.unwrap();
        let (mut world, _) = tokio::time::timeout(Duration::from_secs(20), server.accept())
            .await
            .unwrap()
            .unwrap();
        let mut got = vec![0u8; wire.len()];
        world.read_exact(&mut got).await.unwrap();
        assert_eq!(got, wire);
        world.write_all(b"world").await.unwrap();
        let mut answer = [0u8; 5];
        game.read_exact(&mut answer).await.unwrap();
        assert_eq!(&answer, b"world");

        // A guest endpoint with a guessed ticket (the player's name) is refused.
        let guessed = Member {
            nick: nick.clone(),
            ticket: "f".repeat(64),
        };
        let request = AdmissionRequest {
            protocol_version: 1,
            request_id: "r".into(),
            ticket: nick.as_str().to_owned(),
            session_id: "lab".into(),
            expected_host_epoch: "1".into(),
            service: crate::tunnel::frame::Service::Gameplay,
        };
        let peer = iroh::SecretKey::generate().public();
        assert_eq!(
            guessed.admit(peer, &request).await,
            Err(Refusal::TicketInvalid)
        );

        // Another player's login never reaches the server.
        let other = Nick::parse("Someone_Else").unwrap();
        let mut stranger = tokio::net::TcpStream::connect(("127.0.0.1", open.port))
            .await
            .unwrap();
        stranger.write_all(&login(&other, open.port)).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(3), server.accept())
                .await
                .is_err()
        );
    }
}
