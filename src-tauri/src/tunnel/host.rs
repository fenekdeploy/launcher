//! The host's side of the tunnel (ADAPTATION A3, spec 07).
//!
//! Every stream starts unadmitted: it gets an admission frame within ten
//! seconds or is reset, and only four per connection and 64 in total may wait
//! at once. The frame's ticket is checked by [`Admit`] (the worlds service
//! consumes it and names the member). Then the stream must carry a login of
//! exactly that member's nick, also within ten seconds; a status ping or any
//! other name closes it. Only after that does the host open its fixed local
//! connection to the world server, replay the bytes it read, and bridge.
//! A guest never chooses a destination.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use tokio::net::TcpStream;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::bridge;
use super::frame::{
    AdmissionRequest, AdmissionResponse, PROTOCOL_VERSION, Refusal, read_frame, write_frame,
};
use super::handshake::{self, Classified, MAX_PREFIX};
use crate::install::service::BoxFuture;
use crate::sync::lock;
use crate::worlds::identity::Nick;
use crate::worlds::joining::{PathKind, path_of, rtt_of};

pub const ADMISSION_DEADLINE: Duration = Duration::from_secs(10);
pub const LOGIN_DEADLINE: Duration = Duration::from_secs(10);
/// A ticket check that takes longer is refused as unavailable.
pub const CHECK_DEADLINE: Duration = Duration::from_secs(15);
pub const UNADMITTED_PER_CONNECTION: usize = 4;
pub const UNADMITTED_TOTAL: usize = 64;
/// Connections being set up or holding no admitted stream yet are bounded
/// too, since anyone can make new endpoint keys.
pub const CONNECTIONS_TOTAL: usize = 128;

/// Stream reset code for a refused or failed admission.
pub const RESET_REFUSED: u32 = 2;
/// Close code of a connection that let no one play for [`IDLE_CONNECTION`]:
/// the guest opens a new one, without telling the player, when it is needed.
pub const CLOSE_IDLE: u32 = 3;
/// Close code of every connection when the host lost its session with the service
/// while its world still runs: it is opening the room again, and guests wait for it.
pub const CLOSE_REOPENING: u32 = 4;
/// How long a connection may stay with no admitted stream. Each holds one of
/// [`CONNECTIONS_TOTAL`], which computers that never play must not keep.
pub const IDLE_CONNECTION: Duration = Duration::from_secs(10 * 60);
/// How often an idle connection is looked at.
const IDLE_CHECK: Duration = Duration::from_secs(30);

/// The member a ticket admits, with the host's own id for this connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    pub connection_id: String,
    pub nick: Nick,
}

/// Ticket checking and slot accounting, provided by the room (W5, W7).
pub trait Admit: Send + Sync + 'static {
    fn admit<'a>(
        &'a self,
        peer: EndpointId,
        request: &'a AdmissionRequest,
    ) -> BoxFuture<'a, Result<Admitted, Refusal>>;

    /// The admitted stream ended, or its login was refused.
    fn released(&self, connection_id: &str);

    /// The admission `connection_id` was revoked after [`Admit::admit`]
    /// let it in. Asked once its stream can be cut: a revocation that came
    /// before is found here, one after it cuts the stream.
    fn revoked(&self, _connection_id: &str) -> bool {
        false
    }

    /// Bytes sent to the world server ahead of the guest's own on this
    /// member's connection (the mark line of a single-player world).
    fn mark(&self, _nick: &Nick) -> Option<Vec<u8>> {
        None
    }
}

/// A running tunnel host; dropping it stops accepting.
pub struct TunnelHost {
    accept: Vec<JoinHandle<()>>,
    shared: Arc<Shared>,
}

impl TunnelHost {
    /// How the guest computer `peer` reaches this one now, while connected.
    pub fn path(&self, peer: &EndpointId) -> Option<PathKind> {
        path_of(&self.connection(peer)?)
    }

    /// The round trip to the guest computer `peer` on the path in use.
    pub fn rtt(&self, peer: &EndpointId) -> Option<Duration> {
        rtt_of(&self.connection(peer)?)
    }

    /// Cuts the admitted stream `connection_id` off the world server: its
    /// connection to the server closes, so the game drops that player even if
    /// it never takes them off its list. False when no such stream runs.
    pub fn cut(&self, connection_id: &str) -> bool {
        match lock(&self.shared.streams).get(connection_id) {
            Some(cut) => {
                cut.notify_one();
                true
            }
            None => false,
        }
    }

    /// Closes every guest's connection with `code`, so each knows why.
    pub fn close_all(&self, code: u32, reason: &[u8]) {
        for (_, connection) in lock(&self.shared.connections).values() {
            connection.close(VarInt::from_u32(code), reason);
        }
    }

    fn connection(&self, peer: &EndpointId) -> Option<Connection> {
        lock(&self.shared.connections)
            .get(peer)
            .map(|(_, c)| c.clone())
    }
}

impl Drop for TunnelHost {
    fn drop(&mut self) {
        for accept in &self.accept {
            accept.abort();
        }
    }
}

