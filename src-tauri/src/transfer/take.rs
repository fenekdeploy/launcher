//! The phone's side: connects to the key of the QR code, sends the
//! secret and its name, checks the list, takes the chosen files into its
//! store by sum and puts the installation together.
//!
//! - The store (`transfer/` in the launcher's data) keeps each file as
//!   `<sha256>` once its sum is right, and `<sha256>.part` while it comes.
//!   A part resumes from its length at the next try, and its bytes are summed
//!   again with the rest, so a wrong part never becomes a file.
//! - A file longer than promised, of another size or another sum ends the
//!   transfer; what was right stays in the store.
//! - The installation is put together in a staging folder from the store and
//!   then made in one rename by the caller.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use iroh::Endpoint;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

use super::link::{Link, secret_text};
use super::manifest::{FileEntry, MAX_ICON, MAX_LOCK, Manifest};
use super::wire::{
    Answer, Control, Done, Get, Hello, MAX_ANSWER, MAX_SMALL, Refusal, Sending, Taking, read_frame,
    write_frame,
};
use super::{ALPN, PROTOCOL_VERSION};
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::is_within;
use crate::tunnel::endpoint::{LOST, again_in, hung_up};

/// The phone gives up finding the computer after this.
pub const CONNECT_DEADLINE: Duration = Duration::from_secs(8);
/// Or this, through the relay: it learns the phone's key within 10 seconds.
pub const RELAY_CONNECT_DEADLINE: Duration = Duration::from_secs(25);
/// The player on the computer has this long to answer, and then some.
const ANSWER_DEADLINE: Duration = Duration::from_secs(150);
/// Between two reads of a file at most this.
const STALL: Duration = Duration::from_secs(30);
/// Files that come at once.
const AT_ONCE: usize = 4;
/// The store's folder in the launcher's data.
pub const STORE: &str = "transfer";

/// Why taking stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// The computer is not reached: another network, or it closed the code.
    NoNetwork,
    /// The computer said no.
    Refused(Refusal),
    /// The list is not one the launcher accepts.
    BadList,
    /// A file is not what the list promised.
    BadFile,
    /// The connection broke half way.
    Dropped,
    /// [`Problem::Dropped`], and the computer did not hang up: it may be reached again.
    Lost,
    /// Writing to the phone's storage failed or it is full.
    Disk,
    /// The player stopped it.
    Stopped,
}

impl Problem {
    pub fn error(self) -> LauncherError {
        let (code, message) = match self {
            Problem::NoNetwork => (
                ErrorCode::NetworkError,
                "The phone can’t find the computer. Are they on the same Wi-Fi network?",
            ),
            Problem::Refused(Refusal::Declined) => (
                ErrorCode::InvalidInput,
                "The computer didn’t send the installation.",
            ),
            Problem::Refused(Refusal::Busy) => (
                ErrorCode::InvalidInput,
                "Another phone is already getting this installation.",
            ),
            Problem::Refused(_) => (
                ErrorCode::InvalidInput,
                "This code has expired. Show a new one on the computer.",
            ),
            Problem::BadList | Problem::BadFile => (
                ErrorCode::UnsupportedVersionMetadata,
                "The computer sent an installation the launcher can’t accept.",
            ),
            Problem::Dropped | Problem::Lost => (
                ErrorCode::NetworkError,
                "The connection to the computer was lost. Scan the code again to continue.",
            ),
            Problem::Disk => (
                ErrorCode::StorageUnavailable,
                "Couldn’t save the installation on this phone.",
            ),
            Problem::Stopped => (ErrorCode::OperationCancelled, "The transfer was stopped."),
        };
        LauncherError::new(code, message)
    }
}

/// A connection the computer agreed to, with its checked list.
pub struct Session {
    pub(super) connection: Connection,
    pub(super) send: SendStream,
    pub manifest: Manifest,
    /// Where the computer listens at home, when it gave one (stage 7).
    pub pair: Option<super::pair::PairOffer>,
}

