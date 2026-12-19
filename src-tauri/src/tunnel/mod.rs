//! The tunnel between a guest's game and a host's world server (ADAPTATION
//! A3, A5, spec 07): iroh connections carrying one bidirectional stream per
//! game connection, admitted by a ticket and the player's login name.

pub mod bridge;
pub mod door;
pub mod endpoint;
pub mod frame;
pub mod guest;
pub mod handshake;
pub mod host;
pub mod peer;

#[cfg(test)]
mod tests;

/// The next connection to a loopback listener. A failed accept never ends the
/// listener: a connection reset before it was taken is skipped, and a shortage
/// (too many open files) waits a moment, so a burst of connections cannot shut
/// the player's port for good.
pub(crate) async fn accept(
    listener: &tokio::net::TcpListener,
) -> (tokio::net::TcpStream, std::net::SocketAddr) {
    loop {
        match listener.accept().await {
            Ok(accepted) => return accepted,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
        }
    }
}
