//! Verified, cancellable artifact downloads
//! doc 10 "Sharing is measured, not inferred").
//!
//! - Requests are deduplicated by canonical path; conflicting metadata for one
//!   path or digest is `METADATA_CONFLICT`.
//! - Existing files are reused only after their size and digest are verified.
//! - Bytes stream to a job-owned `.part` file while being hashed; a file is
//!   renamed into place only after its size and digest match. Commit is the one
//!   short step that cancellation does not interrupt.
//! - At most `concurrency` downloads run at once; transient failures are retried
//!   a bounded number of times with jittered backoff or `Retry-After`; a digest
//!   mismatch is retried once from scratch.
//! - A broken transfer continues from the bytes already on disk: only
//!   a `206` with the exact `Content-Range` is taken, the bytes on disk are
//!   hashed again first, and any other answer starts from zero. Big pieces of
//!   a failed, cancelled or interrupted job are kept for the next one
//!   ([`partial`]).
//! - Progress is aggregated and reported at most every `progress_interval`.
//! - While the game runs, runs take fewer streams and share one speed limit
//! ([`quiet`]).

pub mod cancel;
pub mod files;
pub mod partial;
pub mod quiet;
pub mod receipt;
pub mod transport;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha1::Digest as _;
use tokio::io::AsyncWriteExt;
use tokio::task::JoinSet;
use url::Url;
use uuid::Uuid;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::plan::PlannedArtifact;
use crate::mirror::Route;
use crate::net::SourcePolicy;
use crate::storage::models::{ArtifactRole, HashAlgorithm};
use crate::storage::paths::{DataRoot, Sha1, Sha256, is_within};
pub use cancel::CancelToken;
use files::FileState;
use transport::{Failure, HttpTransport};

/// Expected content digest.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Digest {
    Sha1(Sha1),
    Sha256(Sha256),
}

impl Digest {
    pub fn algorithm(&self) -> HashAlgorithm {
        match self {
            Self::Sha1(_) => HashAlgorithm::Sha1,
            Self::Sha256(_) => HashAlgorithm::Sha256,
        }
    }

    pub fn hex(&self) -> &str {
        match self {
            Self::Sha1(d) => d.as_str(),
            Self::Sha256(d) => d.as_str(),
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Sha1(_) => "sha1",
            Self::Sha256(_) => "sha256",
        }
    }
}

enum Hasher {
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
}

impl Hasher {
    fn new(digest: &Digest) -> Self {
        match digest {
            Digest::Sha1(_) => Self::Sha1(sha1::Sha1::new()),
            Digest::Sha256(_) => Self::Sha256(sha2::Sha256::new()),
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Sha1(h) => h.update(bytes),
            Self::Sha256(h) => h.update(bytes),
        }
    }

    fn finish(self) -> String {
        match self {
            Self::Sha1(h) => hex::encode(h.finalize()),
            Self::Sha256(h) => hex::encode(h.finalize()),
        }
    }
}

/// One file to place at a canonical location under DATA_ROOT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRequest {
    pub source: SourcePolicy,
    pub url: Url,
    /// `/`-separated path relative to DATA_ROOT.
    pub path: String,
    pub size: u64,
    pub digest: Digest,
    /// What progress calls the file instead of its stored name (an asset's
    /// logical name, since objects are stored by hash); display only.
    pub label: Option<String>,
}

impl DownloadRequest {
    /// A Mojang artifact from a game plan; the URL is checked against `source`.
    pub fn from_planned(artifact: &PlannedArtifact, source: SourcePolicy) -> LauncherResult<Self> {
        Ok(Self {
            source,
            url: source.check(&artifact.url)?,
            path: artifact.path.clone(),
            size: artifact.size,
            digest: Digest::Sha1(artifact.sha1.clone()),
            label: label(artifact.role, artifact.provenance.as_deref()),
        })
    }

    /// The name progress shows while this file downloads.
    fn display_name(&self) -> String {
        self.label.clone().unwrap_or_else(|| file_name(&self.path))
    }
}

/// The display label of a planned or locked artifact: asset objects are named
/// by hash on disk, so they show their logical name instead.
pub fn label(role: ArtifactRole, provenance: Option<&str>) -> Option<String> {
    (role == ArtifactRole::AssetObject)
        .then_some(provenance)
        .flatten()
        .map(file_name)
}

/// Resolves a relative managed path, refusing anything that could leave the root.
pub fn resolve_managed_path(root: &DataRoot, relative: &str) -> LauncherResult<PathBuf> {
    let unsafe_path = || {
        LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "A planned file location is not safe.",
        )
    };
    let mut path = root.path().to_path_buf();
    for part in relative.split('/') {
        let ok = !part.is_empty()
            && part != "."
            && part != ".."
            && part.len() <= 255
            && !part
                .chars()
                .any(|c| matches!(c, '\\' | ':' | '\0') || c.is_control());
        if !ok {
            return Err(unsafe_path());
        }
        path.push(part);
    }
    if !is_within(root.path(), &path) {
        return Err(unsafe_path());
    }
    Ok(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadPhase {
    CheckingFiles,
    Downloading,
}

/// Aggregate progress of one download run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub phase: DownloadPhase,
    /// Bytes counted toward missing files; never exceeds the total, even with retries.
    pub downloaded_bytes: u64,
    pub total_download_bytes: u64,
    /// Files verified as present, either reused or newly committed.
    pub verified_files: u64,
    pub total_files: u64,
    pub bytes_per_second: Option<u64>,
    /// Names of the files being downloaded right now.
    pub current_files: Vec<String>,
}

pub trait ProgressSink: Send + Sync {
    fn progress(&self, progress: &DownloadProgress);

    /// An existing file had the wrong content and will be replaced.
    fn corrupt(&self, _path: &str) {}

    /// How fast the files came: told once, also of a run that failed or was cancelled.
    fn speed(&self, _speed: &Speed) {}

    /// Where the files of this run are noted for the console's steps.
    fn files(&self) -> Option<Arc<files::FileLog>> {
        None
    }

    /// Whether `bytes` in `files` may be downloaded now; `false` cancels the
    /// run. Asked once the missing files are known.
    fn approve(&self, _bytes: u64, _files: u64) -> Approval<'_> {
        Box::pin(std::future::ready(true))
    }
}

/// The answer of [`ProgressSink::approve`].
pub type Approval<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send + 'a>>;

/// What came over the network in one run, in how long, and from where. Written to the
/// log: a report of a player who waited long then says how fast it was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Speed {
    pub took: Duration,
    /// All bytes received, including unfinished files.
    pub received: u64,
    /// The finished files and their bytes, by [`crate::stats::FileSource::word`].
    pub sources: BTreeMap<&'static str, (u64, u64)>,
}

impl std::fmt::Display for Speed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::state::mib;
        let secs = self.took.as_secs_f64();
        let rate = (self.received as f64 / secs.max(0.1)) as u64;
        write!(
            f,
            "{} came in {secs:.1} s ({}/s)",
            mib(self.received),
            mib(rate)
        )?;
        for (source, (files, bytes)) in &self.sources {
            write!(f, ", {source}: {files} file(s), {}", mib(*bytes))?;
        }
        Ok(())
    }
}

