//! `friends-shot/1`: how a friend's launcher asks the sender's for a shot.
//! On one bidirectional stream the friend sends the shot's 32-byte SHA-256;
//! the sender answers one byte, 1 when it has the shot and may give it,
//! then its length as 8 bytes big-endian and the bytes, or 0 and nothing.
//! The friend reads no more than the message's size says.

use std::time::Duration;

use iroh::endpoint::Connection;
use tokio::io::AsyncWriteExt;

pub const ALPN: &[u8] = b"friends-shot/1";
/// Streams one connection may open: a friend fetching a few shots at once.
pub const STREAMS_PER_CONNECTION: usize = 4;
/// The whole of one shot must arrive within this (16 MiB through the relay).
pub const TRANSFER_DEADLINE: Duration = Duration::from_secs(180);
/// The sender waits this long for the request.
const ASK_DEADLINE: Duration = Duration::from_secs(10);

const HERE: u8 = 1;
const NOT_HERE: u8 = 0;

/// The connection broke, timed out or answered something it should not.
#[derive(Debug, PartialEq, Eq)]
pub struct Broken;

/// Asks the sender for the shot with `hash`: its bytes, `None` when it does
/// not give it, `Err` when the connection broke or it answered more than
/// `max` bytes.
pub async fn ask(
    connection: &Connection,
    hash: [u8; 32],
    max: u64,
) -> Result<Option<Vec<u8>>, Broken> {
    let exchange = async {
        let (mut send, mut recv) = connection.open_bi().await.map_err(|_| Broken)?;
        send.write_all(&hash).await.map_err(|_| Broken)?;
        send.finish().map_err(|_| Broken)?;
        let mut status = [0u8; 1];
        recv.read_exact(&mut status).await.map_err(|_| Broken)?;
        match status[0] {
            NOT_HERE => return Ok(None),
            HERE => {}
            _ => return Err(Broken),
        }
        let mut length = [0u8; 8];
        recv.read_exact(&mut length).await.map_err(|_| Broken)?;
        let length = u64::from_be_bytes(length);
        if length == 0 || length > max {
            return Err(Broken);
        }
        let mut bytes = vec![0u8; usize::try_from(length).map_err(|_| Broken)?];
        recv.read_exact(&mut bytes).await.map_err(|_| Broken)?;
        Ok(Some(bytes))
    };
    tokio::time::timeout(TRANSFER_DEADLINE, exchange)
        .await
        .unwrap_or(Err(Broken))
}

/// Answers a friend's requests on one connection: `give` says what the
/// shot with a hash is, if the friend may have it.
pub async fn answer(connection: Connection, give: impl Fn([u8; 32]) -> Option<Vec<u8>>) {
    for _ in 0..STREAMS_PER_CONNECTION {
        let Ok(Ok((mut send, mut recv))) =
            tokio::time::timeout(ASK_DEADLINE, connection.accept_bi()).await
        else {
            break;
        };
        let mut hash = [0u8; 32];
        if !matches!(
            tokio::time::timeout(ASK_DEADLINE, recv.read_exact(&mut hash)).await,
            Ok(Ok(_))
        ) {
            break;
        }
        let sent = async {
            match give(hash) {
                Some(bytes) => {
                    send.write_all(&[HERE]).await?;
                    send.write_all(&(bytes.len() as u64).to_be_bytes()).await?;
                    send.write_all(&bytes).await?;
                }
                None => send.write_all(&[NOT_HERE]).await?,
            }
            send.flush().await
        };
        if !matches!(
            tokio::time::timeout(TRANSFER_DEADLINE, sent).await,
            Ok(Ok(()))
        ) {
            break;
        }
        let _ = send.finish();
    }
    // Waits for the friend to have read it all before the connection goes.
    let _ = tokio::time::timeout(TRANSFER_DEADLINE, connection.closed()).await;
}
