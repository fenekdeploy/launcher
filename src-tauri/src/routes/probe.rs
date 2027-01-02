//! Which way works best: the same 256 KB file (`shared/routes.md`,
//! «The probe») from Cloudflare and from every edge at once. Cloudflare stays
//! the way unless it fails the probe or an edge brings the file at least
//! [`FASTER_BY`] times as fast; the choice is kept, so the next start begins
//! with it. The ways are measured again every [`AGAIN_AFTER`], when the network
//! comes back, and after [`FAILURES`] failures of the way in use within
//! [`FAILURE_WINDOW`].

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};

use super::{DOMAIN, Service, Why};
use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;

/// The probe's path on every way.
pub const PROBE_PATH: &str = "/probe/256k.bin";
const PROBE_BYTES: usize = 262_144;
/// Its SHA-256, as `shared/routes.md` names it.
const PROBE_SUM: &str = "664951b921353ccc2e5ec8f58c07a564334e2ca88daae9febafe81591e330102";
/// A way that answers nothing or brings nothing for this long, or not the whole
/// file in [`PROBE_LIMIT`], fails: a cut connection often stalls after its first
/// kilobytes (16 KB on some networks).
const PROBE_STALL: Duration = Duration::from_secs(8);
const PROBE_LIMIT: Duration = Duration::from_secs(30);
/// An edge is chosen when it is this many times as fast as Cloudflare.
pub const FASTER_BY: u32 = 2;
/// The thresholds of a source that is down.
pub const FAILURE_WINDOW: Duration = crate::mirror::FAILURE_WINDOW;
pub const FAILURES: usize = crate::mirror::FAILURES_TO_DOWN;
/// How often Cloudflare and the edges are measured again.
pub const AGAIN_AFTER: Duration = Duration::from_secs(3600);
/// Where the choice is kept: an edge's id, or nothing for Cloudflare.
const CHOSEN: &str = "shared/route";

/// `https://upd[.<id>].lapi.sh/probe/256k.bin`.
pub fn probe_url(way: Option<&str>) -> String {
    url(way, PROBE_PATH)
}

/// The signed list of the ways, on `way`: a small file whose any answer shows that the
/// way works.
pub fn list_url(way: Option<&str>) -> String {
    url(way, super::PATH)
}

fn url(way: Option<&str>, path: &str) -> String {
    match way {
        Some(id) => format!("https://{}.{id}.{DOMAIN}{path}", Service::Upd.name()),
        None => format!("https://{}.{DOMAIN}{path}", Service::Upd.name()),
    }
}

/// Every way to our update server: Cloudflare (`None`) and the edges that carry it.
pub fn ways() -> Vec<Option<String>> {
    std::iter::once(None)
        .chain(
            super::edges()
                .into_iter()
                .filter(|edge| edge.services.contains(&Service::Upd))
                .map(|edge| Some(edge.id)),
        )
        .collect()
}

/// Whether `body` is the probe.
pub fn probe_ok(body: &[u8]) -> bool {
    body.len() == PROBE_BYTES && hex::encode(Sha256::digest(body)) == PROBE_SUM
}

/// How long `way` took to bring the whole probe; `None` when it failed.
pub async fn measure(client: &PublicClient, way: Option<&str>) -> Option<Duration> {
    let url = SourcePolicy::Routes.check(&probe_url(way)).ok()?;
    let started = Instant::now();
    let fetch = async {
        // No answer at all counts as a stall too: a way whose packets are dropped
        // must not hold the choice for the client's longer connect timeout.
        let mut response = tokio::time::timeout(PROBE_STALL, client.get(&url).ok()?.send())
            .await
            .ok()?
            .ok()?;
        if response.status() != reqwest::StatusCode::OK
            || response
                .content_length()
                .is_some_and(|n| n != PROBE_BYTES as u64)
        {
            return None;
        }
        let mut body = Vec::with_capacity(PROBE_BYTES);
        while let Some(chunk) = tokio::time::timeout(PROBE_STALL, response.chunk())
            .await
            .ok()?
            .ok()?
        {
            crate::traffic::record(SourcePolicy::Routes, chunk.len() as u64);
            if body.len() + chunk.len() > PROBE_BYTES {
                return None;
            }
            body.extend_from_slice(&chunk);
        }
        probe_ok(&body).then(|| started.elapsed())
    };
    tokio::time::timeout(PROBE_LIMIT, fetch)
        .await
        .ok()
        .flatten()
}

