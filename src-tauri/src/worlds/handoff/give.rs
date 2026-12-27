//! Source side of stopped-world host handoff (`wwf-handoff/1`): listens on one
//! or more regional `iroh` endpoints, admits only the accepted target peer ID
//! registered on `worlds.lapi.sh`, sends the manifest, and streams requested
//! blobs by SHA-256 + offset (allowing seamless resume on transient drops).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointId};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep_until, timeout};

use super::PROTOCOL_VERSION;
use super::manifest::Offer;
use super::wire::{
    Answer, Control, Get, Hello, MAX_ANSWER, MAX_SMALL, Refusal, Sending, read_frame, sha256_text,
    write_frame,
};
use crate::download::CancelToken;

/// First frame deadline after accepting a connection.
const HELLO_DEADLINE: Duration = Duration::from_secs(10);
/// Grace wait for `allowed_peer` if the target dials slightly ahead of renew.
const PEER_WAIT: Duration = Duration::from_secs(5);
/// Per-file stall timeout.
const STALL: Duration = Duration::from_secs(30);
/// Progress notification cadence.
const TELL_EVERY: Duration = Duration::from_millis(250);
/// Max concurrent file streams served per connection.
const MAX_CONCURRENT_STREAMS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GivePhase {
    Waiting,
    Sending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Giving {
    pub phase: GivePhase,
    pub bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub total_files: u64,
}

pub type Tell = Arc<dyn Fn(Giving) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Given {
    Done,
    Expired,
    Stopped,
}

async fn refuse(connection: &Connection, mut send: SendStream, refusal: Refusal) {
    let _ = write_frame(
        &mut send,
        &Answer {
            accepted: false,
            refusal: Some(refusal),
            manifest: None,
        },
        MAX_SMALL,
    )
    .await;
    let _ = send.finish();
    let _ = timeout(Duration::from_secs(2), connection.closed()).await;
    connection.close(1u32.into(), b"refused");
}

async fn wait_allowed_peer(
    allowed: &mut watch::Receiver<Option<EndpointId>>,
    remote: EndpointId,
) -> bool {
    if *allowed.borrow() == Some(remote) {
        return true;
    }
    let deadline = Instant::now() + PEER_WAIT;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return *allowed.borrow() == Some(remote);
        }
        match timeout(rem, allowed.changed()).await {
            Ok(Ok(())) => {
                if *allowed.borrow() == Some(remote) {
                    return true;
                }
            }
            _ => return *allowed.borrow() == Some(remote),
        }
    }
}

