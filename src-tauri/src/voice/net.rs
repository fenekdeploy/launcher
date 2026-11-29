//! The call's connections: one iroh endpoint with a fresh key per
//! call, and a QUIC connection to each friend in it, straight or through the
//! relay. Only the keys friends.lapi.sh lists for the call get in; between
//! two, the one with the smaller key dials, so each pair has one connection.
//! Sound goes as datagrams: a late frame is worth nothing, so none is sent
//! again.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointAddr, EndpointId};
use tokio::task::JoinHandle;

use super::frame::ALPN;
use crate::sync::lock;
use crate::worlds::joining::{PathKind, path_of, rtt_of};

/// A dial that fails is tried again after this.
const REDIAL: Duration = Duration::from_secs(2);
/// A connection must be up within this.
const DIAL_DEADLINE: Duration = Duration::from_secs(15);
/// Largest datagram taken from a friend.
const MAX_DATAGRAM: usize = 1500;
/// Connections not yet known to be a friend's in the call; more are refused.
const PENDING: usize = super::SEATS * 2;

/// Where a friend's datagrams go: their account and the bytes.
pub type Sink = Arc<dyn Fn(&str, &[u8]) + Send + Sync>;
/// How to reach a key: through our relay in the call, its own addresses in
/// tests.
pub type AddrOf = Arc<dyn Fn(EndpointId) -> EndpointAddr + Send + Sync>;

struct Shared {
    endpoint: Endpoint,
    addr_of: AddrOf,
    sink: Sink,
    /// The keys in the call now and whose they are.
    allowed: Mutex<HashMap<EndpointId, String>>,
    connections: Mutex<HashMap<EndpointId, Connection>>,
    dialing: Mutex<HashSet<EndpointId>>,
}

pub struct Mesh {
    shared: Arc<Shared>,
    accept: JoinHandle<()>,
}

impl Drop for Mesh {
    /// A mesh dropped without `close` stops taking calls all the same.
    fn drop(&mut self) {
        self.accept.abort();
    }
}

impl Mesh {
    pub fn start(endpoint: Endpoint, addr_of: AddrOf, sink: Sink) -> Self {
        let shared = Arc::new(Shared {
            endpoint,
            addr_of,
            sink,
            allowed: Mutex::new(HashMap::new()),
            connections: Mutex::new(HashMap::new()),
            dialing: Mutex::new(HashSet::new()),
        });
        let accepting = Arc::clone(&shared);
        let pending = Arc::new(tokio::sync::Semaphore::new(PENDING));
        let accept = tokio::spawn(async move {
            while let Some(incoming) = accepting.endpoint.accept().await {
                let Ok(permit) = Arc::clone(&pending).try_acquire_owned() else {
                    incoming.refuse();
                    continue;
                };
                let shared = Arc::clone(&accepting);
                tokio::spawn(async move {
                    let Ok(Ok(connection)) = tokio::time::timeout(DIAL_DEADLINE, incoming).await
                    else {
                        return;
                    };
                    let peer = connection.remote_id();
                    let theirs = lock(&shared.allowed).contains_key(&peer);
                    if !theirs || connection.alpn() != ALPN {
                        connection.close(1u32.into(), b"not in the call");
                        return;
                    }
                    drop(permit);
                    serve(&shared, connection).await;
                });
            }
        });
        Self { shared, accept }
    }

    pub fn id(&self) -> EndpointId {
        self.shared.endpoint.id()
    }

    /// The friends in the call now, by key. Those gone are hung up on;
    /// those new are dialed, by the side with the smaller key.
    pub fn set_peers(&self, peers: HashMap<EndpointId, String>) {
        let me = self.id();
        let peers: HashMap<EndpointId, String> =
            peers.into_iter().filter(|(key, _)| *key != me).collect();
        {
            // Held while the connections are pruned, as `serve` holds it while it
            // adds one: a friend let in just before is never kept after this.
            let mut allowed = lock(&self.shared.allowed);
            *allowed = peers.clone();
            lock(&self.shared.connections).retain(|key, connection| {
                let keep = peers.contains_key(key);
                if !keep {
                    connection.close(0u32.into(), b"left the call");
                }
                keep
            });
        }
        for key in peers.keys().filter(|key| me < **key) {
            if !lock(&self.shared.dialing).insert(*key) {
                continue;
            }
            let (shared, key) = (Arc::clone(&self.shared), *key);
            tokio::spawn(async move {
                dial(&shared, key).await;
                lock(&shared.dialing).remove(&key);
            });
        }
    }