/// Discards progress.
pub struct NoProgress;

impl ProgressSink for NoProgress {
    fn progress(&self, _progress: &DownloadProgress) {}
}

/// Measured result of a successful run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadReport {
    pub unique_files: u64,
    pub reused_files: u64,
    pub downloaded_files: u64,
    /// Unique bytes newly committed.
    pub committed_bytes: u64,
    /// All bytes received, including failed attempts.
    pub network_bytes: u64,
    pub attempts: u64,
    pub retries: u64,
    /// Files that existed with wrong content and were replaced (at most 100 listed).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corrupt_paths: Vec<String>,
}

const MAX_REPORTED_PATHS: usize = 100;

enum FileCheck {
    Valid,
    Missing,
    /// Present with the wrong type, size or digest.
    Invalid,
}

/// Returns available bytes on the filesystem holding `path`, if known.
pub type SpaceProbe = fn(&Path) -> Option<u64>;

/// Asks the filesystem that holds `path` itself: sysinfo's disk list leaves out
/// tmpfs and other filesystems a data directory may live on, and would then
/// report the free space of the parent mount.
#[cfg(unix)]
pub fn available_space(path: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(path).ok()?;
    let free = stat.f_bavail.saturating_mul(stat.f_frsize);
    // macOS frees "purgeable" space (snapshots, caches) when it is needed; `statvfs`
    // leaves it out, Finder and sysinfo (the volume's capacity for important use) count it.
    #[cfg(target_os = "macos")]
    let free = std::fs::canonicalize(path)
        .ok()
        .and_then(|path| {
            sysinfo::Disks::new_with_refreshed_list()
                .list()
                .iter()
                .filter(|d| path.starts_with(d.mount_point()))
                .max_by_key(|d| d.mount_point().as_os_str().len())
                .map(sysinfo::Disk::available_space)
        })
        .map_or(free, |important| important.max(free));
    Some(free)
}

/// Windows lists every volume, so the longest matching mount point is the one.
#[cfg(not(unix))]
pub fn available_space(path: &Path) -> Option<u64> {
    disk_of(path).map(|(_, free)| free)
}

/// Which disk holds `path`, to tell two disks apart, and its free bytes.
#[cfg(unix)]
pub fn disk_of(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    let disk = std::fs::metadata(path).ok()?.dev();
    Some((disk, available_space(path)?))
}

/// Which disk holds `path` (where it is mounted) and its free bytes.
#[cfg(not(unix))]
pub fn disk_of(path: &Path) -> Option<(PathBuf, u64)> {
    let path = real_path(path)?;
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| (d.mount_point().to_path_buf(), d.available_space()))
}

