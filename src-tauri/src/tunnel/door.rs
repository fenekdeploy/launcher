//! The host's door: the way the host's own game, and nothing else on this
//! computer, reaches its hosted world server.
//!
//! Loopback is shared by every user of a computer, and the world server knows
//! players only by nick. So the game is not pointed at the server's port but at
//! this listener on 127.0.0.1. Each connection is classified within five seconds
//! from at most 8 KiB, and whose program is at its other end is asked before a
//! byte goes on: only the player's own programs are let through, a server-list
//! ping as the launcher's own (`*`), a login only under the host's nick. Then the
//! connection to the server starts with the line `first` makes for it (the
//! world server's mark), and the bytes read so far follow, exactly once.

use std::net::Ipv4Addr;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::guest::{CLASSIFY_DEADLINE, PENDING_PER_LISTENER};
use super::handshake::{self, Classified, MAX_PREFIX};
use super::peer::{self, Owner};
use crate::worlds::identity::Nick;

/// Who a server-list ping is from, for [`First`].
pub const PING: &str = "*";

/// The bytes that open a connection to the world server for `who` (the
/// host's nick, or [`PING`]); `None` when none can be made now, and the
/// connection is closed.
pub type First = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// What a door lets through, to where.
pub struct Way {
    /// The world server's port now; 0 while it is not running. A restart may
    /// move it, the door stays.
    pub server_port: Arc<dyn Fn() -> u16 + Send + Sync>,
    /// The only nick a login may have: the host's own.
    pub nick: Nick,
    pub first: First,
}

/// An open door; dropping it closes the listener (running connections end
/// with their game).
pub struct Door {
    port: u16,
    accept: JoinHandle<()>,
}

impl Door {
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.accept.abort();
    }
}

/// What a connection at the door is let do.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pass {
    /// On to the server as `who`, with the bytes read so far.
    As(String),
    Shut,
}

/// The rule, apart from the lookups: a ping or the host's own login, from one
/// of the player's own programs. A program the lookup cannot place is shut out
/// as another user's is.
fn pass(classified: &Classified, owner: Owner, nick: &Nick) -> Pass {
    if owner != Owner::Ours {
        return Pass::Shut;
    }
    match classified {
        Classified::Status { .. } => Pass::As(PING.to_owned()),
        Classified::Login { nick: login, .. } if login == nick => Pass::As(nick.as_str().into()),
        _ => Pass::Shut,
    }
}

pub async fn open(way: Way) -> std::io::Result<Door> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let way = Arc::new(way);
    let pending = Arc::new(Semaphore::new(PENDING_PER_LISTENER));
    let accept = tokio::spawn(async move {
        loop {
            let (socket, peer) = super::accept(&listener).await;
            // The player's game connects from 127.0.0.1; any other loopback
            // address (all of 127.0.0.0/8 reaches this listener) is another
            // user's program, which the owner lookups would not recognise.
            if peer.ip() != std::net::IpAddr::V4(Ipv4Addr::LOCALHOST) {
                drop(socket);
                continue;
            }
            // Limits apply before any per-connection work.
            let Ok(permit) = Arc::clone(&pending).try_acquire_owned() else {
                drop(socket);
                continue;
            };
            let way = Arc::clone(&way);
            tokio::spawn(async move {
                let classified = timeout(CLASSIFY_DEADLINE, classify(socket)).await;
                let Ok(Some((socket, buffer, classified))) = classified else {
                    return;
                };
                let owner = tokio::task::spawn_blocking(move || peer::owner(peer.port(), port))
                    .await
                    .unwrap_or(Owner::Unknown);
                drop(permit);
                if let Pass::As(who) = pass(&classified, owner, &way.nick) {
                    go_on(socket, &buffer, &who, &way).await;
                }
            });
        }
    });
    Ok(Door { port, accept })
}