    /// What the call thread sends with.
    pub fn sender(&self) -> Sender {
        Sender(Arc::clone(&self.shared))
    }

    pub async fn close(self) {
        self.accept.abort();
        let connections: Vec<Connection> = {
            let mut allowed = lock(&self.shared.allowed);
            allowed.clear();
            lock(&self.shared.connections)
                .drain()
                .map(|(_, c)| c)
                .collect()
        };
        for connection in connections {
            connection.close(0u32.into(), b"left the call");
        }
        self.shared.endpoint.close().await;
    }
}

/// How one friend is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub path: PathKind,
    /// Straight paths open now, chosen or not.
    pub ip_paths: usize,
    pub rtt: Option<Duration>,
    pub packets_out: u64,
    pub bytes_out: u64,
    pub packets_in: u64,
    pub bytes_in: u64,
}

/// Sends frames to the friends connected; it holds no task of its own.
#[derive(Clone)]
pub struct Sender(Arc<Shared>);

impl Sender {
    /// Sends one frame to everyone connected who is in the call.
    pub fn send(&self, wire: Vec<u8>) {
        let wire = Bytes::from(wire);
        let allowed = lock(&self.0.allowed);
        for (_, connection) in lock(&self.0.connections)
            .iter()
            .filter(|(key, _)| allowed.contains_key(*key))
        {
            let _ = connection.send_datagram(wire.clone());
        }
    }

    /// Each friend connected now: the path, its round trip and the QUIC
    /// totals so far (the live test reads them).
    pub fn links(&self) -> HashMap<String, Link> {
        let allowed = lock(&self.0.allowed).clone();
        lock(&self.0.connections)
            .iter()
            .filter_map(|(key, connection)| {
                let stats = connection.stats();
                let link = Link {
                    path: path_of(connection)?,
                    ip_paths: connection.paths().iter().filter(|p| p.is_ip()).count(),
                    rtt: rtt_of(connection),
                    packets_out: stats.udp_tx.datagrams,
                    bytes_out: stats.udp_tx.bytes,
                    packets_in: stats.udp_rx.datagrams,
                    bytes_in: stats.udp_rx.bytes,
                };
                Some((allowed.get(key)?.clone(), link))
            })
            .collect()
    }

    /// Each friend connected now and how.
    pub fn paths(&self) -> HashMap<String, PathKind> {
        let allowed = lock(&self.0.allowed).clone();
        lock(&self.0.connections)
            .iter()
            .filter_map(|(key, connection)| Some((allowed.get(key)?.clone(), path_of(connection)?)))
            .collect()
    }
}

/// Dials `key` while it is in the call and not connected.
async fn dial(shared: &Arc<Shared>, key: EndpointId) {
    loop {
        if !lock(&shared.allowed).contains_key(&key) {
            return;
        }
        let connected = lock(&shared.connections)
            .get(&key)
            .is_some_and(|c| c.close_reason().is_none());
        if !connected {
            let addr = (shared.addr_of)(key);
            let dialed =
                tokio::time::timeout(DIAL_DEADLINE, shared.endpoint.connect(addr, ALPN)).await;
            if let Ok(Ok(connection)) = dialed {
                let shared = Arc::clone(shared);
                tokio::spawn(async move { serve(&shared, connection).await });
            }
        }
        tokio::time::sleep(REDIAL).await;
    }
}

/// Reads a friend's datagrams until the connection ends.
async fn serve(shared: &Arc<Shared>, connection: Connection) {
    let peer = connection.remote_id();
    // The check and the insert in one step under `allowed` (always taken before
    // `connections`): a friend taken out of the call between them stays out.
    let account = {
        let allowed = lock(&shared.allowed);
        let Some(account) = allowed.get(&peer).cloned() else {
            drop(allowed);
            connection.close(1u32.into(), b"not in the call");
            return;
        };
        if let Some(old) = lock(&shared.connections).insert(peer, connection.clone()) {
            old.close(0u32.into(), b"replaced");
        }
        account
    };
    while let Ok(datagram) = connection.read_datagram().await {
        if datagram.len() <= MAX_DATAGRAM {
            (shared.sink)(&account, &datagram);
        }
    }
    let mut connections = lock(&shared.connections);
    if connections
        .get(&peer)
        .is_some_and(|c| c.stable_id() == connection.stable_id())
    {
        connections.remove(&peer);
    }
}