struct Shared {
    admit: Arc<dyn Admit>,
    /// The world server's port now; 0 while it restarts.
    server_port: Arc<AtomicU16>,
    protocol: i32,
    unadmitted: Arc<Semaphore>,
    /// The newest connection of each computer, with its number; as many as
    /// [`CONNECTIONS_TOTAL`].
    connections: Mutex<HashMap<EndpointId, (u64, Connection)>>,
    /// How to cut each bridged stream, by its admission's connection ID.
    streams: Mutex<HashMap<String, Arc<Notify>>>,
}

/// Accepts tunnel connections on `endpoints` (the host's endpoint on each
/// relay) and forwards admitted logins to the world server on
/// 127.0.0.1:`server_port`. The bounds hold for all of them together.
pub fn serve(
    endpoints: Vec<Endpoint>,
    admit: Arc<dyn Admit>,
    server_port: u16,
    protocol: i32,
) -> TunnelHost {
    serve_moving(
        endpoints,
        admit,
        Arc::new(AtomicU16::new(server_port)),
        protocol,
    )
}

/// [`serve`] in front of a server whose port changes when it restarts:
/// each login goes to the port `server_port` holds then, and none while it
/// holds 0.
pub fn serve_moving(
    endpoints: Vec<Endpoint>,
    admit: Arc<dyn Admit>,
    server_port: Arc<AtomicU16>,
    protocol: i32,
) -> TunnelHost {
    let shared = Arc::new(Shared {
        admit,
        server_port,
        protocol,
        unadmitted: Arc::new(Semaphore::new(UNADMITTED_TOTAL)),
        connections: Mutex::new(HashMap::new()),
        streams: Mutex::new(HashMap::new()),
    });
    let connections = Arc::new(Semaphore::new(CONNECTIONS_TOTAL));
    let accept = endpoints
        .into_iter()
        .map(|endpoint| {
            let (accepting, connections) = (Arc::clone(&shared), Arc::clone(&connections));
            tokio::spawn(async move {
                while let Some(incoming) = endpoint.accept().await {
                    let Ok(permit) = Arc::clone(&connections).try_acquire_owned() else {
                        incoming.refuse();
                        continue;
                    };
                    let shared = Arc::clone(&accepting);
                    tokio::spawn(async move {
                        let Ok(Ok(connection)) = timeout(ADMISSION_DEADLINE, incoming).await else {
                            return;
                        };
                        serve_connection(connection, shared, permit).await;
                    });
                }
            })
        })
        .collect();
    TunnelHost { accept, shared }
}

async fn serve_connection(
    connection: Connection,
    shared: Arc<Shared>,
    _slot: OwnedSemaphorePermit,
) {
    static NUMBERS: AtomicU64 = AtomicU64::new(0);
    let (peer, number) = (
        connection.remote_id(),
        NUMBERS.fetch_add(1, Ordering::Relaxed),
    );
    lock(&shared.connections).insert(peer, (number, connection.clone()));
    let per_connection = Arc::new(Semaphore::new(UNADMITTED_PER_CONNECTION));
    let used = Arc::new(Use::default());
    let mut check = tokio::time::interval(IDLE_CHECK);
    loop {
        let accepted = tokio::select! {
            accepted = connection.accept_bi() => accepted,
            _ = check.tick() => {
                if used.idle_for() >= IDLE_CONNECTION {
                    connection.close(VarInt::from_u32(CLOSE_IDLE), b"idle");
                    break;
                }
                continue;
            }
        };
        let Ok((mut send, mut recv)) = accepted else {
            break;
        };
        let permits = (
            Arc::clone(&per_connection).try_acquire_owned(),
            Arc::clone(&shared.unadmitted).try_acquire_owned(),
        );
        let (Ok(local), Ok(global)) = permits else {
            refuse_stream(&mut send, &mut recv);
            continue;
        };
        let (shared, used) = (Arc::clone(&shared), Arc::clone(&used));
        tokio::spawn(async move {
            serve_stream(send, recv, peer, &shared, &used, (local, global)).await;
        });
    }
    // A newer connection of the same computer stays.
    let mut connections = lock(&shared.connections);
    if connections.get(&peer).is_some_and(|(n, _)| *n == number) {
        connections.remove(&peer);
    }
}

/// The admitted streams a connection carries now, and since when it carries
/// none.
struct Use {
    streams: Mutex<(usize, Instant)>,
}

impl Default for Use {
    fn default() -> Self {
        Self {
            streams: Mutex::new((0, Instant::now())),
        }
    }
}

impl Use {
    fn idle_for(&self) -> Duration {
        let streams = lock(&self.streams);
        if streams.0 > 0 {
            Duration::ZERO
        } else {
            streams.1.elapsed()
        }
    }

    fn began(&self) {
        lock(&self.streams).0 += 1;
    }

    fn ended(&self) {
        let mut streams = lock(&self.streams);
        streams.0 = streams.0.saturating_sub(1);
        if streams.0 == 0 {
            streams.1 = Instant::now();
        }
    }
}

