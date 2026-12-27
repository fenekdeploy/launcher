//! Target side of stopped-world host handoff (`wwf-handoff/1`): connects to the
//! source's `iroh` endpoint (direct or through the room's relays), verifies the
//! manifest against `manifest_sha256` from `worlds.lapi.sh`, and downloads
//! missing blobs into a resumable SHA-256 content store.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointAddr};
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;
use tokio::time::timeout;

use super::manifest::{HandoffManifest, validate_manifest};
use super::wire::{
    Answer, Done, Get, Hello, MAX_ANSWER, MAX_SMALL, Refusal, Sending, Taking, read_frame,
    write_frame,
};
use super::{ALPN, PROTOCOL_VERSION};
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError};
use crate::tunnel::endpoint::{again_in, hung_up};
use crate::worlds::safety;

/// Direct connect timeout; relay connect gets more time for allow-list refresh.
pub const DIRECT_CONNECT_DEADLINE: Duration = Duration::from_secs(10);
pub const RELAY_CONNECT_DEADLINE: Duration = Duration::from_secs(25);
const ANSWER_DEADLINE: Duration = Duration::from_secs(20);
const STALL: Duration = Duration::from_secs(30);
const AT_ONCE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NoNetwork,
    Refused(Refusal),
    BadManifest,
    BadFile,
    Dropped,
    /// [`Problem::Dropped`], and the host did not hang up: it may be reached again.
    Lost,
    /// [`Problem::Dropped`], by a host that had begun to give: it stopped on purpose.
    HungUp,
    Disk,
    Stopped,
}