/// The way to use after a measurement, from each way's time (`None` for
/// Cloudflare, an edge's id otherwise), and why. `None` when no way brought
/// the probe: the way in use stays.
pub fn decide(results: &[(Option<String>, Option<Duration>)]) -> Option<(Option<String>, Why)> {
    let cloudflare = results
        .iter()
        .find(|(way, _)| way.is_none())
        .and_then(|(_, took)| *took);
    let best = results
        .iter()
        .filter_map(|(way, took)| Some((way.as_ref()?, (*took)?)))
        .min_by_key(|(_, took)| *took);
    match (cloudflare, best) {
        (Some(cloudflare), Some((id, edge))) if edge.saturating_mul(FASTER_BY) <= cloudflare => {
            Some((Some(id.clone()), Why::EdgeFaster))
        }
        (Some(_), _) => Some((None, Why::CloudflareWorks)),
        (None, Some((id, _))) => Some((Some(id.clone()), Why::CloudflareFailed)),
        (None, None) => None,
    }
}

/// When the way in use failed lately.
static FAILED: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());

fn failed_at(now: Instant) {
    let mut failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    failed.retain(|t| now.saturating_duration_since(*t) < FAILURE_WINDOW);
    failed.push_back(now);
    while failed.len() > FAILURES {
        failed.pop_front();
    }
}

fn failing_at(now: Instant) -> bool {
    let failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    failed
        .iter()
        .filter(|t| now.saturating_duration_since(**t) < FAILURE_WINDOW)
        .count()
        >= FAILURES
}

/// Wakes the background route probe task when failures hit threshold or the
/// user switches back to automatic route selection.
static WAKE: std::sync::LazyLock<tokio::sync::Notify> =
    std::sync::LazyLock::new(tokio::sync::Notify::new);

/// A request to one of our services on the way in use got no answer.
pub fn failed() {
    let now = Instant::now();
    failed_at(now);
    if failing_at(now) {
        WAKE.notify_one();
    }
}

/// A request to one of our services on the way in use timed out: no answer, or
/// silence after the first bytes, the way a dropped or throttled route behaves.
/// One is enough to measure at once (a measurement keeps Cloudflare unless it
/// fails the probe): waiting for a second timeout cost players a minute or two
/// in the outage drill.
pub fn timed_out() {
    ask();
}

/// Whether the way in use failed [`FAILURES`] times within [`FAILURE_WINDOW`]:
/// time to measure again.
pub fn failing() -> bool {
    failing_at(Instant::now())
}

/// The player went back to the launcher's own choice, or the way in use timed out:
/// measure soon.
static ASKED: AtomicBool = AtomicBool::new(false);

/// Asks for a measurement at the next look.
pub fn ask() {
    ASKED.store(true, Ordering::Relaxed);
    WAKE.notify_one();
}

/// Rings when a measurement ends, whatever it found.
static MEASURED: std::sync::LazyLock<tokio::sync::Notify> =
    std::sync::LazyLock::new(tokio::sync::Notify::new);

/// Asks for a measurement now and waits for it to end, at most `limit`: a
/// request that timed out is asked again on the way it chose.
pub async fn measure_now(limit: Duration) {
    // Offline no way is measured.
    if crate::connectivity::offline() {
        return;
    }
    let ended = MEASURED.notified();
    tokio::pin!(ended);
    ended.as_mut().enable();
    ask();
    let _ = tokio::time::timeout(limit, ended).await;
}