fn refuse_stream(send: &mut SendStream, recv: &mut RecvStream) {
    let _ = send.reset(VarInt::from_u32(RESET_REFUSED));
    let _ = recv.stop(VarInt::from_u32(RESET_REFUSED));
}

async fn answer(send: &mut SendStream, request_id: &str, refusal: Option<Refusal>) -> bool {
    let response = AdmissionResponse {
        protocol_version: PROTOCOL_VERSION,
        request_id: request_id.to_owned(),
        accepted: refusal.is_none(),
        refusal,
    };
    write_frame(send, &response).await.is_ok()
}

/// Reads the login from the admitted stream: the bytes read so far, or `None`
/// when it is not a login of `expected` from a client of the server's
/// `protocol`.
async fn read_login(recv: &mut RecvStream, protocol: i32, expected: &Nick) -> Option<Vec<u8>> {
    let mut buffer = Vec::with_capacity(512);
    let mut chunk = [0u8; 1024];
    loop {
        match handshake::classify(&buffer, Some(protocol)) {
            Ok(Classified::NeedMore) => {}
            Ok(Classified::Login { nick, .. }) if nick == *expected => return Some(buffer),
            // A status ping, another name or junk never reaches the server.
            _ => return None,
        }
        let room = MAX_PREFIX.saturating_sub(buffer.len()).min(chunk.len());
        let read = recv.read(&mut chunk[..room]).await.ok()??;
        buffer.extend_from_slice(&chunk[..read]);
    }
}

async fn serve_stream(
    mut send: SendStream,
    mut recv: RecvStream,
    peer: EndpointId,
    shared: &Shared,
    used: &Use,
    unadmitted: (OwnedSemaphorePermit, OwnedSemaphorePermit),
) {
    let request = match timeout(
        ADMISSION_DEADLINE,
        read_frame::<AdmissionRequest>(&mut recv),
    )
    .await
    {
        Ok(Ok(request)) if request.validate().is_ok() => request,
        _ => {
            // Finish rather than reset, so the refusal is delivered.
            let _ = answer(&mut send, "unknown", Some(Refusal::BadFrame)).await;
            let _ = send.finish();
            let _ = recv.stop(VarInt::from_u32(RESET_REFUSED));
            return;
        }
    };
    let admitted = match timeout(CHECK_DEADLINE, shared.admit.admit(peer, &request)).await {
        Ok(Ok(admitted)) => admitted,
        Ok(Err(refusal)) => {
            let _ = answer(&mut send, &request.request_id, Some(refusal)).await;
            let _ = send.finish();
            return;
        }
        Err(_) => {
            let _ = answer(&mut send, &request.request_id, Some(Refusal::Unavailable)).await;
            let _ = send.finish();
            return;
        }
    };
    // Registered at once, so a revocation from here on cuts the stream even
    // before it is bridged, and one before is found just below; the guard
    // releases the admission however this ends.
    let cut = Arc::new(Notify::new());
    lock(&shared.streams).insert(admitted.connection_id.clone(), Arc::clone(&cut));
    used.began();
    let _admitted = Bridged {
        shared,
        used,
        connection_id: &admitted.connection_id,
    };
    // Revoked between the admission and the line above, its cut found no
    // stream: refused here instead.
    if shared.admit.revoked(&admitted.connection_id) {
        let _ = answer(&mut send, &request.request_id, Some(Refusal::NotMember)).await;
        let _ = send.finish();
        return;
    }
    let Some(budget) = bridge::reserve() else {
        let _ = answer(&mut send, &request.request_id, Some(Refusal::HostBusy)).await;
        let _ = send.finish();
        return;
    };
    if !answer(&mut send, &request.request_id, None).await {
        return;
    }
    let login = tokio::select! {
        login = timeout(
            LOGIN_DEADLINE,
            read_login(&mut recv, shared.protocol, &admitted.nick),
        ) => login.ok().flatten(),
        () = cut.notified() => None,
    };
    let Some(prefix) = login else {
        refuse_stream(&mut send, &mut recv);
        return;
    };
    drop(unadmitted);
    let port = shared.server_port.load(Ordering::Acquire);
    if port == 0 {
        refuse_stream(&mut send, &mut recv);
        return;
    }
    let Ok(server) = TcpStream::connect(("127.0.0.1", port)).await else {
        refuse_stream(&mut send, &mut recv);
        return;
    };
    let mut first = shared.admit.mark(&admitted.nick).unwrap_or_default();
    first.extend_from_slice(&prefix);
    // A revoked admission is cut here, whatever the world server does.
    tokio::select! {
        _ = bridge::run(server, send, recv, &first, false, budget) => {}
        () = cut.notified() => {}
    }
}

/// An admitted stream while it is served: its cut is forgotten and its
/// admission released when it ends, also when its task is dropped.
struct Bridged<'a> {
    shared: &'a Shared,
    used: &'a Use,
    connection_id: &'a str,
}

impl Drop for Bridged<'_> {
    fn drop(&mut self) {
        lock(&self.shared.streams).remove(self.connection_id);
        self.shared.admit.released(self.connection_id);
        self.used.ended();
    }
}