/// The path behind every link and junction, since the data folder may be a junction to
/// another disk, in the form mount points have: `canonicalize` answers with a verbatim
/// `\\?\D:\…`, which never starts with `D:\`. A path without a drive stays as it was
/// given, only absolute. `None` for a folder on a network share, which is on none of this
/// computer's disks.
#[cfg(not(unix))]
fn real_path(path: &Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let real = std::fs::canonicalize(path).ok()?;
    if let Some(Component::Prefix(prefix)) = real.components().next()
        && matches!(prefix.kind(), Prefix::VerbatimUNC(..) | Prefix::UNC(..))
    {
        return None;
    }
    let plain = real
        .to_str()
        .and_then(|real| real.strip_prefix(r"\\?\"))
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'));
    match plain {
        Some(plain) => Some(PathBuf::from(plain)),
        None => std::path::absolute(path).ok(),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ExecutorConfig {
    pub concurrency: usize,
    /// Small files ([`crate::mirror::SMALL_FILE`]) on top of `concurrency`: each one
    /// mostly waits for its answer, so more of them at once cost little.
    pub more_small: usize,
    /// Retries after transient failures (connection, timeout, 5xx, 429).
    pub max_retries: u32,
    pub backoff_base: Duration,
    /// A longer `Retry-After` fails the file instead of waiting.
    pub max_retry_after: Duration,
    /// Maximum time without receiving any bytes.
    pub stall_timeout: Duration,
    pub progress_interval: Duration,
    /// Free space kept on top of the missing bytes.
    pub disk_reserve: u64,
    pub space_probe: SpaceProbe,
    /// A smaller start of a file is brought again instead of continued, and
    /// an attempt bringing less counts toward `max_retries`.
    pub resume_min: u64,
    /// Attempts of one file at most, however much each one brought.
    pub max_attempts: u32,
    /// How long a file no source answers for goes on being asked for, with
    /// longer and longer pauses, before the whole job fails; zero gives up after
    /// `max_retries`. See [`ExecutorConfig::patient`].
    pub patience: Duration,
    /// Slows down while the game runs; `None` always goes at full speed.
    pub quiet: Option<&'static quiet::Quiet>,
}

/// The longest pause between two rounds of a file that waits ([`ExecutorConfig::patience`]).
const MAX_PAUSE: Duration = Duration::from_secs(20);

impl ExecutorConfig {
    /// For what the player waits for in Downloads: a connection that drops for a
    /// minute does not end an installation, the file is asked for again until it
    /// comes. What runs on the way to a game start keeps the default, so a start
    /// without internet is not held up.
    pub fn patient() -> Self {
        Self {
            // Unit tests of other parts check what a failed download does.
            patience: if cfg!(test) {
                Duration::ZERO
            } else {
                Duration::from_secs(5 * 60)
            },
            ..Self::default()
        }
    }
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        Self {
            concurrency: 8,
            more_small: 16,
            max_retries: 3,
            backoff_base: Duration::from_millis(500),
            max_retry_after: Duration::from_secs(60),
            stall_timeout: Duration::from_secs(60),
            progress_interval: Duration::from_millis(100),
            disk_reserve: 256 * 1024 * 1024,
            space_probe: available_space,
            resume_min: 1024 * 1024,
            max_attempts: 60,
            patience: Duration::ZERO,
            // Unit tests share one process with app states that play games.
            quiet: if cfg!(test) {
                None
            } else {
                Some(quiet::shared())
            },
        }
    }
}

#[derive(Default)]
struct Counters {
    credited: AtomicU64,
    verified: AtomicU64,
    network: AtomicU64,
    committed: AtomicU64,
    downloaded_files: AtomicU64,
    attempts: AtomicU64,
    retries: AtomicU64,
    /// A file waited for the game's speed limit.
    paced: std::sync::atomic::AtomicBool,
    /// File names in flight, for the download manager.
    active: std::sync::Mutex<Vec<String>>,
    /// The list the console shows.
    files: std::sync::OnceLock<Arc<files::FileLog>>,
    /// Finished files and their bytes by source ([`Speed::sources`]).
    sources: std::sync::Mutex<BTreeMap<&'static str, (u64, u64)>>,
}

impl Counters {
    fn active(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn sources(&self) -> std::sync::MutexGuard<'_, BTreeMap<&'static str, (u64, u64)>> {
        self.sources
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The last path component, the name a user recognizes.
fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// Progress credit for one file: the furthest any attempt got, so retries never
/// push the aggregate past the total.
struct Credit<'a> {
    counters: &'a Counters,
    best: u64,
}

impl Credit<'_> {
    fn reached(&mut self, bytes: u64) {
        if bytes > self.best {
            self.counters
                .credited
                .fetch_add(bytes - self.best, Ordering::Relaxed);
            self.best = bytes;
        }
    }
}

enum WorkerResult {
    Done,
    Cancelled,
    Failed(LauncherError),
}

fn cancelled_error() -> LauncherError {
    LauncherError::new(ErrorCode::OperationCancelled, "The download was cancelled.")
}

fn conflict(path: &str) -> LauncherError {
    LauncherError::new(
        ErrorCode::MetadataConflict,
        "Metadata lists the same file with different sizes or hashes.",
    )
    .with_detail("path", path.to_owned())
}

pub struct Executor {
    transport: HttpTransport,
    root: DataRoot,
    config: ExecutorConfig,
}

impl Executor {
    pub fn new(transport: HttpTransport, root: DataRoot, config: ExecutorConfig) -> Self {
        Self {
            transport,
            root,
            config,
        }
    }

    /// Deduplicates and validates requests without touching the network.
    fn prepare(
        &self,
        requests: Vec<DownloadRequest>,
    ) -> LauncherResult<Vec<(DownloadRequest, PathBuf)>> {
        let mut by_path: BTreeMap<String, DownloadRequest> = BTreeMap::new();
        let mut sizes: BTreeMap<(&'static str, String), u64> = BTreeMap::new();
        for request in requests {
            let key = (request.digest.label(), request.digest.hex().to_owned());
            if *sizes.entry(key).or_insert(request.size) != request.size {
                return Err(conflict(&request.path));
            }
            match by_path.get(&request.path) {
                Some(existing)
                    if existing.size != request.size || existing.digest != request.digest =>
                {
                    return Err(conflict(&request.path));
                }
                Some(_) => {}
                None => {
                    by_path.insert(request.path.clone(), request);
                }
            }
        }
        by_path
            .into_values()
            .map(|r| {
                let destination = resolve_managed_path(&self.root, &r.path)?;
                Ok((r, destination))
            })
            .collect()
    }

    /// Ensures every requested file is present and verified. Partial content
    /// never reaches a final path; verified files are kept on every outcome.
    pub async fn run(
        &self,
        job: Uuid,
        requests: Vec<DownloadRequest>,
        cancel: &CancelToken,
        sink: &dyn ProgressSink,
    ) -> LauncherResult<DownloadReport> {
        let items = self.prepare(requests)?;
        let running = match self.config.quiet {
            Some(quiet) => {
                let path = self.root.download_speed();
                let _ = tokio::task::spawn_blocking(move || quiet.load(&path)).await;
                Some(quiet.enter())
            }
            None => None,
        };
        let result = self.run_prepared(job, items, cancel, sink).await;
        drop(running);
        // Staging belongs to this job only; committed files are elsewhere.
        // Big pieces of what did not finish wait for the next job.
        let (root, reserve, probe) = (
            self.root.clone(),
            self.config.disk_reserve,
            self.config.space_probe,
        );
        let _ = tokio::task::spawn_blocking(move || {
            let staging = root.download_staging(job);
            if partial::keep_from(&root, &staging) > 0 {
                partial::prune(&root, reserve, probe(root.path()));
            }
            let _ = std::fs::remove_dir_all(staging);
        })
        .await;
        result
    }

    async fn run_prepared(
        &self,
        job: Uuid,
        items: Vec<(DownloadRequest, PathBuf)>,
        cancel: &CancelToken,
        sink: &dyn ProgressSink,
    ) -> LauncherResult<DownloadReport> {
        // A job cancelled before it starts does nothing, also when every file is
        // already there: the checks below could end before they see the cancel.
        if cancel.is_cancelled() {
            return Err(cancelled_error());
        }
        let counters = Arc::new(Counters::default());
        let total_files = items.len() as u64;
        let progress = |phase, total_bytes, rate| DownloadProgress {
            phase,
            downloaded_bytes: counters.credited.load(Ordering::Relaxed),
            total_download_bytes: total_bytes,
            verified_files: counters.verified.load(Ordering::Relaxed),
            total_files,
            bytes_per_second: rate,
            current_files: counters.active().clone(),
        };

        // Phase 1: verify what is already present.
        sink.progress(&progress(DownloadPhase::CheckingFiles, 0, None));
        let mut missing = Vec::new();
        let mut corrupt = Vec::new();
        let mut checks = JoinSet::new();
        let mut queue = items.into_iter();
        let mut check_ticker = tokio::time::interval(self.config.progress_interval);
        check_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            while checks.len() < self.config.concurrency {
                let Some((request, destination)) = queue.next() else {
                    break;
                };
                checks.spawn_blocking(move || {
                    let valid = verify_file(&destination, request.size, &request.digest);
                    (request, destination, valid)
                });
            }
            let next = tokio::select! {
                next = checks.join_next() => next,
                _ = check_ticker.tick() => {
                    sink.progress(&progress(DownloadPhase::CheckingFiles, 0, None));
                    continue;
                }
                () = cancel.cancelled() => return Err(cancelled_error()),
            };
            let Some(joined) = next else { break };
            let (request, destination, valid) = joined
                .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?;
            match valid? {
                FileCheck::Valid => {
                    counters.verified.fetch_add(1, Ordering::Relaxed);
                }
                FileCheck::Missing => missing.push((request, destination)),
                FileCheck::Invalid => {
                    sink.corrupt(&request.path);
                    if corrupt.len() < MAX_REPORTED_PATHS {
                        corrupt.push(request.path.clone());
                    }
                    missing.push((request, destination));
                }
            }
        }
        let reused = counters.verified.load(Ordering::Relaxed);
        let total_bytes: u64 = missing.iter().map(|(r, _)| r.size).sum();

        // Phase 2: make sure the missing bytes fit.
        if !missing.is_empty()
            && let Some(available) = (self.config.space_probe)(self.root.path())
        {
            let required = total_bytes.saturating_add(self.config.disk_reserve);
            // Kept pieces give way to a download that needs their room.
            let available = if available < required {
                let (root, probe) = (self.root.clone(), self.config.space_probe);
                tokio::task::spawn_blocking(move || {
                    partial::prune(&root, required, Some(available));
                    probe(root.path())
                })
                .await
                .ok()
                .flatten()
                .unwrap_or(available)
            } else {
                available
            };
            if available < required {
                return Err(LauncherError::new(
                    ErrorCode::DiskFull,
                    "There is not enough free disk space for the download.",
                )
                .with_detail("requiredBytes", i64::try_from(required).unwrap_or(i64::MAX))
                .with_detail(
                    "availableBytes",
                    i64::try_from(available).unwrap_or(i64::MAX),
                ));
            }
        }

        // On a metered connection a big download waits for the user.
        if !missing.is_empty() {
            let approved = tokio::select! {
                approved = sink.approve(total_bytes, missing.len() as u64) => approved,
                () = cancel.cancelled() => false,
            };
            if !approved {
                return Err(cancelled_error());
            }
        }

        // Phase 3: download with bounded concurrency.
        let stop = CancelToken::new();
        let started = Instant::now();
        let mut ticker = tokio::time::interval(self.config.progress_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let rate = || {
            let secs = started.elapsed().as_secs_f64();
            (secs >= 1.0).then(|| (counters.network.load(Ordering::Relaxed) as f64 / secs) as u64)
        };
        // The same content at several paths downloads once, into its one part name
        // (two workers on one part would truncate each other), then is copied over.
        let mut first: BTreeMap<(&'static str, String), PathBuf> = BTreeMap::new();
        let mut copies = Vec::new();
        let missing: Vec<_> = missing
            .into_iter()
            .filter_map(|(request, destination)| {
                let key = (request.digest.label(), request.digest.hex().to_owned());
                if let Some(source) = first.get(&key) {
                    copies.push((request, source.clone(), destination));
                    return None;
                }
                first.insert(key, destination.clone());
                Some((request, destination))
            })
            .collect();
        sink.progress(&progress(DownloadPhase::Downloading, total_bytes, None));
        if let Some(log) = sink.files() {
            let _ = counters.files.set(log);
        }
        let mut workers = JoinSet::new();
        // Big files and small ones go side by side, so neither waits for all the other.
        let (small, big): (Vec<_>, Vec<_>) = missing
            .into_iter()
            .partition(|(request, _)| request.size <= crate::mirror::SMALL_FILE);
        let (mut small, mut big) = (small.into_iter(), big.into_iter());
        let big_running = Arc::new(());
        let mut failure: Option<LauncherError> = None;
        let mut incomplete = false;
        // A run slowed for the game does not tell how fast the line is.
        let mut slowed = false;
        loop {
            let streams = match self.config.quiet {
                Some(quiet) => quiet.streams(self.config.concurrency),
                None => self.config.concurrency,
            };
            slowed |= streams < self.config.concurrency;
            let most = if streams < self.config.concurrency {
                streams
            } else {
                streams + self.config.more_small
            };
            while workers.len() < most && !stop.is_cancelled() {
                // While small files wait too, big ones take half of the usual streams.
                let room = if small.len() > 0 {
                    streams.div_ceil(2)
                } else {
                    streams
                };
                let running = Arc::strong_count(&big_running) - 1;
                let (next, mark) = if running < room && big.len() > 0 {
                    (big.next(), Some(Arc::clone(&big_running)))
                } else {
                    (small.next(), None)
                };
                let Some((request, destination)) = next else {
                    break;
                };
                let worker = Worker {
                    transport: self.transport.clone(),
                    root: self.root.clone(),
                    config: self.config,
                    job,
                    counters: Arc::clone(&counters),
                    stop: stop.clone(),
                };
                workers.spawn(async move {
                    let _mark = mark;
                    worker.download(request, destination).await
                });
            }
            if workers.is_empty() {
                incomplete |= small.len() + big.len() > 0;
                break;
            }
            tokio::select! {
                joined = workers.join_next() => match joined {
                    Some(Ok(WorkerResult::Done)) | None => {}
                    Some(Ok(WorkerResult::Cancelled)) => incomplete = true,
                    Some(Ok(WorkerResult::Failed(error))) => {
                        incomplete = true;
                        failure.get_or_insert(error);
                        stop.cancel();
                    }
                    Some(Err(_)) => {
                        incomplete = true;
                        failure.get_or_insert(LauncherError::internal("A download stopped unexpectedly."));
                        stop.cancel();
                    }
                },
                _ = ticker.tick() => sink.progress(&progress(DownloadPhase::Downloading, total_bytes, rate())),
                () = cancel.cancelled(), if !stop.is_cancelled() => stop.cancel(),
            }
        }
        sink.progress(&progress(DownloadPhase::Downloading, total_bytes, rate()));
        if total_bytes > 0 {
            sink.speed(&Speed {
                took: started.elapsed(),
                received: counters.network.load(Ordering::Relaxed),
                sources: counters.sources().clone(),
            });
        }
        if let Some(error) = failure {
            return Err(error);
        }
        // A cancel that raced the last commit reports the actual success.
        if incomplete {
            return Err(cancelled_error());
        }
        if !copies.is_empty() {
            let staging = self.root.download_staging(job);
            let copied = Arc::clone(&counters);
            tokio::task::spawn_blocking(move || {
                for (index, (request, source, destination)) in copies.into_iter().enumerate() {
                    copy_committed(&staging, index, &request, &source, &destination)?;
                    copied.credited.fetch_add(request.size, Ordering::Relaxed);
                    copied.verified.fetch_add(1, Ordering::Relaxed);
                    copied.committed.fetch_add(request.size, Ordering::Relaxed);
                }
                Ok::<_, LauncherError>(())
            })
            .await
            .map_err(|_| LauncherError::internal("Copying a game file stopped unexpectedly."))??;
            sink.progress(&progress(DownloadPhase::Downloading, total_bytes, rate()));
        }
        let network = counters.network.load(Ordering::Relaxed);
        if let Some(quiet) = self.config.quiet
            && !slowed
            && !counters.paced.load(Ordering::Relaxed)
            && let Some(speed) = quiet.measured(network, started.elapsed())
        {
            let path = self.root.download_speed();
            let _ = tokio::task::spawn_blocking(move || quiet::Quiet::save(&path, speed)).await;
        }
        Ok(DownloadReport {
            unique_files: total_files,
            reused_files: reused,
            downloaded_files: counters.downloaded_files.load(Ordering::Relaxed),
            committed_bytes: counters.committed.load(Ordering::Relaxed),
            network_bytes: counters.network.load(Ordering::Relaxed),
            attempts: counters.attempts.load(Ordering::Relaxed),
            retries: counters.retries.load(Ordering::Relaxed),
            corrupt_paths: corrupt,
        })
    }
}

/// Puts the content just committed at `source` at another path that asks for the
/// same digest: copied to a staging file, checked again, then renamed into place.
fn copy_committed(
    staging: &Path,
    index: usize,
    request: &DownloadRequest,
    source: &Path,
    destination: &Path,
) -> LauncherResult<()> {
    let storage = |e: std::io::Error| LauncherError::from_io(&e, "Saving a download failed");
    std::fs::create_dir_all(staging).map_err(storage)?;
    // Never a part name: what is left of it is not kept for a later try.
    let temp = staging.join(format!("copy-{index}.tmp"));
    std::fs::copy(source, &temp).map_err(storage)?;
    // Windows flushes a file only through a handle that may write it.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&temp)
        .and_then(|file| file.sync_all())
        .map_err(storage)?;
    if !matches!(
        verify_file(&temp, request.size, &request.digest)?,
        FileCheck::Valid
    ) {
        let _ = std::fs::remove_file(&temp);
        return Err(LauncherError::new(
            ErrorCode::HashMismatch,
            "A downloaded file did not match its expected checksum.",
        )
        .with_detail("algorithm", request.digest.label()));
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(storage)?;
    }
    crate::storage::atomic::rename(&temp, destination).map_err(storage)
}

/// Whether `path` is a regular file with the expected size and digest.
fn verify_file(path: &Path, size: u64, digest: &Digest) -> LauncherResult<FileCheck> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(FileCheck::Missing),
        Err(e) => return Err(LauncherError::from_io(&e, "Checking a game file failed")),
    };
    if !metadata.is_file() || metadata.len() != size {
        return Ok(FileCheck::Invalid);
    }
    let mut file = std::fs::File::open(path)
        .map_err(|e| LauncherError::from_io(&e, "Checking a game file failed"))?;
    let mut hasher = Hasher::new(digest);
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|e| LauncherError::from_io(&e, "Checking a game file failed"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(if hasher.finish() == digest.hex() {
        FileCheck::Valid
    } else {
        FileCheck::Invalid
    })
}

/// Hashes the first `len` bytes of `path`: the start of a file to continue.
fn hash_prefix(path: &Path, len: u64, digest: &Digest) -> std::io::Result<Hasher> {
    let mut reader = std::fs::File::open(path)?.take(len);
    let mut hasher = Hasher::new(digest);
    let mut buffer = vec![0u8; 256 * 1024];
    let mut read = 0u64;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        read += n as u64;
    }
    if read == len {
        Ok(hasher)
    } else {
        Err(std::io::ErrorKind::UnexpectedEof.into())
    }
}

/// What one file's attempts know of its bytes on disk.
#[derive(Default)]
struct Piece {
    /// A continued file failed its check: from now on from zero only.
    no_resume: bool,
    /// The cache of kept pieces was looked at.
    looked: bool,
    /// The piece came from that cache.
    taken: bool,
    /// A source answered a request for the rest with the whole file.
    refused: bool,
    /// Where the last attempt started.
    from: u64,
    /// What the last attempt received.
    brought: u64,
    /// The last attempt waited for the game's speed limit: its time does not
    /// tell how fast the source is.
    paced: bool,
    /// A copy from an edge's cache did not check out: the mirror itself from
    /// now on.
    no_cache: bool,
}

/// What ends an attempt that still brings bytes.
#[derive(Clone, Copy)]
struct Watch<'a> {
    /// A source far too slow for anyone, when there is another one.
    slow: bool,
    /// The routing that knows how fast the other side brings the host's files.
    behind: Option<(&'a crate::mirror::Routing, &'a str)>,
}

/// How often a transfer that brings nothing is held against the other side.
const LOOK: Duration = Duration::from_secs(1);

impl Watch<'_> {
    /// See [`crate::mirror::Routing::behind`].
    fn is_behind(
        &self,
        route: Route,
        size: u64,
        there: u64,
        here: (u64, u64),
        elapsed: Duration,
    ) -> bool {
        self.behind.is_some_and(|(routing, host)| {
            routing.behind(host, route == Route::Mirror, size, there, here, elapsed)
        })
    }
}

fn resume_counted(word: &str) {
    crate::stats::count(&crate::stats::Note::Event {
        area: crate::stats::Area::Resume,
        word,
    });
}

struct Worker {
    transport: HttpTransport,
    root: DataRoot,
    config: ExecutorConfig,
    job: Uuid,
    counters: Arc<Counters>,
    stop: CancelToken,
}

impl Worker {
    async fn download(&self, request: DownloadRequest, destination: PathBuf) -> WorkerResult {
        let name = request.display_name();
        self.counters.active().push(name.clone());
        let log = self.counters.files.get();
        let note = log.map_or(0, |log| log.begin(&name, request.size));
        let result = self.download_file(request, destination, note).await;
        if let Some(log) = log {
            match &result {
                WorkerResult::Done => log.set(note, FileState::Done),
                WorkerResult::Failed(_) => log.set(note, FileState::Failed),
                WorkerResult::Cancelled => log.forget(note),
            }
        }
        let mut active = self.counters.active();
        if let Some(index) = active.iter().position(|n| *n == name) {
            active.remove(index);
        }
        result
    }

    async fn download_file(
        &self,
        request: DownloadRequest,
        destination: PathBuf,
        note: u64,
    ) -> WorkerResult {
        let mut credit = Credit {
            counters: &self.counters,
            best: 0,
        };
        // In a later round each source is asked once.
        let asked = |rounds: u32| {
            if rounds > 0 {
                self.config.max_retries
            } else {
                0
            }
        };
        let mut transient = 0u32;
        let mut integrity_retried = false;
        let mut piece = Piece::default();
        let mut tries = 0u32;
        // Where this file comes from: the origin, a public
        // mirror of game files or our mirror, and whether each was tried, so a
        // failing one hands over to the next once.
        let routing = Arc::clone(self.transport.routing());
        let public = Arc::clone(self.transport.public_mirror());
        let host = request.url.host_str().unwrap_or_default().to_owned();
        // Sources the mirror does not copy go to their origin only. A file of
        // the catalog served from R2 has our server as its reserve instead,
        // whatever the mirror setting.
        let reserve = request.source == SourcePolicy::ModsCatalog
            && crate::mods::reserve_url(&request.url).is_some();
        let mirror = (routing.mirror_allowed() && request.source.mirrored()) || reserve;
        // Files the mirror copies tell how fast their host is against it.
        let measured = mirror && !reserve;
        // A public mirror only for a file of known SHA-1 that it copies, and
        // never in "origin only".
        let copied = routing.mirror_allowed()
            && public.copies(
                request.source,
                &request.url,
                matches!(request.digest, Digest::Sha1(_)),
            );
        // On an edge, the catalog's reserve comes first: it is the edge's
        // cache, and R2 is behind Cloudflare, which the edge does better than.
        let (first, mut on_the_way) = if measured {
            routing.file_route(&host, request.size)
        } else if reserve
            && self
                .transport
                .edge_cached(request.source, &request.url, Route::Mirror)
        {
            (Route::Mirror, None)
        } else {
            (Route::Origin, None)
        };
        // The order of the sources: a public mirror comes before ours wherever
        // ours would come, unless the player put ours first.
        let order = match first {
            Route::Origin => [Route::Origin, Route::Public, Route::Mirror],
            _ if routing.mode() == crate::mirror::DownloadSource::MirrorFirst => {
                [Route::Mirror, Route::Public, Route::Origin]
            }
            _ => [Route::Public, Route::Mirror, Route::Origin],
        };
        let (mut origin_tried, mut mirror_tried, mut public_tried) = (false, false, false);
        let allowed = |source: Route| match source {
            Route::Origin => true,
            Route::Mirror => mirror,
            Route::Public => copied && public.ready(),
        };
        let mut route = order
            .into_iter()
            .find(|source| allowed(*source))
            .unwrap_or(Route::Origin);
        let mut origin_unanswered = 0u32;
        // The origin handed the file over only for being very slow: it still
        // brings it if the mirror cannot.
        let mut origin_slow = false;
        // How often the file moved to the other side of the comparison: there, and
        // back if that was no better.
        let mut moved = 0u32;
        // The mirror failed while it was only compared: the origin at once.
        let mut handed_back = false;
        // Since when no source answers for the file, and the rounds of all the
        // sources made since (`ExecutorConfig::patience`).
        let mut unanswered: Option<std::time::Instant> = None;
        let mut rounds = 0u32;
        loop {
            if self.stop.is_cancelled() {
                return WorkerResult::Cancelled;
            }
            self.counters.attempts.fetch_add(1, Ordering::Relaxed);
            tries += 1;
            if let Some(file) = &mut on_the_way {
                file.moved(route != Route::Origin);
            }
            match route {
                Route::Origin => origin_tried = true,
                Route::Mirror => mirror_tried = true,
                Route::Public => public_tried = true,
            }
            // The next source, if it is allowed and was not tried yet.
            let next = |origin_tried: bool, mirror_tried: bool, public_tried: bool| {
                order.into_iter().find(|source| {
                    *source != route
                        && allowed(*source)
                        && !match source {
                            Route::Origin => origin_tried,
                            Route::Mirror => mirror_tried,
                            Route::Public => public_tried,
                        }
                })
            };
            // A very slow origin hands the file to a mirror, unless the
            // mirrors were asked already; a very slow public mirror to the next.
            let watch_slow = match route {
                Route::Origin => {
                    (routing.mirror_allowed() && request.source.mirrored() && !mirror_tried)
                        || (copied && !public_tried)
                }
                Route::Public => next(origin_tried, mirror_tried, public_tried).is_some(),
                Route::Mirror => false,
            };
            let ours = route == Route::Mirror
                || self
                    .transport
                    .edge_cached(request.source, &request.url, route);
            if ours {
                let turn = routing.ask_ours();
                if !turn.is_zero() {
                    tokio::select! {
                        () = tokio::time::sleep(turn) => {}
                        () = self.stop.cancelled() => return WorkerResult::Cancelled,
                    }
                }
            }
            let failure = match self
                .attempt(
                    &request,
                    &destination,
                    &mut credit,
                    route,
                    Watch {
                        slow: watch_slow,
                        behind: (measured && moved < 2 && route != Route::Public)
                            .then_some((routing.as_ref(), host.as_str())),
                    },
                    &mut piece,
                )
                .await
            {
                Ok(took) => {
                    if piece.from > 0 {
                        resume_counted(if piece.taken { "kept" } else { "continued" });
                    }
                    // Files by source, for the anonymous statistics: a
                    // file asked of the edge's cache counts as the cache.
                    let source = match route {
                        _ if !piece.no_cache
                            && self
                                .transport
                                .edge_cached(request.source, &request.url, route) =>
                        {
                            crate::stats::FileSource::Cache
                        }
                        Route::Origin => crate::stats::FileSource::Origin,
                        Route::Public => crate::stats::FileSource::Public,
                        Route::Mirror => crate::stats::FileSource::Mirror,
                    };
                    crate::stats::file_downloaded(source);
                    {
                        let mut sources = self.counters.sources();
                        let (files, bytes) = sources.entry(source.word()).or_default();
                        *files += 1;
                        *bytes += request.size;
                    }
                    match route {
                        Route::Origin if measured && !piece.paced => {
                            routing.origin_served(&host, request.size, took);
                        }
                        Route::Origin => routing.origin_worked(&host),
                        Route::Mirror if measured && !piece.paced => {
                            routing.mirror_served(&host, request.size, took);
                        }
                        Route::Mirror => {}
                        // In a trial it stands for the mirrors.
                        Route::Public => {
                            if measured && !piece.paced {
                                routing.mirror_served(&host, request.size, took);
                            }
                            if public.served() {
                                routing.changed();
                            }
                        }
                    }
                    self.counters.verified.fetch_add(1, Ordering::Relaxed);
                    self.counters
                        .downloaded_files
                        .fetch_add(1, Ordering::Relaxed);
                    self.counters
                        .committed
                        .fetch_add(request.size, Ordering::Relaxed);
                    return WorkerResult::Done;
                }
                Err(Failure::Behind) => {
                    moved += 1;
                    let from = route;
                    route = if from == Route::Mirror {
                        Route::Origin
                    } else {
                        // Never none: only a file the mirror has is compared.
                        next(origin_tried, false, public_tried).unwrap_or(Route::Mirror)
                    };
                    if from == Route::Mirror && piece.brought == 0 {
                        routing.mirror_failed(&host);
                    }
                    // Nothing failed there: it may still be asked if this one fails.
                    if from == Route::Mirror {
                        mirror_tried = false;
                    } else {
                        origin_tried = false;
                    }
                    self.counters.retries.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                Err(failure) => failure,
            };
            if route == Route::Mirror && measured && !matches!(failure, Failure::Cancelled) {
                if failure.too_many() {
                    routing.mirror_busy(&host);
                } else {
                    routing.mirror_failed(&host);
                }
                // No retries at a mirror that was only compared, which some networks cut:
                // the origin brings the file, and the mirror stays its reserve.
                if on_the_way.is_some()
                    && !handed_back
                    && !origin_tried
                    && matches!(failure, Failure::Transient { .. })
                {
                    handed_back = true;
                    mirror_tried = false;
                    route = Route::Origin;
                    self.counters.retries.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            }
            let other = next(origin_tried, mirror_tried, public_tried);
            // A public mirror gets one attempt a file, its limits are few, and
            // anything that went wrong there (a wrong file, a refused
            // redirect, a rest) hands the file to the next source.
            if route == Route::Public
                && !matches!(failure, Failure::Cancelled)
                && let Some(to) = other
            {
                // Its bytes never start the next source's copy.
                let part =
                    self.root
                        .download_part(self.job, request.digest.label(), request.digest.hex());
                let _ = tokio::fs::remove_file(&part).await;
                route = to;
                transient = asked(rounds);
                self.counters.retries.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if route != Route::Origin
                && origin_slow
                && other.is_none()
                && !matches!(failure, Failure::Cancelled | Failure::Fatal(_))
            {
                origin_slow = false;
                route = Route::Origin;
                transient = asked(rounds);
                self.counters.retries.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let slow = matches!(failure, Failure::Slow(_));
            if matches!(failure, Failure::Transient { .. }) {
                if piece.brought >= self.config.resume_min {
                    unanswered = None;
                    rounds = 0;
                } else {
                    unanswered.get_or_insert_with(std::time::Instant::now);
                }
            }
            // The next round of all the sources, or the end of the patience.
            let wait = |rounds: u32| {
                (tries < self.config.max_attempts
                    && unanswered.is_some_and(|since| since.elapsed() < self.config.patience))
                .then(|| backoff(self.config.backoff_base * 2, rounds).min(MAX_PAUSE))
            };
            let mut again = false;
            let mut switch_now = None;
            // `Some(to)`: go to the other source at once; `None`: wait and retry.
            let (switch, delay) = match failure {
                // Moved above, before anything counts as a failure.
                Failure::Behind | Failure::Cancelled => return WorkerResult::Cancelled,
                Failure::Fatal(error) => return WorkerResult::Failed(error),
                Failure::Refused(error) => match other {
                    Some(to) => (Some(to), Duration::ZERO),
                    None => return WorkerResult::Failed(error),
                },
                Failure::Missing(error) | Failure::Slow(error) => match other {
                    Some(to) => (Some(to), Duration::ZERO),
                    // Not there, while a source that may have it did not answer.
                    None => match wait(rounds) {
                        Some(pause) => {
                            again = true;
                            (None, pause)
                        }
                        None => return WorkerResult::Failed(error),
                    },
                },
                // Continued bytes that do not check out are ours to blame,
                // not the source's: once more from zero, from the same one.
                Failure::Integrity(_) if piece.from > 0 && !piece.no_resume => {
                    piece.no_resume = true;
                    (None, Duration::ZERO)
                }
                // A copy from an edge's cache that does not check out: once
                // more from its own address.
                Failure::Integrity(_)
                    if !piece.no_cache
                        && self
                            .transport
                            .edge_cached(request.source, &request.url, route) =>
                {
                    piece.no_cache = true;
                    (None, Duration::ZERO)
                }
                Failure::Integrity(error) => {
                    if let Some(to) = other.filter(|_| route == Route::Origin) {
                        (Some(to), Duration::ZERO)
                    } else if integrity_retried {
                        return WorkerResult::Failed(error);
                    } else {
                        integrity_retried = true;
                        (None, Duration::ZERO)
                    }
                }
                // Offline no source is asked: only a download that waits for the return
                // goes on.
                Failure::Transient { error, .. }
                    if tries >= self.config.max_attempts
                        || (self.config.patience.is_zero() && crate::connectivity::offline()) =>
                {
                    return WorkerResult::Failed(*error);
                }
                // An attempt that moved the file on does not count: the next
                // one continues from where it stopped.
                Failure::Transient { .. } if piece.brought >= self.config.resume_min => {
                    (None, backoff(self.config.backoff_base, 0))
                }
                Failure::Transient { error, retry_after } => {
                    if route == Route::Origin {
                        origin_unanswered += 1;
                    }
                    let origin_done = route == Route::Origin
                        && other.is_some()
                        && origin_unanswered >= crate::mirror::ORIGIN_ATTEMPTS;
                    if let Some(to) =
                        other.filter(|_| origin_done || transient >= self.config.max_retries)
                    {
                        (Some(to), Duration::ZERO)
                    } else if transient >= self.config.max_retries {
                        let Some(pause) = wait(rounds) else {
                            return WorkerResult::Failed(*error);
                        };
                        again = true;
                        (None, pause)
                    } else {
                        let delay = match retry_after {
                            // Too long a wait here: another source, when there
                            // is one, before giving up.
                            Some(wait) if wait > self.config.max_retry_after && other.is_some() => {
                                switch_now = other;
                                Duration::ZERO
                            }
                            Some(wait) if wait > self.config.max_retry_after => {
                                return WorkerResult::Failed(error.with_detail(
                                    "retryAfterSeconds",
                                    i64::try_from(wait.as_secs()).unwrap_or(i64::MAX),
                                ));
                            }
                            Some(wait) => wait,
                            None => backoff(self.config.backoff_base, transient),
                        };
                        if switch_now.is_some() {
                            (switch_now, delay)
                        } else {
                            transient += 1;
                            (None, delay)
                        }
                    }
                }
            };
            if let Some(to) = switch {
                if route == Route::Origin {
                    routing.origin_failed(&host);
                    origin_slow = slow;
                }
                route = to;
                transient = asked(rounds);
            }
            if again {
                rounds += 1;
                (origin_tried, mirror_tried, public_tried) = (false, false, false);
                route = order
                    .into_iter()
                    .find(|source| allowed(*source))
                    .unwrap_or(Route::Origin);
                transient = self.config.max_retries;
            }
            self.counters.retries.fetch_add(1, Ordering::Relaxed);
            if let Some(log) = self.counters.files.get() {
                log.set(note, FileState::Again);
            }
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                () = self.stop.cancelled() => return WorkerResult::Cancelled,
            }
        }
    }

    async fn attempt(
        &self,
        request: &DownloadRequest,
        destination: &Path,
        credit: &mut Credit<'_>,
        route: Route,
        watch: Watch<'_>,
        piece: &mut Piece,
    ) -> Result<Duration, Failure> {
        let part = self
            .root
            .download_part(self.job, request.digest.label(), request.digest.hex());
        let result = self
            .attempt_at(&part, request, destination, credit, route, watch, piece)
            .await;
        // Bytes that failed a check are never continued.
        if matches!(result, Err(Failure::Integrity(_))) {
            let _ = tokio::fs::remove_file(&part).await;
        }
        result
    }

    /// Where the transfer starts: the bytes already on disk when they are
    /// worth continuing and hash as they read, else zero.
    async fn start_of(
        &self,
        part: &Path,
        request: &DownloadRequest,
        piece: &mut Piece,
    ) -> (u64, Hasher) {
        let fresh = || Hasher::new(&request.digest);
        let have = || async {
            match tokio::fs::symlink_metadata(part).await {
                Ok(meta) if meta.file_type().is_file() => Some(meta.len()),
                Ok(_) => {
                    let _ = tokio::fs::remove_dir_all(part).await;
                    let _ = tokio::fs::remove_file(part).await;
                    None
                }
                Err(_) => None,
            }
        };
        let mut on_disk = have().await;
        if !piece.looked && !piece.no_resume {
            piece.looked = true;
            if on_disk.is_none() && request.size >= partial::KEEP_MIN {
                let name = format!("{}-{}.part", request.digest.label(), request.digest.hex());
                let (root, to) = (self.root.clone(), part.to_path_buf());
                piece.taken = tokio::task::spawn_blocking(move || partial::take(&root, &name, &to))
                    .await
                    .unwrap_or(false);
                on_disk = have().await;
            }
        }
        let Some(have) = on_disk.filter(|have| {
            !piece.no_resume && *have >= self.config.resume_min && *have < request.size
        }) else {
            return (0, fresh());
        };
        let (path, digest) = (part.to_path_buf(), request.digest.clone());
        match tokio::task::spawn_blocking(move || hash_prefix(&path, have, &digest)).await {
            Ok(Ok(hasher)) => (have, hasher),
            _ => (0, fresh()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn attempt_at(
        &self,
        part: &Path,
        request: &DownloadRequest,
        destination: &Path,
        credit: &mut Credit<'_>,
        route: Route,
        watch: Watch<'_>,
        piece: &mut Piece,
    ) -> Result<Duration, Failure> {
        let storage = |e: std::io::Error| {
            Failure::Fatal(LauncherError::from_io(&e, "Saving a download failed"))
        };
        piece.from = 0;
        piece.brought = 0;
        piece.paced = false;
        if let Some(parent) = part.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(storage)?;
        }
        let (mut from, mut hasher) = tokio::select! {
            start = self.start_of(part, request, piece) => start,
            () = self.stop.cancelled() => return Err(Failure::Cancelled),
        };
        // From asking to the last byte: what the source took, without the disk.
        let asked = std::time::Instant::now();
        let mut response = {
            let opened =
                self.transport
                    .open(request.source, &request.url, route, from, !piece.no_cache);
            tokio::pin!(opened);
            loop {
                tokio::select! {
                    response = &mut opened => break response?,
                    () = self.stop.cancelled() => return Err(Failure::Cancelled),
                    () = tokio::time::sleep(LOOK), if watch.behind.is_some() => {
                        let left = request.size - from;
                        if watch.is_behind(route, request.size, left, (0, left), asked.elapsed()) {
                            return Err(Failure::Behind);
                        }
                    }
                }
            }
        };
        if from > 0 && response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            // The whole file instead of the rest: from zero, as before.
            if !piece.refused {
                piece.refused = true;
                resume_counted("whole");
            }
            from = 0;
            hasher = Hasher::new(&request.digest);
        }
        piece.from = from;
        if from > 0 {
            let range = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok());
            if !transport::range_matches(range, from, request.size) {
                return Err(Failure::Integrity(
                    LauncherError::new(
                        ErrorCode::HashMismatch,
                        "A download source sent the wrong part of the file.",
                    )
                    .with_detail("check", "range"),
                ));
            }
        }
        if response
            .content_length()
            .is_some_and(|len| len != request.size - from)
        {
            return Err(Failure::Integrity(size_mismatch()));
        }
        let mut file = if from > 0 {
            use tokio::io::AsyncSeekExt;
            let mut file = tokio::fs::OpenOptions::new()
                .write(true)
                .open(part)
                .await
                .map_err(storage)?;
            file.set_len(from).await.map_err(storage)?;
            file.seek(std::io::SeekFrom::Start(from))
                .await
                .map_err(storage)?;
            file
        } else {
            tokio::fs::File::create(part).await.map_err(storage)?
        };
        let mut received = 0u64;
        let started = std::time::Instant::now();
        // Time spent waiting for the game's speed limit is not the source's.
        let mut paused = Duration::ZERO;
        let wait = if watch.slow {
            self.config.stall_timeout.min(crate::mirror::SLOW_AFTER)
        } else {
            self.config.stall_timeout
        };
        // tokio's File writes in the background: on a failure, what was received
        // reaches the disk before the next try reads how much of the file there is.
        let streamed: Result<(), Failure> = async {
            loop {
                let left = request.size - from - received;
                // A start this big is continued at the other side.
                let there = if from + received >= self.config.resume_min && !piece.no_resume {
                    left
                } else {
                    request.size
                };
                let waiting = std::time::Instant::now();
                let chunk = loop {
                    let look = if watch.behind.is_some() && !piece.paced {
                        LOOK
                    } else {
                        wait
                    };
                    let chunk = tokio::select! {
                        chunk = tokio::time::timeout(
                            look.min(wait.saturating_sub(waiting.elapsed())),
                            response.chunk(),
                        ) => chunk,
                        () = self.stop.cancelled() => return Err(Failure::Cancelled),
                    };
                    if chunk.is_ok() || waiting.elapsed() >= wait {
                        break chunk;
                    }
                    let here = (received, left);
                    if watch.is_behind(route, request.size, there, here, started.elapsed()) {
                        return Err(Failure::Behind);
                    }
                };
                let chunk = match chunk {
                    Err(_) if watch.slow => return Err(Failure::Slow(slow())),
                    Err(_) => {
                        return Err(Failure::transient(
                            LauncherError::new(
                                ErrorCode::NetworkError,
                                "A download stopped receiving data. Check the internet connection and try again.",
                            )
                            .with_detail("transport", "stall"),
                        ));
                    }
                    Ok(Err(error)) => return Err(transport::classify(&error)),
                    Ok(Ok(None)) => break,
                    Ok(Ok(Some(chunk))) => chunk,
                };
                received += chunk.len() as u64;
                self.counters
                    .network
                    .fetch_add(chunk.len() as u64, Ordering::Relaxed);
                crate::traffic::record(request.source, chunk.len() as u64);
                if from + received > request.size {
                    return Err(Failure::Integrity(size_mismatch()));
                }
                hasher.update(&chunk);
                file.write_all(&chunk).await.map_err(storage)?;
                piece.brought = received;
                credit.reached(from + received);
                if let Some(wait) = self.config.quiet.and_then(|q| q.pace(chunk.len() as u64)) {
                    piece.paced = true;
                    self.counters.paced.store(true, Ordering::Relaxed);
                    let waited = std::time::Instant::now();
                    tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        () = self.stop.cancelled() => return Err(Failure::Cancelled),
                    }
                    paused += waited.elapsed();
                }
                let left = request.size - from - received;
                let there = if from + received >= self.config.resume_min && !piece.no_resume {
                    left
                } else {
                    request.size
                };
                if !piece.paced
                    && left > 0
                    && watch.is_behind(
                        route,
                        request.size,
                        there,
                        (received, left),
                        started.elapsed(),
                    )
                {
                    return Err(Failure::Behind);
                }
                if watch.slow
                    && crate::mirror::very_slow(
                        started.elapsed().saturating_sub(paused),
                        received,
                        left,
                    )
                {
                    return Err(Failure::Slow(slow()));
                }
            }
            if from + received < request.size {
                return Err(Failure::transient(
                    LauncherError::new(
                        ErrorCode::NetworkError,
                        "A download ended early. Check the internet connection and try again.",
                    )
                    .with_detail("transport", "short_read"),
                ));
            }
            Ok(())
        }
        .await;
        if let Err(failure) = streamed {
            let _ = file.flush().await;
            return Err(failure);
        }
        let took = asked.elapsed().saturating_sub(paused);
        file.sync_all().await.map_err(storage)?;
        drop(file);
        if hasher.finish() != request.digest.hex() {
            return Err(Failure::Integrity(
                LauncherError::new(
                    ErrorCode::HashMismatch,
                    "A downloaded file did not match its expected checksum.",
                )
                .with_detail("algorithm", request.digest.label()),
            ));
        }
        // Commit: a same-filesystem rename, never interrupted by cancellation.
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(storage)?;
        }
        // Antivirus software often opens a file it has just seen written.
        let started = std::time::Instant::now();
        let mut tries = 0;
        while let Err(error) = tokio::fs::rename(part, destination).await {
            match crate::storage::atomic::busy_pause(&error, started, tries) {
                Some(pause) => {
                    tokio::time::sleep(pause).await;
                    tries += 1;
                }
                None => return Err(storage(error)),
            }
        }
        Ok(took)
    }
}

pub(crate) fn slow() -> LauncherError {
    LauncherError::new(
        ErrorCode::NetworkError,
        "A download source was very slow. Check the internet connection and try again.",
    )
    .with_detail("transport", "slow")
}

fn size_mismatch() -> LauncherError {
    LauncherError::new(
        ErrorCode::HashMismatch,
        "A downloaded file did not have its expected size.",
    )
    .with_detail("check", "size")
}

/// Exponential backoff with ±50 % jitter.
fn backoff(base: Duration, retry: u32) -> Duration {
    let mut random = [0u8; 4];
    let jitter = if getrandom::fill(&mut random).is_ok() {
        f64::from(u32::from_le_bytes(random)) / f64::from(u32::MAX)
    } else {
        0.5
    };
    base.mul_f64(f64::from(2u32.saturating_pow(retry.min(10))) * (0.5 + jitter))
}