impl Session {
    /// Which way the files come now: straight or through the relay.
    pub fn path(&self) -> Option<crate::worlds::joining::PathKind> {
        crate::worlds::joining::path_of(&self.connection)
    }
}

/// Connects to the computer of `link`, through `relay` too when there is
/// one, says who we are and waits for "Give".
pub async fn connect(
    endpoint: &Endpoint,
    link: &Link,
    relay: Option<&iroh::RelayUrl>,
    phone: &str,
) -> Result<Session, Problem> {
    let (addr, deadline) = match relay {
        Some(url) => (
            link.endpoint_addr().with_relay_url(url.clone()),
            RELAY_CONNECT_DEADLINE,
        ),
        None => (link.endpoint_addr(), CONNECT_DEADLINE),
    };
    let connection = match timeout(deadline, endpoint.connect(addr, ALPN)).await {
        Ok(Ok(connection)) => connection,
        _ => return Err(Problem::NoNetwork),
    };
    // iroh checks the key in its handshake; the same check once more here.
    if connection.remote_id() != link.key {
        connection.close(1u32.into(), b"wrong key");
        return Err(Problem::NoNetwork);
    }
    // Left without an answer, the computer hears that the phone may come again: a
    // connection that is only dropped reads as hung up, and it would stop waiting.
    let left = || {
        connection.close(LOST.into(), b"no answer");
        Problem::Dropped
    };
    let Ok((mut send, mut recv)) = connection.open_bi().await else {
        return Err(left());
    };
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        secret: secret_text(&link.secret),
        phone: phone.chars().take(super::wire::MAX_PHONE_NAME).collect(),
    };
    if write_frame(&mut send, &hello, MAX_SMALL).await.is_err() {
        return Err(left());
    }
    let answer = match timeout(ANSWER_DEADLINE, read_frame::<Answer>(&mut recv, MAX_ANSWER)).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(super::wire::FrameError::Io)) | Err(_) => return Err(left()),
        Ok(Err(_)) => return Err(Problem::BadList),
    };
    drop(recv);
    if !answer.accepted {
        connection.close(0u32.into(), b"refused");
        return Err(Problem::Refused(
            answer.refusal.unwrap_or(Refusal::BadFrame),
        ));
    }
    let manifest = answer
        .manifest
        .ok_or(Problem::BadList)?
        .check()
        .map_err(|_| Problem::BadList)?;
    Ok(Session {
        connection,
        send,
        manifest,
        pair: answer.pair,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub bytes: u64,
    pub total_bytes: u64,
}

pub type Tell = Arc<dyn Fn(Taken) + Send + Sync>;

/// What a choice of worlds takes: every sum once, with its size.
pub fn wanted(manifest: &Manifest, worlds: &[String]) -> BTreeMap<String, u64> {
    let mut wanted: BTreeMap<String, u64> = manifest
        .chosen(worlds)
        .into_iter()
        .map(|f| (f.sha256.clone(), f.size))
        .collect();
    for blob in manifest.icon.iter().chain(manifest.lock.iter()) {
        wanted.insert(blob.sha256.clone(), blob.size);
    }
    wanted
}

/// The store's file of a sum, and its part while it comes.
fn stored(store: &Path, sha256: &str) -> (PathBuf, PathBuf) {
    (store.join(sha256), store.join(format!("{sha256}.part")))
}

/// Bytes the store already holds of `wanted`: whole files and parts.
pub fn held(store: &Path, wanted: &BTreeMap<String, u64>) -> u64 {
    wanted
        .iter()
        .map(|(sha, size)| {
            let (whole, part) = stored(store, sha);
            if fs::symlink_metadata(&whole).is_ok_and(|m| m.is_file() && m.len() == *size) {
                *size
            } else {
                fs::symlink_metadata(&part)
                    .ok()
                    .filter(fs::Metadata::is_file)
                    .map_or(0, |m| m.len().min(*size))
            }
        })
        .sum()
}

/// A download of [`Elsewhere`]: given the take's count of bytes, it adds
/// what comes.
pub type Download = Box<
    dyn FnOnce(Arc<AtomicU64>) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>
        + Send,
>;

/// Files the phone downloads from the catalog's storage instead of taking
/// them from the computer (stage 5): their sums with sizes, and the download
/// that puts them into the store as `<sha256>` and adds what came to the
/// count it is given. What it leaves out comes from the computer after all.
pub struct Elsewhere {
    pub sums: BTreeMap<String, u64>,
    pub run: Download,
}

/// Whether the store holds the whole file of a sum.
fn whole(store: &Path, sha256: &str, size: u64) -> bool {
    fs::symlink_metadata(stored(store, sha256).0).is_ok_and(|m| m.is_file() && m.len() == size)
}

/// Takes every file of `worlds`' choice the store lacks: from `elsewhere`
/// what it offers, the rest from the computer, and from the computer at the
/// end whatever `elsewhere` did not bring.
pub async fn fetch(
    session: Session,
    worlds: &[String],
    store: &Path,
    cancel: &CancelToken,
    tell: Tell,
    elsewhere: Option<Elsewhere>,
) -> Result<Manifest, Problem> {
    let wanted = wanted(&session.manifest, worlds);
    fetch_wanted(session, wanted, store, cancel, tell, elsewhere).await
}

/// [`fetch`] of the files of `wanted`, by sum, whatever their paths: what an
/// update, a world at home or a world back takes (stage 7).
pub async fn fetch_wanted(
    session: Session,
    wanted: BTreeMap<String, u64>,
    store: &Path,
    cancel: &CancelToken,
    tell: Tell,
    elsewhere: Option<Elsewhere>,
) -> Result<Manifest, Problem> {
    fetch_wanted_then(session, wanted, store, cancel, tell, elsewhere, |_| {
        Box::pin(async { Ok(()) })
    })
    .await
}

/// [`fetch_wanted`], and `then` runs with every file in the store before the
/// other side hears "done": a world going back is in place on the computer
/// before the phone says so, and a failure there reaches the phone.
pub async fn fetch_wanted_then<'a, F>(
    mut session: Session,
    wanted: BTreeMap<String, u64>,
    store: &Path,
    cancel: &CancelToken,
    tell: Tell,
    elsewhere: Option<Elsewhere>,
    then: F,
) -> Result<Manifest, Problem>
where
    F: FnOnce(
        &Manifest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<(), Problem>> + Send + 'a>,
    >,
{
    fs::create_dir_all(store).map_err(|_| Problem::Disk)?;
    let total: u64 = wanted.values().sum();
    let have = Arc::new(AtomicU64::new(held(store, &wanted)));
    let missing: Vec<(String, u64)> = wanted
        .iter()
        .filter(|(sha, size)| !whole(store, sha, **size))
        .map(|(s, n)| (s.clone(), *n))
        .collect();
    let (elsewhere_sums, run_elsewhere) = match elsewhere {
        Some(e) => (e.sums, Some(e.run)),
        None => (BTreeMap::new(), None),
    };
    let (later, now): (Vec<_>, Vec<_>) = missing
        .into_iter()
        .partition(|(sha, size)| run_elsewhere.is_some() && elsewhere_sums.get(sha) == Some(size));
    let later_bytes: u64 = later.iter().map(|(_, n)| *n).sum();
    // The computer's bar counts only what it is asked for.
    let taking = Control::Taking(Taking {
        bytes: total - later_bytes,
        files: (wanted.len() - later.len()) as u64,
    });
    if write_frame(&mut session.send, &taking, MAX_SMALL)
        .await
        .is_err()
    {
        return Err(lost(&session.connection));
    }
    let downloading = match run_elsewhere {
        Some(run) if !later.is_empty() => Some(tokio::spawn(run(Arc::clone(&have)))),
        _ => None,
    };
    let mut result = from_computer(&session, now, store, cancel, &have, total, &tell).await;
    if let Some(mut downloading) = downloading {
        if result.is_ok() {
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            loop {
                tokio::select! {
                    _ = &mut downloading => break,
                    _ = tick.tick() => tell(Taken { bytes: have.load(Ordering::Relaxed).min(total), total_bytes: total }),
                }
            }
        } else {
            downloading.abort();
        }
    }
    if result.is_ok() {
        let left: Vec<(String, u64)> = later
            .into_iter()
            .filter(|(sha, size)| !whole(store, sha, *size))
            .collect();
        if !left.is_empty() {
            let taking = Control::Taking(Taking {
                bytes: total,
                files: wanted.len() as u64,
            });
            result = if write_frame(&mut session.send, &taking, MAX_SMALL)
                .await
                .is_err()
            {
                Err(Problem::Dropped)
            } else {
                from_computer(&session, left, store, cancel, &have, total, &tell).await
            };
        }
    }
    if cancel.is_cancelled() {
        result = Err(Problem::Stopped);
    }
    if let Err(problem) = result {
        let problem = match problem {
            Problem::Dropped => lost(&session.connection),
            other => other,
        };
        let code: u32 = match problem {
            Problem::Stopped => 2,
            Problem::Lost => LOST,
            _ => 1,
        };
        session.connection.close(code.into(), b"stopped");
        return Err(problem);
    }
    tell(Taken {
        bytes: total,
        total_bytes: total,
    });
    if let Err(problem) = then(&session.manifest).await {
        session.connection.close(1u32.into(), b"not placed");
        return Err(problem);
    }
    let done = Control::Done(Done { done: true });
    let _ = write_frame(&mut session.send, &done, MAX_SMALL).await;
    let _ = session.send.finish();
    // The computer hangs up once it has read it. Hanging up first could lose it:
    // words that reached the computer but were not yet read go with the connection.
    // A computer that never hangs up is left after a while.
    let _ = timeout(Duration::from_secs(5), session.connection.closed()).await;
    session.connection.close(0u32.into(), b"done");
    Ok(session.manifest)
}

/// What a broken connection is: [`Problem::Dropped`] when the computer hung up.
fn lost(connection: &Connection) -> Problem {
    if hung_up(connection) {
        Problem::Dropped
    } else {
        Problem::Lost
    }
}

/// How a phone reaches its computer again after a lost connection: with the same key,
/// by which the computer knows it.
pub struct Way {
    pub endpoint: Endpoint,
    pub link: Link,
    /// None keeps to the home network.
    pub relay: Option<iroh::RelayUrl>,
    pub phone: String,
}

/// Connections in a row that brought nothing before the take gives up.
const MOST_EMPTY: u32 = 5;

/// [`fetch`], over new connections after a lost one, for at most `comeback` each time.
/// What came stays in the store and is not asked for again. `elsewhere` is asked anew
/// for each connection.
#[allow(clippy::too_many_arguments)]
pub async fn fetch_lasting(
    mut session: Session,
    way: &Way,
    worlds: &[String],
    store: &Path,
    cancel: &CancelToken,
    tell: Tell,
    mut elsewhere: impl FnMut() -> Option<Elsewhere>,
    comeback: Duration,
) -> Result<Manifest, Problem> {
    let first = session.manifest.clone();
    let wanted = wanted(&first, worlds);
    let mut empty = 0;
    loop {
        let before = held(store, &wanted);
        let fetched = fetch_wanted(
            session,
            wanted.clone(),
            store,
            cancel,
            Arc::clone(&tell),
            elsewhere(),
        )
        .await;
        match fetched {
            Err(Problem::Lost) => {}
            other => return other,
        }
        empty = if held(store, &wanted) > before {
            0
        } else {
            empty + 1
        };
        if empty >= MOST_EMPTY {
            return Err(Problem::Lost);
        }
        session = tokio::select! {
            () = cancel.cancelled() => return Err(Problem::Stopped),
            again = timeout(comeback, reconnect(way)) => again.unwrap_or(Err(Problem::Lost))?,
        };
        if session.manifest != first {
            return Err(Problem::BadList);
        }
    }
}

/// Tries [`connect`] until the computer answers; a refusal is the end.
async fn reconnect(way: &Way) -> Result<Session, Problem> {
    let mut tried = 0;
    loop {
        tokio::time::sleep(again_in(tried)).await;
        match connect(&way.endpoint, &way.link, way.relay.as_ref(), &way.phone).await {
            Err(Problem::NoNetwork | Problem::Dropped | Problem::Lost) => tried += 1,
            other => return other,
        }
    }
}

/// Takes `files` from the computer, [`AT_ONCE`] at a time.
async fn from_computer(
    session: &Session,
    files: Vec<(String, u64)>,
    store: &Path,
    cancel: &CancelToken,
    have: &Arc<AtomicU64>,
    total: u64,
    tell: &Tell,
) -> Result<(), Problem> {
    let queue = Arc::new(std::sync::Mutex::new(files.into_iter()));
    // Ends the others once one failed.
    let stop = CancelToken::new();
    let mut workers = tokio::task::JoinSet::new();
    for _ in 0..AT_ONCE {
        let (queue, connection, store) = (
            Arc::clone(&queue),
            session.connection.clone(),
            store.to_path_buf(),
        );
        let (have, cancel, stop) = (Arc::clone(have), cancel.clone(), stop.clone());
        workers.spawn(async move {
            loop {
                let next = crate::sync::lock(&queue).next();
                let Some((sha, size)) = next else {
                    return Ok(());
                };
                take_file(&connection, &store, &sha, size, &have, &cancel, &stop).await?;
            }
        });
    }
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut result = Ok(());
    loop {
        tokio::select! {
            joined = workers.join_next() => match joined {
                None => break,
                Some(Ok(Ok(()))) => {}
                Some(Ok(Err(problem))) => { result = Err(problem); break; }
                Some(Err(_)) => { result = Err(Problem::Dropped); break; }
            },
            _ = tick.tick() => tell(Taken { bytes: have.load(Ordering::Relaxed).min(total), total_bytes: total }),
        }
    }
    // Waited for, never aborted: a write still on its way to the disk would land in a part
    // the next connection already goes on with.
    stop.cancel();
    while workers.join_next().await.is_some() {}
    result
}

/// Asks the computer for the rest of a file whose start `part` may hold: where it goes on
/// from, the sum so far and the stream it comes on.
async fn ask_file(
    connection: &Connection,
    part: &Path,
    sha256: &str,
    size: u64,
) -> Result<(u64, Sha256, RecvStream), Problem> {
    let mut hasher = Sha256::new();
    // What a part already holds is summed again with the rest.
    let mut offset = 0u64;
    match fs::symlink_metadata(part) {
        Ok(meta) if meta.is_file() && meta.len() <= size => {
            let mut file = tokio::fs::File::open(part)
                .await
                .map_err(|_| Problem::Disk)?;
            let mut buffer = vec![0u8; 256 * 1024];
            loop {
                let read = file.read(&mut buffer).await.map_err(|_| Problem::Disk)?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                offset += read as u64;
            }
            if offset > size {
                let _ = fs::remove_file(part);
                return Err(Problem::Disk);
            }
        }
        Ok(_) => {
            let _ = fs::remove_file(part);
        }
        Err(_) => {}
    }
    let Ok((mut send, mut recv)) = connection.open_bi().await else {
        return Err(Problem::Dropped);
    };
    let get = Get {
        sha256: sha256.to_owned(),
        offset,
    };
    if write_frame(&mut send, &get, MAX_SMALL).await.is_err() {
        return Err(Problem::Dropped);
    }
    let _ = send.finish();
    let sending = match timeout(STALL, read_frame::<Sending>(&mut recv, MAX_SMALL)).await {
        Ok(Ok(sending)) => sending,
        Ok(Err(super::wire::FrameError::Io)) | Err(_) => return Err(Problem::Dropped),
        Ok(Err(_)) => return Err(Problem::BadFile),
    };
    if !sending.found || sending.size != size {
        return Err(Problem::BadFile);
    }
    Ok((offset, hasher, recv))
}

async fn take_file(
    connection: &Connection,
    store: &Path,
    sha256: &str,
    size: u64,
    have: &AtomicU64,
    cancel: &CancelToken,
    stop: &CancelToken,
) -> Result<(), Problem> {
    if cancel.is_cancelled() {
        return Err(Problem::Stopped);
    }
    let (whole, part) = stored(store, sha256);
    // Nothing is written yet: this much may be left at any point.
    let (offset, mut hasher, mut recv) = tokio::select! {
        () = stop.cancelled() => return Err(Problem::Stopped),
        asked = ask_file(connection, &part, sha256, size) => asked?,
    };
    let mut out = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&part)
        .await
        .map_err(|_| Problem::Disk)?;
    let mut left = size - offset;
    let mut buffer = vec![0u8; 256 * 1024];
    while left > 0 {
        if cancel.is_cancelled() {
            let _ = out.flush().await;
            return Err(Problem::Stopped);
        }
        let room = usize::try_from(left)
            .unwrap_or(usize::MAX)
            .min(buffer.len());
        let came = tokio::select! {
            () = stop.cancelled() => {
                let _ = out.flush().await;
                return Err(Problem::Stopped);
            }
            came = timeout(STALL, recv.read(&mut buffer[..room])) => came,
        };
        let read = match came {
            Ok(Ok(Some(read))) if read > 0 => read,
            _ => {
                let _ = out.flush().await;
                return Err(Problem::Dropped);
            }
        };
        hasher.update(&buffer[..read]);
        out.write_all(&buffer[..read])
            .await
            .map_err(|_| Problem::Disk)?;
        left -= read as u64;
        have.fetch_add(read as u64, Ordering::Relaxed);
    }
    out.flush().await.map_err(|_| Problem::Disk)?;
    out.sync_all().await.map_err(|_| Problem::Disk)?;
    drop(out);
    // Longer than promised: nothing of it is kept.
    let mut extra = [0u8; 1];
    let end = tokio::select! {
        () = stop.cancelled() => return Err(Problem::Stopped),
        end = timeout(STALL, recv.read(&mut extra)) => end,
    };
    let longer = !matches!(end, Ok(Ok(None | Some(0))));
    if longer || hex::encode(hasher.finalize()) != sha256 {
        let _ = fs::remove_file(&part);
        return Err(Problem::BadFile);
    }
    fs::rename(&part, &whole).map_err(|_| Problem::Disk)?;
    Ok(())
}

