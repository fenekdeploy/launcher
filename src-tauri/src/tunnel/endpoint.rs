//! Tunnel endpoints (ADAPTATION A5): iroh with our own relay and no public
//! discovery. Endpoint addresses travel only through the worlds API, so no
//! address lookup service is configured, and every room session gets a fresh
//! key, so an endpoint is never shared between rooms. The relay's name is
//! looked up with the system's nameservers only.

use std::time::Duration;

use iroh::dns::DnsResolver;
use iroh::endpoint::{
    Connection, ConnectionError, IdleTimeout, QuicTransportConfig, VarInt, presets,
};
use iroh::{Endpoint, RelayMode, SecretKey};

use super::frame::ALPN;
use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// QUIC buffers sized to the forwarding bounds (spec 07): the stream window
/// matches the per-direction cap, the connection window a few streams.
fn transport() -> LauncherResult<QuicTransportConfig> {
    let idle = IdleTimeout::try_from(Duration::from_secs(30)).map_err(|_| internal())?;
    Ok(QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(VarInt::from_u32(16))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .stream_receive_window(VarInt::from_u32(256 * 1024))
        .receive_window(VarInt::from_u32(4 * 1024 * 1024))
        .send_window(4 * 1024 * 1024)
        .keep_alive_interval(Duration::from_secs(5))
        .max_idle_timeout(Some(idle))
        .build())
}

/// The system's nameservers and nothing else. iroh's own default falls back
/// to public resolvers (Cloudflare, Google, Quad9) when the system ones do not
/// answer, which would tell them the relay's name.
fn dns() -> DnsResolver {
    DnsResolver::builder()
        .with_system_defaults()
        .disable_fallback()
        .build()
}

/// The resolver the tunnel looks the relay's name up with: the phone lab checks it.
#[cfg(any(test, all(debug_assertions, target_os = "android")))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn resolver() -> DnsResolver {
    dns()
}

fn internal() -> LauncherError {
    LauncherError::internal("Couldn’t set up the tunnel.")
}

/// The code a side closes a connection with when it lost the other one and means to go
/// on over a new connection.
pub const LOST: u32 = 3;

/// Whether the other side ended the connection on purpose. One that went silent, or was
/// closed with [`LOST`], may be made again.
pub fn hung_up(connection: &Connection) -> bool {
    match connection.close_reason() {
        Some(ConnectionError::ApplicationClosed(close)) => {
            close.error_code != VarInt::from_u32(LOST)
        }
        Some(ConnectionError::ConnectionClosed(_)) => true,
        _ => false,
    }
}

/// The pause before try `tried` (from 0) at making a lost connection again.
pub fn again_in(tried: u32) -> Duration {
    Duration::from_secs(1 << tried.min(3))
}

/// Where an endpoint may reach peers.
#[derive(Debug, Clone)]
pub enum Reach {
    /// Loopback only, no relay: tests and the host's own game.
    Loopback,
    /// Direct paths plus the given relays.
    Network(RelayMode),
    /// The given relays only: no IP transport is bound, so no direct
    /// candidate is ever offered or probed and peers see only the relay.
    RelayOnly(RelayMode),
    /// Direct paths only, IPv4 on this port (0 picks one): a computer that
    /// remembered phones find at home (stage 7).
    HomePort(u16),
}

/// Binds an endpoint with a fresh key. `accept` is true on the host, which
/// is the only side that accepts tunnel connections.
pub async fn bind(reach: Reach, accept: bool) -> LauncherResult<Endpoint> {
    bind_with(reach, accept, SecretKey::generate()).await
}

/// The same with a given key: the live relay test (`tests/live_relay.rs`),
/// whose keys the relay's allow list names before it starts.
pub async fn bind_with(reach: Reach, accept: bool, key: SecretKey) -> LauncherResult<Endpoint> {
    bind_for(reach, accept.then_some(ALPN), key).await
}

/// An endpoint that accepts connections of `alpn`, if given: the tunnel's,
/// or voice calls', which keep their own key per call.
pub async fn bind_for(
    reach: Reach,
    alpn: Option<&[u8]>,
    key: SecretKey,
) -> LauncherResult<Endpoint> {
    let mut builder = Endpoint::builder(presets::Minimal)
        .secret_key(key)
        .transport_config(transport()?)
        .dns_resolver(dns());
    if let Some(alpn) = alpn {
        builder = builder.alpns(vec![alpn.to_vec()]);
    }
    builder = match reach {
        Reach::Loopback => builder
            .relay_mode(RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")
            .map_err(|_| internal())?,
        Reach::Network(relays) => builder.relay_mode(relays),
        Reach::RelayOnly(relays) => builder.relay_mode(relays).clear_ip_transports(),
        Reach::HomePort(port) => builder
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr(std::net::SocketAddr::from(([0, 0, 0, 0], port)))
            .map_err(|_| internal())?,
    };
    builder.bind().await.map_err(|_| {
        LauncherError::new(
            ErrorCode::NetworkError,
            "Couldn’t connect to the world on this computer.",
        )
    })
}
