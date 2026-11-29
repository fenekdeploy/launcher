//! The computer's side: waits for the phone of its QR code, asks the
//! player, sends the list and then each file the phone asks for by its sum.
//!
//! - The code is good for [`Rules::wait`], one phone and one transfer. A
//!   wrong secret is answered and counted; at [`MAX_WRONG`] the endpoint is
//!   given up and the window needs a new code.
//! - Only the files of the [`Offer`] are served, by sum, never by a path the
//!   phone names. A file that changed on the disk since it was summed (its
//!   size or kind differs) is answered as not found.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use iroh::Endpoint;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::time::{Instant, sleep_until, timeout};

use super::link::{SECRET_BYTES, same_secret, secret_of};
use super::manifest::Offer;
use super::pair::PairOffer;
use super::wire::{
    Answer, Control, Get, Hello, MAX_ANSWER, MAX_PHONE_NAME, MAX_SMALL, Refusal, Sending,
    clean_name, read_frame, sha256_text, write_frame,
};
use super::{OLDEST_VERSION, PROTOCOL_VERSION};
use crate::download::CancelToken;

/// Wrong secrets before the code is given up.
pub const MAX_WRONG: u32 = 3;
/// A phone has this long for its first frame.
const HELLO_DEADLINE: Duration = Duration::from_secs(10);
/// Between two reads of one file the phone waits at most this.
const STALL: Duration = Duration::from_secs(30);
/// How often the bar is told while files go.
const TELL_EVERY: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy)]
pub struct Rules {
    /// How long the code waits for a phone.
    pub wait: Duration,
    /// How long the player has to answer "Give to the phone …?".
    pub ask: Duration,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            wait: Duration::from_secs(5 * 60),
            ask: Duration::from_secs(2 * 60),
        }
    }
}

/// Asks the player whether to give the installation to the named phone.
pub type Ask = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Waiting,
    Asking,
    Sending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Giving {
    pub phase: Phase,
    pub bytes: u64,
    pub total_bytes: u64,
}

pub type Tell = Arc<dyn Fn(Giving) + Send + Sync>;

/// How it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Given {
    /// The phone has everything it asked for.
    Done,
    /// The player said no, or did not answer.
    Declined,
    /// No phone came in time.
    Expired,
    /// Too many wrong secrets.
    WrongSecrets,
    /// The phone went away half way.
    Dropped,
    /// The player closed the window.
    Stopped,
}

async fn answer(send: &mut SendStream, answer: &Answer) {
    let _ = write_frame(send, answer, MAX_ANSWER).await;
}

pub(super) async fn refuse(connection: &Connection, mut send: SendStream, refusal: Refusal) {
    answer(
        &mut send,
        &Answer {
            accepted: false,
            refusal: Some(refusal),
            manifest: None,
            pair: None,
        },
    )
    .await;
    let _ = send.finish();
    // The phone reads the answer and hangs up; a phone that does not is cut.
    let _ = timeout(Duration::from_secs(2), connection.closed()).await;
    connection.close(1u32.into(), b"refused");
}

/// Serves one transfer on `endpoint` (bound with [`super::ALPN`]).
pub async fn serve(
    endpoint: &Endpoint,
    secret: [u8; SECRET_BYTES],
    offer: Arc<Offer>,
    ask: Ask,
    tell: Tell,
    cancel: CancelToken,
    rules: Rules,
) -> Given {
    serve_paired(endpoint, secret, offer, None, ask, tell, cancel, rules)
        .await
        .0
}

/// [`serve`], and `pair` goes with the list to a phone of protocol 2. The
/// name of a phone it went to comes back with how it ended.
#[allow(clippy::too_many_arguments)]
pub async fn serve_paired(
    endpoint: &Endpoint,
    secret: [u8; SECRET_BYTES],
    offer: Arc<Offer>,
    pair: Option<PairOffer>,
    ask: Ask,
    tell: Tell,
    cancel: CancelToken,
    rules: Rules,
) -> (Given, Option<String>) {
    let deadline = Instant::now() + rules.wait;
    let mut wrong = 0;
    tell(Giving {
        phase: Phase::Waiting,
        bytes: 0,
        total_bytes: 0,
    });
    loop {
        let incoming = tokio::select! {
            () = cancel.cancelled() => return (Given::Stopped, None),
            () = sleep_until(deadline) => return (Given::Expired, None),
            incoming = endpoint.accept() => match incoming {
                Some(incoming) => incoming,
                None => return (Given::Stopped, None),
            },
        };
        let Ok(Ok(connection)) = timeout(HELLO_DEADLINE, incoming).await else {
            continue;
        };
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
        if !(OLDEST_VERSION..=PROTOCOL_VERSION).contains(&hello.protocol_version) {
            refuse(&connection, send, Refusal::BadFrame).await;
            continue;
        }
        let right = secret_of(&hello.secret).is_some_and(|s| same_secret(&s, &secret));
        if !right {
            wrong += 1;
            refuse(&connection, send, Refusal::Secret).await;
            if wrong >= MAX_WRONG {
                return (Given::WrongSecrets, None);
            }
            continue;
        }
        let phone = clean_name(&hello.phone, MAX_PHONE_NAME).unwrap_or_else(|| "Phone".into());
        let pair = pair.clone().filter(|_| hello.protocol_version >= 2);
        tell(Giving {
            phase: Phase::Asking,
            bytes: 0,
            total_bytes: 0,
        });
        let asked = phone.clone();
        let yes = tokio::select! {
            () = cancel.cancelled() => {
                connection.close(2u32.into(), b"stopped");
                return (Given::Stopped, None);
            }
            _ = connection.closed() => return (Given::Dropped, None),
            yes = timeout(rules.ask, ask(asked)) => yes.unwrap_or(false),
        };
        if !yes {
            refuse(&connection, send, Refusal::Declined).await;
            return (Given::Declined, None);
        }
        answer(
            &mut send,
            &Answer {
                accepted: true,
                refusal: None,
                manifest: Some(offer.manifest.clone()),
                pair: pair.clone(),
            },
        )
        .await;
        let given = session(connection, send, recv, offer, tell, cancel).await;
        return (given, pair.map(|_| phone));
    }
}