/// How long a file of a take that never finished waits in the store for the
/// next scan of the code.
pub const STORE_KEEP: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);

/// Removes what a take left in the store and nobody came back for within
/// `keep`: whole files and parts alike. Only plain files directly in the
/// store; anything else there is left alone.
pub fn prune(store: &Path, keep: std::time::Duration) {
    let Ok(entries) = fs::read_dir(store) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten().take(100_000) {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let old = meta
            .modified()
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > keep);
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// SHA-1 of a file in the store, as the catalog's list of harmful files has it.
pub(super) fn sha1_of(path: &Path) -> Option<String> {
    use sha1::Digest as _;
    use std::io::Read as _;
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = sha1::Sha1::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            return Some(hex::encode(hasher.finalize()));
        }
        hasher.update(&buffer[..read]);
    }
}

fn disk(e: &std::io::Error) -> LauncherError {
    LauncherError::from_io(e, "Saving the installation from the computer")
}

/// Puts the chosen files together in `staging` (`game/`, the icon, the
/// content lock) from the store. A mod whose SHA-1, summed here, is in
/// `harmful` (the catalog's list) goes in turned off. Files used once are moved out of the
/// store; the rest are copied.
pub fn assemble(
    manifest: &Manifest,
    worlds: &[String],
    store: &Path,
    staging: &Path,
    harmful: &HashSet<String>,
) -> LauncherResult<()> {
    let game = staging.join("game");
    fs::create_dir_all(&game).map_err(|e| disk(&e))?;
    let chosen: Vec<&FileEntry> = manifest.chosen(worlds);
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for file in &chosen {
        *uses.entry(file.sha256.as_str()).or_default() += 1;
    }
    for blob in manifest.icon.iter().chain(manifest.lock.iter()) {
        *uses.entry(blob.sha256.as_str()).or_default() += 1;
    }
    let mut put = |sha256: &str, target: &Path| -> LauncherResult<()> {
        let from = store.join(sha256);
        let left = uses.get_mut(sha256).map_or(0, |n| {
            *n -= 1;
            *n
        });
        if left == 0 {
            fs::rename(&from, target).map_err(|e| disk(&e))
        } else {
            fs::copy(&from, target).map(drop).map_err(|e| disk(&e))
        }
    };
    let mut taken = HashSet::new();
    for file in &chosen {
        let lower = file.path.to_ascii_lowercase();
        let off = lower.starts_with("mods/")
            && (lower.ends_with(".jar") || lower.ends_with(".litemod"))
            && !harmful.is_empty()
            && sha1_of(&store.join(&file.sha256)).is_some_and(|h| harmful.contains(&h));
        let path = if off {
            format!("{}.disabled", file.path)
        } else {
            file.path.clone()
        };
        let target: PathBuf = path.split('/').fold(game.clone(), |p, s| p.join(s));
        if !is_within(&game, &target) {
            return Err(LauncherError::invalid_input(
                "One of the file names in this installation isn’t allowed.",
            ));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| disk(&e))?;
        }
        put(&file.sha256, &target)?;
        taken.insert(path);
    }
    if let Some(icon) = &manifest.icon {
        let target = staging.join("icon.taken");
        put(&icon.sha256, &target)?;
        let png = crate::icons::read_small(&target, MAX_ICON)
            .and_then(|bytes| crate::icons::clean_png(&bytes, 512));
        let _ = fs::remove_file(&target);
        if let Some((png, _, _)) = png {
            fs::write(staging.join(crate::icons::PICTURE_FILE), png).map_err(|e| disk(&e))?;
        }
    }
    if let Some(lock) = &manifest.lock {
        let target = staging.join("content.lock.taken");
        put(&lock.sha256, &target)?;
        let read = crate::icons::read_small(&target, MAX_LOCK)
            .and_then(|b| serde_json::from_slice::<crate::mods::content::ContentLock>(&b).ok());
        let _ = fs::remove_file(&target);
        if let Some(mut content) = read {
            clean_lock(&mut content, |path| {
                taken.contains(path) || taken.contains(&format!("{path}.disabled"))
            });
            crate::storage::document::save(&staging.join("content.lock.json"), &content, None)
                .map_err(|e| disk(&e))?;
        }
    }
    Ok(())
}

/// A content lock from the computer as the phone keeps it: only the files
/// that came along (`has`), and nothing of the computer's own links: what it
/// published and a friend's code it follows.
pub(super) fn clean_lock(
    content: &mut crate::mods::content::ContentLock,
    has: impl Fn(&str) -> bool,
) {
    content.items.retain(|i| has(&i.path));
    content.published = None;
    if let Some(pack) = content.pack.as_mut() {
        pack.share = None;
        pack.auto_update = false;
        pack.declined = None;
        pack.unfollowed = false;
        pack.listed = None;
    }
}