/// Serves one handoff offer across `endpoints` until the target finishes, the
/// deadline passes, or `cancel` fires. Survives brief connection drops so the
/// target can reconnect and resume.
#[allow(clippy::too_many_arguments)]
pub async fn serve(
    endpoints: Vec<Endpoint>,
    handoff_id: String,
    offer: Arc<Offer>,
    mut allowed_peer: watch::Receiver<Option<EndpointId>>,
    unknown_key: Arc<tokio::sync::Notify>,
    tell: Tell,
    cancel: CancelToken,
    wait: Duration,
) -> Given {
    let deadline = Instant::now() + wait;
    let (tx, mut rx) = mpsc::channel::<Connection>(8);
    let mut acceptors = Vec::with_capacity(endpoints.len());
    for endpoint in endpoints {
        let tx = tx.clone();
        let cancel_clone = cancel.clone();
        acceptors.push(tokio::spawn(async move {
            loop {
                let incoming = tokio::select! {
                    () = cancel_clone.cancelled() => break,
                    incoming = endpoint.accept() => match incoming {
                        Some(inc) => inc,
                        None => break,
                    },
                };
                if let Ok(Ok(conn)) = timeout(HELLO_DEADLINE, incoming).await
                    && tx.send(conn).await.is_err()
                {
                    break;
                }
            }
            endpoint.close().await;
        }));
    }
    drop(tx);

    let total_bytes = offer.manifest.total_bytes;
    let total_files = offer.manifest.file_count;
    tell(Giving {
        phase: GivePhase::Waiting,
        bytes: 0,
        total_bytes,
        files: 0,
        total_files,
    });

    let outcome = loop {
        let connection = tokio::select! {
            () = cancel.cancelled() => break Given::Stopped,
            () = sleep_until(deadline) => break Given::Expired,
            conn = rx.recv() => match conn {
                Some(c) => c,
                None => break Given::Stopped,
            },
        };

        let remote = connection.remote_id();
        if *allowed_peer.borrow() != Some(remote) {
            // Maybe the receiver accepted again with a new key: learn it now.
            unknown_key.notify_one();
        }
        if !wait_allowed_peer(&mut allowed_peer, remote).await {
            connection.close(1u32.into(), b"unauthorized");
            continue;
        }
        let Ok(Ok((mut send, mut recv))) = timeout(HELLO_DEADLINE, connection.accept_bi()).await
        else {
            connection.close(1u32.into(), b"no stream");
            continue;
        };
        let hello = timeout(HELLO_DEADLINE, read_frame::<Hello>(&mut recv, MAX_SMALL)).await;
        let Ok(Ok(hello)) = hello else {
            refuse(&connection, send, Refusal::BadFrame).await;
            continue;
        };
        if hello.protocol_version != PROTOCOL_VERSION {
            refuse(&connection, send, Refusal::BadFrame).await;
            continue;
        }
        if hello.handoff_id != handoff_id || hello.manifest_sha256 != offer.manifest_sha256 {
            refuse(&connection, send, Refusal::Mismatch).await;
            continue;
        }

        if write_frame(
            &mut send,
            &Answer {
                accepted: true,
                refusal: None,
                manifest: Some(offer.manifest.clone()),
            },
            MAX_ANSWER,
        )
        .await
        .is_err()
        {
            connection.close(1u32.into(), b"write error");
            continue;
        }

        match session(
            connection,
            send,
            recv,
            Arc::clone(&offer),
            &tell,
            &cancel,
            deadline,
        )
        .await
        {
            SessionEnd::Done => break Given::Done,
            SessionEnd::Stopped => break Given::Stopped,
            SessionEnd::Expired => break Given::Expired,
            // Target dropped mid-transfer: return to waiting so it can resume.
            SessionEnd::Dropped => {
                tell(Giving {
                    phase: GivePhase::Waiting,
                    bytes: 0,
                    total_bytes,
                    files: 0,
                    total_files,
                });
            }
        }
    };

    cancel.cancel();
    for handle in acceptors {
        let _ = handle.await;
    }
    outcome
}

enum SessionEnd {
    Done,
    Dropped,
    Stopped,
    Expired,
}

async fn session(
    connection: Connection,
    _send: SendStream,
    mut recv: RecvStream,
    offer: Arc<Offer>,
    tell: &Tell,
    cancel: &CancelToken,
    deadline: Instant,
) -> SessionEnd {
    let sent = Arc::new(AtomicU64::new(0));
    let done_files = Arc::new(AtomicU64::new(0));
    let mut total_bytes = offer.manifest.total_bytes;
    let mut total_files = offer.manifest.file_count;

    let (words_tx, mut words_rx) = mpsc::channel(4);
    let reader = tokio::spawn(async move {
        loop {
            let frame = read_frame::<Control>(&mut recv, MAX_SMALL).await;
            let err = frame.is_err();
            if words_tx.send(frame).await.is_err() || err {
                return;
            }
        }
    });

    let sem = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_STREAMS));
    let mut tick = tokio::time::interval(TELL_EVERY);
    let result = loop {
        tokio::select! {
            () = cancel.cancelled() => {
                connection.close(2u32.into(), b"stopped");
                break SessionEnd::Stopped;
            }
            () = sleep_until(deadline) => {
                connection.close(2u32.into(), b"expired");
                break SessionEnd::Expired;
            }
            _ = tick.tick() => {
                tell(Giving {
                    phase: GivePhase::Sending,
                    bytes: sent.load(Ordering::Relaxed).min(total_bytes),
                    total_bytes,
                    files: done_files.load(Ordering::Relaxed).min(total_files),
                    total_files,
                });
            }
            word = words_rx.recv() => match word {
                Some(Ok(Control::Taking(taking))) => {
                    total_bytes = taking.bytes;
                    total_files = taking.files;
                    tell(Giving {
                        phase: GivePhase::Sending,
                        bytes: 0,
                        total_bytes,
                        files: 0,
                        total_files,
                    });
                }
                Some(Ok(Control::Done(done))) if done.done => {
                    tell(Giving {
                        phase: GivePhase::Sending,
                        bytes: total_bytes,
                        total_bytes,
                        files: total_files,
                        total_files,
                    });
                    connection.close(0u32.into(), b"done");
                    break SessionEnd::Done;
                }
                _ => {
                    connection.close(1u32.into(), b"dropped");
                    break SessionEnd::Dropped;
                }
            },
            stream = connection.accept_bi() => match stream {
                Ok((send_file, recv_file)) => {
                    let Ok(permit) = Arc::clone(&sem).acquire_owned().await else {
                        break SessionEnd::Stopped;
                    };
                    let offer = Arc::clone(&offer);
                    let sent = Arc::clone(&sent);
                    let done_files = Arc::clone(&done_files);
                    tokio::spawn(async move {
                        let _permit = permit;
                        serve_file(send_file, recv_file, &offer, &sent, &done_files).await;
                    });
                }
                Err(_) => break SessionEnd::Dropped,
            }
        }
    };
    reader.abort();
    result
}