/// After "Give": files on their own streams, the phone's words on the first.
pub(super) async fn session(
    connection: Connection,
    mut send: SendStream,
    mut recv: RecvStream,
    offer: Arc<Offer>,
    tell: Tell,
    cancel: CancelToken,
) -> Given {
    let sent = Arc::new(AtomicU64::new(0));
    let mut total = 0u64;
    let (words, mut heard) = tokio::sync::mpsc::channel(4);
    // Read on a task of its own: a frame read is not safe to stop half way.
    let reader = tokio::spawn(async move {
        loop {
            let frame = read_frame::<Control>(&mut recv, MAX_SMALL).await;
            let end = frame.is_err();
            if words.send(frame).await.is_err() || end {
                return;
            }
        }
    });
    let mut tick = tokio::time::interval(TELL_EVERY);
    let given = loop {
        tokio::select! {
            () = cancel.cancelled() => {
                connection.close(2u32.into(), b"stopped");
                break Given::Stopped;
            }
            word = heard.recv() => match word {
                Some(Ok(Control::Taking(taking))) => total = taking.bytes,
                Some(Ok(Control::Done(_))) => {
                    let _ = send.finish();
                    tell(Giving { phase: Phase::Sending, bytes: total, total_bytes: total });
                    // The phone has it all: hang up at once, never wait for it to.
                    connection.close(0u32.into(), b"done");
                    break Given::Done;
                }
                _ => {
                    connection.close(1u32.into(), b"bad frame");
                    break Given::Dropped;
                }
            },
            stream = connection.accept_bi() => match stream {
                Ok((file_send, file_recv)) => {
                    let (offer, sent, cancel) = (Arc::clone(&offer), Arc::clone(&sent), cancel.clone());
                    tokio::spawn(async move {
                        serve_file(file_send, file_recv, &offer, &sent, &cancel).await;
                    });
                }
                Err(_) => break Given::Dropped,
            },
            _ = tick.tick() => tell(Giving {
                phase: Phase::Sending,
                bytes: sent.load(Ordering::Relaxed).min(total),
                total_bytes: total,
            }),
        }
    };
    reader.abort();
    given
}

/// One file by its sum, from the offset the phone has.
async fn serve_file(
    mut send: SendStream,
    mut recv: RecvStream,
    offer: &Offer,
    sent: &AtomicU64,
    cancel: &CancelToken,
) {
    let Ok(Ok(get)) = timeout(HELLO_DEADLINE, read_frame::<Get>(&mut recv, MAX_SMALL)).await else {
        let _ = send.reset(1u32.into());
        return;
    };
    let not_found = Sending {
        found: false,
        size: 0,
    };
    let place = sha256_text(&get.sha256)
        .then(|| offer.by_sum.get(&get.sha256))
        .flatten();
    let Some((base, relative, size)) = place else {
        let _ = write_frame(&mut send, &not_found, MAX_SMALL).await;
        let _ = send.finish();
        return;
    };
    // Opened once, not through a link that appeared since, not a pipe, not a
    // file that changed; then read from that handle only.
    let file = super::manifest::open_offered(base, relative)
        .filter(|f| f.metadata().is_ok_and(|m| m.len() == *size) && get.offset <= *size)
        .map(tokio::fs::File::from_std);
    let Some(mut file) = file else {
        let _ = write_frame(&mut send, &not_found, MAX_SMALL).await;
        let _ = send.finish();
        return;
    };
    if file
        .seek(std::io::SeekFrom::Start(get.offset))
        .await
        .is_err()
        || write_frame(
            &mut send,
            &Sending {
                found: true,
                size: *size,
            },
            MAX_SMALL,
        )
        .await
        .is_err()
    {
        let _ = send.reset(1u32.into());
        return;
    }
    let mut left = size - get.offset;
    let mut buffer = vec![0u8; 256 * 1024];
    while left > 0 {
        if cancel.is_cancelled() {
            let _ = send.reset(2u32.into());
            return;
        }
        let room = usize::try_from(left)
            .unwrap_or(usize::MAX)
            .min(buffer.len());
        let read = match file.read(&mut buffer[..room]).await {
            Ok(0) | Err(_) => {
                // Shorter than summed: the phone sees the end too early.
                let _ = send.reset(1u32.into());
                return;
            }
            Ok(read) => read,
        };
        match timeout(STALL, send.write_all(&buffer[..read])).await {
            Ok(Ok(())) => {}
            _ => {
                let _ = send.reset(1u32.into());
                return;
            }
        }
        left -= read as u64;
        sent.fetch_add(read as u64, Ordering::Relaxed);
    }
    let _ = send.finish();
}