impl Problem {
    pub fn error(self) -> LauncherError {
        let (code, message) = match self {
            Problem::NoNetwork => (
                ErrorCode::NetworkError,
                "Couldn’t connect to the current host. Make sure both launchers are open.",
            ),
            Problem::Refused(Refusal::Unauthorized) => (
                ErrorCode::InvalidInput,
                "The current host didn’t recognize this transfer.",
            ),
            Problem::Refused(_) => (
                ErrorCode::InvalidInput,
                "The current host refused the world handoff.",
            ),
            Problem::BadManifest | Problem::BadFile => (
                ErrorCode::UnsupportedVersionMetadata,
                "The transferred world files failed verification.",
            ),
            Problem::Dropped | Problem::Lost | Problem::HungUp => (
                ErrorCode::NetworkError,
                "The connection to the host dropped during the world handoff. Try accepting again to resume.",
            ),
            Problem::Disk => (
                ErrorCode::StorageUnavailable,
                "Couldn’t save the world files on this computer.",
            ),
            Problem::Stopped => (
                ErrorCode::OperationCancelled,
                "The world handoff was cancelled.",
            ),
        };
        LauncherError::new(code, message)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    pub bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub total_files: u64,
}

pub type Tell = Arc<dyn Fn(Taken) + Send + Sync>;

fn blob_paths(blobs: &Path, sha256: &str) -> (PathBuf, PathBuf) {
    (blobs.join(sha256), blobs.join(format!("{sha256}.part")))
}

fn whole(blobs: &Path, sha256: &str, size: u64) -> bool {
    fs::symlink_metadata(blob_paths(blobs, sha256).0).is_ok_and(|m| m.is_file() && m.len() == size)
}

fn held_bytes(blobs: &Path, wanted: &BTreeMap<String, u64>) -> u64 {
    wanted
        .iter()
        .map(|(sha, &size)| {
            let (done, part) = blob_paths(blobs, sha);
            if fs::symlink_metadata(&done).is_ok_and(|m| m.is_file() && m.len() == size) {
                size
            } else {
                fs::symlink_metadata(&part)
                    .ok()
                    .filter(fs::Metadata::is_file)
                    .map_or(0, |m| m.len().min(size))
            }
        })
        .sum()
}

/// How long a taker tries to reach the host again after a lost connection; its place in
/// the handoff is kept for longer.
pub const COMEBACK: Duration = Duration::from_secs(5 * 60);
/// Connections in a row that brought nothing before the taker gives up.
const MOST_EMPTY: u32 = 5;

/// What the end of a connection over which the host already gave was.
fn ended(connection: &Connection) -> Problem {
    if hung_up(connection) {
        Problem::HungUp
    } else {
        Problem::Lost
    }
}

/// [`fetch`], again after a lost connection for at most `comeback` each time: the host
/// waits for it, and the blobs that came stay.
#[allow(clippy::too_many_arguments)]
pub async fn fetch_lasting(
    endpoint: &Endpoint,
    giver: EndpointAddr,
    handoff_id: &str,
    expected_manifest_sha256: &str,
    blobs_dir: &Path,
    tell: Tell,
    cancel: CancelToken,
    connect_deadline: Duration,
    comeback: Duration,
) -> Result<HandoffManifest, Problem> {
    // The bytes shown last, to see whether a connection brought any.
    let shown = Arc::new(AtomicU64::new(0));
    let tell: Tell = {
        let shown = Arc::clone(&shown);
        Arc::new(move |taken| {
            shown.store(taken.bytes, Ordering::Relaxed);
            tell(taken);
        })
    };
    // Since when the host is away; none while the first connection still goes.
    let mut away: Option<tokio::time::Instant> = None;
    let (mut tried, mut empty) = (0, 0);
    loop {
        let before = shown.load(Ordering::Relaxed);
        let fetched = fetch(
            endpoint,
            giver.clone(),
            handoff_id,
            expected_manifest_sha256,
            blobs_dir,
            Arc::clone(&tell),
            cancel.clone(),
            connect_deadline,
        )
        .await;
        match fetched {
            Err(Problem::Lost) => {
                empty = if shown.load(Ordering::Relaxed) > before {
                    0
                } else {
                    empty + 1
                };
                if empty >= MOST_EMPTY {
                    return Err(Problem::Lost);
                }
                tried = 0;
                away = Some(tokio::time::Instant::now());
            }
            // Not reached yet, or its last session is not over for it.
            Err(problem @ (Problem::NoNetwork | Problem::Dropped)) => match away {
                Some(since) if since.elapsed() < comeback => tried += 1,
                Some(_) => return Err(Problem::Lost),
                None => return Err(problem),
            },
            other => return other,
        }
        tokio::select! {
            () = cancel.cancelled() => return Err(Problem::Stopped),
            () = tokio::time::sleep(again_in(tried)) => {}
        }
    }
}

/// Connects to `giver`, verifies `manifest` against `expected_manifest_sha256`,
/// and downloads all missing blobs into `blobs_dir` with resume and full
/// SHA-256 verification.
#[allow(clippy::too_many_arguments)]
pub async fn fetch(
    endpoint: &Endpoint,
    giver: EndpointAddr,
    handoff_id: &str,
    expected_manifest_sha256: &str,
    blobs_dir: &Path,
    tell: Tell,
    cancel: CancelToken,
    connect_deadline: Duration,
) -> Result<HandoffManifest, Problem> {
    let target_id = giver.id;
    let connection = tokio::select! {
        () = cancel.cancelled() => return Err(Problem::Stopped),
        conn = timeout(connect_deadline, endpoint.connect(giver, ALPN)) => match conn {
            Ok(Ok(c)) => c,
            _ => return Err(Problem::NoNetwork),
        },
    };
    if connection.remote_id() != target_id {
        connection.close(1u32.into(), b"wrong key");
        return Err(Problem::NoNetwork);
    }

    let Ok((mut ctrl_send, mut ctrl_recv)) = connection.open_bi().await else {
        return Err(Problem::Dropped);
    };
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        handoff_id: handoff_id.to_owned(),
        manifest_sha256: expected_manifest_sha256.to_owned(),
    };
    if write_frame(&mut ctrl_send, &hello, MAX_SMALL)
        .await
        .is_err()
    {
        return Err(Problem::Dropped);
    }
    let answer = match timeout(
        ANSWER_DEADLINE,
        read_frame::<Answer>(&mut ctrl_recv, MAX_ANSWER),
    )
    .await
    {
        Ok(Ok(a)) => a,
        Ok(Err(super::wire::FrameError::Io)) | Err(_) => return Err(Problem::Dropped),
        Ok(Err(_)) => return Err(Problem::BadManifest),
    };
    drop(ctrl_recv);
    if !answer.accepted {
        connection.close(0u32.into(), b"refused");
        return Err(Problem::Refused(
            answer.refusal.unwrap_or(Refusal::BadFrame),
        ));
    }
    let Some(manifest) = answer.manifest else {
        return Err(Problem::BadManifest);
    };
    if validate_manifest(&manifest, expected_manifest_sha256).is_err() {
        connection.close(1u32.into(), b"bad manifest");
        return Err(Problem::BadManifest);
    }