async fn serve_file(
    mut send: SendStream,
    mut recv: RecvStream,
    offer: &Offer,
    sent: &AtomicU64,
    done_files: &AtomicU64,
) {
    let Ok(Ok(req)) = timeout(STALL, read_frame::<Get>(&mut recv, MAX_SMALL)).await else {
        return;
    };
    if !sha256_text(&req.sha256) {
        let _ = write_frame(
            &mut send,
            &Sending {
                found: false,
                size: 0,
            },
            MAX_SMALL,
        )
        .await;
        let _ = send.finish();
        return;
    }
    let Some((path, expected_size)) = offer.by_sha256.get(&req.sha256) else {
        let _ = write_frame(
            &mut send,
            &Sending {
                found: false,
                size: 0,
            },
            MAX_SMALL,
        )
        .await;
        let _ = send.finish();
        return;
    };
    let Ok(meta) = tokio::fs::symlink_metadata(path).await else {
        let _ = write_frame(
            &mut send,
            &Sending {
                found: false,
                size: 0,
            },
            MAX_SMALL,
        )
        .await;
        let _ = send.finish();
        return;
    };
    if !meta.is_file() || meta.len() != *expected_size || req.offset > *expected_size {
        let _ = write_frame(
            &mut send,
            &Sending {
                found: false,
                size: 0,
            },
            MAX_SMALL,
        )
        .await;
        let _ = send.finish();
        return;
    }
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        let _ = write_frame(
            &mut send,
            &Sending {
                found: false,
                size: 0,
            },
            MAX_SMALL,
        )
        .await;
        let _ = send.finish();
        return;
    };
    if req.offset > 0
        && file
            .seek(std::io::SeekFrom::Start(req.offset))
            .await
            .is_err()
    {
        let _ = write_frame(
            &mut send,
            &Sending {
                found: false,
                size: 0,
            },
            MAX_SMALL,
        )
        .await;
        let _ = send.finish();
        return;
    }
    if write_frame(
        &mut send,
        &Sending {
            found: true,
            size: *expected_size,
        },
        MAX_SMALL,
    )
    .await
    .is_err()
    {
        return;
    }
    let mut remaining = expected_size - req.offset;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
        let Ok(Ok(n)) = timeout(STALL, file.read(&mut buf[..want])).await else {
            return;
        };
        if n == 0 {
            return;
        }
        // A stalled or broken stream ends the file: the receiver is gone.
        if !matches!(timeout(STALL, send.write_all(&buf[..n])).await, Ok(Ok(()))) {
            return;
        }
        remaining -= n as u64;
        sent.fetch_add(n as u64, Ordering::Relaxed);
    }
    let _ = send.finish();
    done_files.fetch_add(1, Ordering::Relaxed);
}