/// How long a request that timed out waits for the measurement: the probe's
/// own stall time and a little more.
pub const MEASURE_WAIT: Duration = Duration::from_secs(12);

/// Waits until a probe wake-up arrives or `timeout` elapses.
pub async fn wait_or_timeout(timeout: Duration) {
    tokio::select! {
        () = WAKE.notified() => {}
        () = tokio::time::sleep(timeout) => {}
    }
}

/// Whether a measurement was asked for since the last look.
pub fn asked() -> bool {
    ASKED.swap(false, Ordering::Relaxed)
}

fn forget_failures() {
    FAILED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn chosen_path(root: &DataRoot) -> Option<std::path::PathBuf> {
    crate::download::resolve_managed_path(root, CHOSEN).ok()
}

/// The edge chosen before, when the kept choice names one.
fn read_chosen(root: &DataRoot) -> Option<String> {
    let path = chosen_path(root)?;
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(std::fs::File::open(path).ok()?, 16),
        &mut text,
    )
    .ok()?;
    let id = text.trim();
    super::id_ok(id).then(|| id.to_owned())
}

/// Whether a measurement completed within [`AGAIN_AFTER`] according to the
/// persisted `shared/route` timestamp, allowing warm restarts to skip re-probing.
pub fn recently_measured(root: &DataRoot) -> bool {
    let Some(path) = chosen_path(root) else {
        return false;
    };
    let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) else {
        return false;
    };
    modified.elapsed().is_ok_and(|age| age < AGAIN_AFTER)
}

/// Starts with the way chosen before, when the list in use still names it
/// and the player picked none.
pub fn load_chosen(root: &DataRoot) {
    if let Some(id) = read_chosen(root) {
        super::choose(Some(&id), Why::Kept);
    }
}

fn keep_chosen(root: &DataRoot, way: Option<&str>) {
    if let Some(path) = chosen_path(root)
        && path
            .parent()
            .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
    {
        let _ = crate::storage::atomic::write(&path, way.unwrap_or_default().as_bytes());
    }
}

/// Measures every way at once and uses the best, as [`decide`] says. The way
/// now in use when it changed, `None` when it stayed. Nothing is measured
/// while the player's pick sets the way, nor when the list names no edge.
pub async fn measure_and_choose(root: &DataRoot, client: &PublicClient) -> Option<Option<String>> {
    let chosen = choose_by_measuring(root, client).await;
    MEASURED.notify_waiters();
    chosen
}

async fn choose_by_measuring(root: &DataRoot, client: &PublicClient) -> Option<Option<String>> {
    if super::pinned() {
        return None;
    }
    let ways = ways();
    if ways.len() == 1 {
        // No edge: Cloudflare, whatever it does.
        forget_failures();
        let before = super::current();
        if !super::choose(None, Why::NoEdges) || before.is_none() {
            return None;
        }
        keep_chosen(root, None);
        return Some(None);
    }
    let times =
        futures_util::future::join_all(ways.iter().map(|way| measure(client, way.as_deref())))
            .await;
    forget_failures();
    let results: Vec<_> = ways.into_iter().zip(times).collect();
    let Some((way, why)) = decide(&results) else {
        super::stays(Why::NothingAnswered);
        return None;
    };
    let before = super::current();
    if !super::choose(way.as_deref(), why) {
        return None;
    }
    // Always refresh the file's mtime so a restart within AGAIN_AFTER skips re-probing.
    keep_chosen(root, way.as_deref());
    (way != before).then_some(way)
}

#[cfg(test)]
pub(super) mod test_hooks {
    use super::*;

    pub fn failed_at(now: Instant) {
        super::failed_at(now);
    }

    pub fn failing_at(now: Instant) -> bool {
        super::failing_at(now)
    }

    pub fn forget() {
        forget_failures();
    }

    pub fn keep(root: &DataRoot, way: Option<&str>) {
        keep_chosen(root, way);
    }

    pub fn read(root: &DataRoot) -> Option<String> {
        read_chosen(root)
    }
}