    fs::create_dir_all(blobs_dir).map_err(|_| Problem::Disk)?;
    let mut wanted = BTreeMap::new();
    for entry in &manifest.files {
        wanted.insert(entry.sha256.clone(), entry.size);
    }
    let already = held_bytes(blobs_dir, &wanted);
    let total_bytes: u64 = wanted.values().copied().sum();
    let remaining_bytes = total_bytes.saturating_sub(already);
    if safety::ensure_space(blobs_dir, remaining_bytes).is_err() {
        connection.close(1u32.into(), b"disk full");
        return Err(Problem::Disk);
    }

    let missing: Vec<(String, u64)> = wanted
        .iter()
        .filter(|(sha, size)| !whole(blobs_dir, sha, **size))
        .map(|(sha, size)| (sha.clone(), *size))
        .collect();
    let total_files = wanted.len() as u64;
    let initial_files = total_files.saturating_sub(missing.len() as u64);

    if write_frame(
        &mut ctrl_send,
        &Taking {
            bytes: remaining_bytes,
            files: missing.len() as u64,
        },
        MAX_SMALL,
    )
    .await
    .is_err()
    {
        return Err(ended(&connection));
    }

    let bytes_done = Arc::new(AtomicU64::new(already));
    let files_done = Arc::new(AtomicU64::new(initial_files));
    tell(Taken {
        bytes: already,
        total_bytes,
        files: initial_files,
        total_files,
    });

    let queue = Arc::new(Mutex::new(missing.into_iter()));
    let failure: Arc<Mutex<Option<Problem>>> = Arc::new(Mutex::new(None));
    let mut workers = Vec::with_capacity(AT_ONCE);
    for _ in 0..AT_ONCE {
        let conn = connection.clone();
        let queue = Arc::clone(&queue);
        let failure = Arc::clone(&failure);
        let bytes_done = Arc::clone(&bytes_done);
        let files_done = Arc::clone(&files_done);
        let blobs = blobs_dir.to_path_buf();
        let tell = Arc::clone(&tell);
        let cancel = cancel.clone();
        workers.push(tokio::spawn(async move {
            loop {
                if cancel.is_cancelled() {
                    let mut guard = failure.lock().await;
                    if guard.is_none() {
                        *guard = Some(Problem::Stopped);
                    }
                    return;
                }
                if failure.lock().await.is_some() {
                    return;
                }
                let next = queue.lock().await.next();
                let Some((sha, size)) = next else {
                    return;
                };
                match download_blob(
                    &conn,
                    &blobs,
                    &sha,
                    size,
                    &bytes_done,
                    total_bytes,
                    &files_done,
                    total_files,
                    &tell,
                    &cancel,
                )
                .await
                {
                    Ok(()) => {
                        let f = files_done.fetch_add(1, Ordering::Relaxed) + 1;
                        tell(Taken {
                            bytes: bytes_done.load(Ordering::Relaxed).min(total_bytes),
                            total_bytes,
                            files: f.min(total_files),
                            total_files,
                        });
                    }
                    Err(err) => {
                        let mut guard = failure.lock().await;
                        if guard.is_none() {
                            *guard = Some(err);
                        }
                        return;
                    }
                }
            }
        }));
    }
    for worker in workers {
        let _ = worker.await;
    }
    if let Some(err) = *failure.lock().await {
        let err = match err {
            Problem::Dropped => ended(&connection),
            other => other,
        };
        // The last bytes too: [`fetch_lasting`] sees by them that the connection brought
        // some.
        tell(Taken {
            bytes: bytes_done.load(Ordering::Relaxed).min(total_bytes),
            total_bytes,
            files: files_done.load(Ordering::Relaxed).min(total_files),
            total_files,
        });
        connection.close(1u32.into(), b"failed");
        return Err(err);
    }