/// Reads until the first packets say what the connection is; the server
/// checks the game version.
async fn classify(mut socket: TcpStream) -> Option<(TcpStream, Vec<u8>, Classified)> {
    let mut buffer = Vec::with_capacity(512);
    let mut chunk = [0u8; 1024];
    loop {
        match handshake::classify(&buffer, None) {
            Ok(Classified::NeedMore) => {}
            Ok(found) => return Some((socket, buffer, found)),
            Err(_) => return None,
        }
        let room = MAX_PREFIX.saturating_sub(buffer.len()).min(chunk.len());
        let read = socket.read(&mut chunk[..room]).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

/// Connects to the server and carries the connection both ways until one
/// side closes.
async fn go_on(mut game: TcpStream, read: &[u8], who: &str, way: &Way) {
    let port = (way.server_port)();
    if port == 0 {
        return;
    }
    let Some(mut first) = (way.first)(who) else {
        return;
    };
    let Ok(mut server) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await else {
        return;
    };
    let _ = server.set_nodelay(true);
    let _ = game.set_nodelay(true);
    first.extend_from_slice(read);
    if server.write_all(&first).await.is_err() {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut game, &mut server).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tunnel::handshake::tests::{handshake, login_start};
    use std::time::Duration;

    fn nick(text: &str) -> Nick {
        Nick::parse(text).unwrap()
    }

    #[test]
    fn only_the_players_own_ping_and_login_pass() {
        let host = nick("Host_1");
        let ping = Classified::Status {
            protocol: 774,
            consumed: 1,
        };
        let own = Classified::Login {
            nick: host.clone(),
            consumed: 1,
        };
        let member = Classified::Login {
            nick: nick("Friend"),
            consumed: 1,
        };
        assert_eq!(pass(&ping, Owner::Ours, &host), Pass::As(PING.into()));
        assert_eq!(pass(&own, Owner::Ours, &host), Pass::As("Host_1".into()));
        // A member plays through the tunnel, never from this computer.
        assert_eq!(pass(&member, Owner::Ours, &host), Pass::Shut);
        for owner in [Owner::Other, Owner::Unknown] {
            for classified in [&ping, &own, &member] {
                assert_eq!(pass(classified, owner, &host), Pass::Shut, "{owner:?}");
            }
        }
    }

    /// A stand-in world server that hands each connection's first bytes over.
    async fn server() -> (u16, tokio::sync::mpsc::Receiver<Vec<u8>>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let tx = tx.clone();
                tokio::spawn(async move {
                    let mut got = vec![0u8; 4096];
                    let read = socket.read(&mut got).await.unwrap_or(0);
                    got.truncate(read);
                    let _ = tx.send(got).await;
                });
            }
        });
        (port, rx)
    }

    #[tokio::test]
    async fn the_hosts_own_login_reaches_the_server_after_its_mark() {
        let (server_port, mut seen) = server().await;
        let door = open(Way {
            server_port: Arc::new(move || server_port),
            nick: nick("Host_1"),
            first: Arc::new(|who: &str| Some(format!("mark {who}\n").into_bytes())),
        })
        .await
        .unwrap();
        let port = door.port();
        let send = |bytes: Vec<u8>| async move {
            let mut game = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                .await
                .unwrap();
            game.write_all(&bytes).await.unwrap();
            game
        };
        let mut wire = handshake(774, 2);
        wire.extend(login_start("Host_1"));
        let _game = send(wire.clone()).await;
        let got = tokio::time::timeout(Duration::from_secs(10), seen.recv())
            .await
            .expect("the server is reached")
            .unwrap();
        let mut expected = b"mark Host_1\n".to_vec();
        expected.extend_from_slice(&wire);
        assert_eq!(got, expected);

        // A member's nick from this computer, and junk, never reach the server.
        let mut member = handshake(774, 2);
        member.extend(login_start("Friend"));
        let _member = send(member).await;
        let _junk = send(vec![0xFE, 0x01, 0xFA]).await;
        assert!(
            tokio::time::timeout(Duration::from_millis(1500), seen.recv())
                .await
                .is_err()
        );
    }
}