    let _ = write_frame(&mut ctrl_send, &Done { done: true }, MAX_SMALL).await;
    let _ = ctrl_send.finish();
    let _ = timeout(Duration::from_secs(2), connection.closed()).await;
    connection.close(0u32.into(), b"done");
    Ok(manifest)
}

#[allow(clippy::too_many_arguments)]
async fn download_blob(
    connection: &Connection,
    blobs: &Path,
    sha: &str,
    expected_size: u64,
    bytes_done: &AtomicU64,
    total_bytes: u64,
    files_done: &AtomicU64,
    total_files: u64,
    tell: &Tell,
    cancel: &CancelToken,
) -> Result<(), Problem> {
    let (done_path, part_path) = blob_paths(blobs, sha);
    let mut offset = fs::symlink_metadata(&part_path)
        .ok()
        .filter(fs::Metadata::is_file)
        .map_or(0, |m| m.len());
    if offset > expected_size {
        let _ = fs::remove_file(&part_path);
        offset = 0;
    }

    let Ok((mut send, mut recv)) = connection.open_bi().await else {
        return Err(Problem::Dropped);
    };
    if write_frame(
        &mut send,
        &Get {
            sha256: sha.to_owned(),
            offset,
        },
        MAX_SMALL,
    )
    .await
    .is_err()
    {
        return Err(Problem::Dropped);
    }
    let _ = send.finish();

    let header = match timeout(STALL, read_frame::<Sending>(&mut recv, MAX_SMALL)).await {
        Ok(Ok(h)) => h,
        _ => return Err(Problem::Dropped),
    };
    if !header.found || header.size != expected_size {
        return Err(Problem::BadFile);
    }

    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(offset > 0)
        .write(true)
        .truncate(offset == 0)
        .open(&part_path)
        .await
        .map_err(|_| Problem::Disk)?;

    let mut remaining = expected_size - offset;
    let mut buf = vec![0u8; 64 * 1024];
    let mut last_tell = tokio::time::Instant::now();
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
        let read = tokio::select! {
            () = cancel.cancelled() => return Err(Problem::Stopped),
            r = timeout(STALL, recv.read(&mut buf[..want])) => r,
        };
        let n = match read {
            Ok(Ok(Some(n))) if n > 0 => n,
            _ => return Err(Problem::Dropped),
        };
        file.write_all(&buf[..n]).await.map_err(|_| Problem::Disk)?;
        remaining -= n as u64;
        let b = bytes_done.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
        if last_tell.elapsed() >= Duration::from_millis(200) {
            last_tell = tokio::time::Instant::now();
            tell(Taken {
                bytes: b.min(total_bytes),
                total_bytes,
                files: files_done.load(Ordering::Relaxed).min(total_files),
                total_files,
            });
        }
    }
    file.flush().await.map_err(|_| Problem::Disk)?;
    drop(file);

    // Reject trailing bytes beyond promised size.
    let mut extra = [0u8; 1];
    if let Ok(Ok(Some(n))) = timeout(Duration::from_secs(2), recv.read(&mut extra)).await
        && n > 0
    {
        let _ = fs::remove_file(&part_path);
        return Err(Problem::BadFile);
    }

    // Re-hash the entire `.part` file from byte 0 before promoting it to `<sha256>`.
    let verified = verify_sha256(&part_path, sha, expected_size).await?;
    if !verified {
        let _ = fs::remove_file(&part_path);
        return Err(Problem::BadFile);
    }
    fs::rename(&part_path, &done_path).map_err(|_| Problem::Disk)?;
    Ok(())
}

async fn verify_sha256(
    path: &Path,
    expected_sha: &str,
    expected_size: u64,
) -> Result<bool, Problem> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|_| Problem::Disk)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).await.map_err(|_| Problem::Disk)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok(total == expected_size && hex::encode(hasher.finalize()) == expected_sha)
}
