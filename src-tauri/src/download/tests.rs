//! Fixture HTTP suite for the download executor: corruption, short reads,
//! stalls, retries, cancellation, redirects, duplicates and bounds.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha1::Digest as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::receipt::{JobReceipt, JobState, list, reconcile_jobs};
use super::*;
use crate::storage::models::OperationKind;

/// What the fixture server sends for one request.
#[derive(Clone)]
pub(crate) enum Reply {
    Body(Vec<u8>),
    Status(u16, Vec<(&'static str, String)>),
    /// Declares `declared` bytes, sends `body`, then closes.
    Short {
        declared: usize,
        body: Vec<u8>,
    },
    /// Sends `first`, then waits before sending the rest.
    Stall {
        body: Vec<u8>,
        first: usize,
        wait: Duration,
    },
    /// Sends `chunk` bytes at a time with `wait` after each.
    Crawl {
        body: Vec<u8>,
        chunk: usize,
        wait: Duration,
    },
    Redirect(String),
    /// Answers a `Range: bytes=<n>-` with `206` and the rest, as a CDN does.
    Ranged(Vec<u8>),
    /// Answers a range with `206`, `content_range` and `body`, whatever it asked.
    Partial {
        content_range: String,
        body: Vec<u8>,
    },
    /// `Ranged`, but stops after `first` bytes of what it sends.
    RangedShort {
        body: Vec<u8>,
        first: usize,
    },
}

type Route = Arc<dyn Fn(usize) -> Reply + Send + Sync>;

pub(crate) struct Server {
    base: String,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    hits: Arc<Mutex<HashMap<String, usize>>>,
    /// The start each request asked for, `None` without a range.
    ranges: Arc<Mutex<HashMap<String, Vec<Option<u64>>>>>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

impl Server {
    pub(crate) async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = Self {
            base,
            routes: Arc::default(),
            hits: Arc::default(),
            ranges: Arc::default(),
            active: Arc::default(),
            peak: Arc::default(),
        };
        let ranges = Arc::clone(&server.ranges);
        let (routes, hits, active, peak) = (
            Arc::clone(&server.routes),
            Arc::clone(&server.hits),
            Arc::clone(&server.active),
            Arc::clone(&server.peak),
        );
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let ranges = Arc::clone(&ranges);
                let (routes, hits, active, peak) = (
                    Arc::clone(&routes),
                    Arc::clone(&hits),
                    Arc::clone(&active),
                    Arc::clone(&peak),
                );
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if stream.read(&mut byte).await.unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let line = String::from_utf8_lossy(&head).into_owned();
                    let path = line.split(' ').nth(1).unwrap_or("/").to_owned();
                    let range = line
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("range: bytes=")
                                .map(str::to_owned)
                        })
                        .and_then(|r| {
                            r.trim()
                                .strip_suffix('-')
                                .and_then(|n| n.parse::<u64>().ok())
                        });
                    ranges
                        .lock()
                        .unwrap()
                        .entry(path.clone())
                        .or_default()
                        .push(range);
                    let nth = {
                        let mut hits = hits.lock().unwrap();
                        let n = hits.entry(path.clone()).or_default();
                        *n += 1;
                        *n - 1
                    };
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    let route = routes.lock().unwrap().get(&path).cloned();
                    let reply = route.map_or(Reply::Status(404, vec![]), |r| r(nth));
                    let _ = send(&mut stream, reply, range).await;
                    active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        server
    }

    pub(crate) fn route(&self, path: &str, route: impl Fn(usize) -> Reply + Send + Sync + 'static) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_owned(), Arc::new(route));
    }

    pub(crate) fn serve(&self, path: &str, body: &[u8]) {
        let body = body.to_vec();
        self.route(path, move |_| Reply::Body(body.clone()));
    }

    pub(crate) fn hits(&self, path: &str) -> usize {
        self.hits.lock().unwrap().get(path).copied().unwrap_or(0)
    }

    pub(crate) fn ranges(&self, path: &str) -> Vec<Option<u64>> {
        self.ranges
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn total_hits(&self) -> usize {
        self.hits.lock().unwrap().values().sum()
    }

    pub(crate) fn url(&self, path: &str) -> Url {
        Url::parse(&format!("{}{path}", self.base)).unwrap()
    }
}

async fn send(
    stream: &mut tokio::net::TcpStream,
    reply: Reply,
    range: Option<u64>,
) -> std::io::Result<()> {
    let head = |status: u16, length: usize, extra: &str| {
        format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n{extra}\r\n"
        )
    };
    match reply {
        Reply::Body(body) => {
            stream
                .write_all(head(200, body.len(), "").as_bytes())
                .await?;
            stream.write_all(&body).await?;
        }
        Reply::Status(status, headers) => {
            let extra: String = headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}\r\n"))
                .collect();
            stream.write_all(head(status, 0, &extra).as_bytes()).await?;
        }
        Reply::Short { declared, body } => {
            stream.write_all(head(200, declared, "").as_bytes()).await?;
            stream.write_all(&body).await?;
        }
        Reply::Stall { body, first, wait } => {
            stream
                .write_all(head(200, body.len(), "").as_bytes())
                .await?;
            stream.write_all(&body[..first]).await?;
            stream.flush().await?;
            tokio::time::sleep(wait).await;
            stream.write_all(&body[first..]).await?;
        }
        Reply::Crawl { body, chunk, wait } => {
            stream
                .write_all(head(200, body.len(), "").as_bytes())
                .await?;
            for part in body.chunks(chunk) {
                stream.write_all(part).await?;
                stream.flush().await?;
                tokio::time::sleep(wait).await;
            }
        }
        Reply::Redirect(location) => {
            let extra = format!("Location: {location}\r\n");
            stream.write_all(head(302, 0, &extra).as_bytes()).await?;
        }
        Reply::Ranged(body) if range.is_none_or(|from| from as usize >= body.len()) => {
            stream
                .write_all(head(200, body.len(), "").as_bytes())
                .await?;
            stream.write_all(&body).await?;
        }
        Reply::Ranged(body) => {
            let from = range.unwrap() as usize;
            let extra = format!(
                "Content-Range: bytes {from}-{}/{}\r\n",
                body.len() - 1,
                body.len()
            );
            stream
                .write_all(head(206, body.len() - from, &extra).as_bytes())
                .await?;
            stream.write_all(&body[from..]).await?;
        }
        Reply::RangedShort { body, first } => {
            let from = range.map_or(0, |from| from as usize);
            if from == 0 {
                stream
                    .write_all(head(200, body.len(), "").as_bytes())
                    .await?;
            } else {
                let extra = format!(
                    "Content-Range: bytes {from}-{}/{}\r\n",
                    body.len() - 1,
                    body.len()
                );
                stream
                    .write_all(head(206, body.len() - from, &extra).as_bytes())
                    .await?;
            }
            let end = (from + first).min(body.len());
            stream.write_all(&body[from..end]).await?;
        }
        Reply::Partial {
            content_range,
            body,
        } => {
            let extra = format!("Content-Range: {content_range}\r\n");
            stream
                .write_all(head(206, body.len(), &extra).as_bytes())
                .await?;
            stream.write_all(&body).await?;
        }
    }
    stream.shutdown().await
}

fn sha1_of(bytes: &[u8]) -> Sha1 {
    Sha1::parse(&hex::encode(sha1::Sha1::digest(bytes))).unwrap()
}

pub(crate) fn content(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| seed.wrapping_add((i % 251) as u8))
        .collect()
}

fn request(server: &Server, path: &str, body: &[u8]) -> DownloadRequest {
    let sha = sha1_of(body);
    DownloadRequest {
        source: SourcePolicy::MojangArtifacts,
        url: server.url(path),
        path: format!("shared/libraries/{sha}/artifact.jar"),
        size: body.len() as u64,
        digest: Digest::Sha1(sha),
        label: None,
    }
}

pub(crate) fn fast_config() -> ExecutorConfig {
    ExecutorConfig {
        backoff_base: Duration::from_millis(5),
        stall_timeout: Duration::from_secs(5),
        progress_interval: Duration::from_millis(20),
        space_probe: |_| None,
        more_small: 0,
        ..ExecutorConfig::default()
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: DataRoot,
    server: Server,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        Self {
            _dir: dir,
            root,
            server: Server::start().await,
        }
    }

    fn executor(&self, config: ExecutorConfig) -> Executor {
        Executor::new(HttpTransport::loopback(), self.root.clone(), config)
    }

    async fn run(
        &self,
        config: ExecutorConfig,
        requests: Vec<DownloadRequest>,
    ) -> LauncherResult<DownloadReport> {
        self.executor(config)
            .run(Uuid::new_v4(), requests, &CancelToken::new(), &NoProgress)
            .await
    }

    fn file(&self, request: &DownloadRequest) -> PathBuf {
        resolve_managed_path(&self.root, &request.path).unwrap()
    }

    fn no_staging_left(&self) -> bool {
        std::fs::read_dir(self.root.downloads_dir()).map_or(true, |mut d| d.next().is_none())
    }
}

#[tokio::test]
async fn downloads_are_verified_committed_and_then_reused() {
    let f = Fixture::new().await;
    let (a, b) = (content(1, 200_000), content(2, 5));
    f.server.serve("/a", &a);
    f.server.serve("/b", &b);
    let ra = request(&f.server, "/a", &a);
    let rb = request(&f.server, "/b", &b);
    let report = f
        .run(fast_config(), vec![ra.clone(), rb.clone(), ra.clone()])
        .await
        .unwrap();
    assert_eq!(report.unique_files, 2, "duplicate request deduplicated");
    assert_eq!(report.downloaded_files, 2);
    assert_eq!(report.committed_bytes, 200_005);
    assert_eq!(report.network_bytes, 200_005);
    assert_eq!((f.server.hits("/a"), f.server.hits("/b")), (1, 1));
    assert_eq!(std::fs::read(f.file(&ra)).unwrap(), a);
    assert!(f.no_staging_left());

    // A second job (e.g. another instance) transfers nothing.
    let report = f.run(fast_config(), vec![ra, rb]).await.unwrap();
    assert_eq!((report.reused_files, report.downloaded_files), (2, 0));
    assert_eq!(report.network_bytes, 0);
    assert_eq!(f.server.total_hits(), 2);
}

#[tokio::test]
async fn identical_content_at_two_paths_downloads_once_and_lands_at_both() {
    let f = Fixture::new().await;
    // Big and slow enough that two workers on one part would overlap.
    let body = content(9, 2_000_000);
    f.server.serve("/same.jar", &body);
    let first = request(&f.server, "/same.jar", &body);
    let mut second = first.clone();
    second.path = "instances/one/mods/same.jar".to_owned();
    let config = ExecutorConfig {
        concurrency: 2,
        ..fast_config()
    };
    let report = f
        .run(config, vec![first.clone(), second.clone()])
        .await
        .unwrap();
    assert_eq!(report.unique_files, 2);
    assert_eq!(report.downloaded_files, 1);
    assert_eq!(report.committed_bytes, 4_000_000);
    assert_eq!(f.server.hits("/same.jar"), 1);
    assert_eq!(std::fs::read(f.file(&first)).unwrap(), body);
    assert_eq!(std::fs::read(f.file(&second)).unwrap(), body);
    assert!(f.no_staging_left());
}

#[tokio::test]
async fn identical_content_from_another_url_is_not_fetched_again() {
    let f = Fixture::new().await;
    let a = content(3, 1000);
    f.server.serve("/old/a.jar", &a);
    f.server.serve("/new/a.jar", &a);
    f.run(fast_config(), vec![request(&f.server, "/old/a.jar", &a)])
        .await
        .unwrap();
    let report = f
        .run(fast_config(), vec![request(&f.server, "/new/a.jar", &a)])
        .await
        .unwrap();
    assert_eq!(report.reused_files, 1);
    assert_eq!(f.server.hits("/new/a.jar"), 0);
}

#[tokio::test]
async fn checksum_mismatch_is_retried_once_then_rejected() {
    let f = Fixture::new().await;
    let good = content(4, 4096);
    let mut bad = good.clone();
    bad[100] ^= 0xff;
    let r = request(&f.server, "/x", &good);
    f.server.serve("/x", &bad);
    let error = f.run(fast_config(), vec![r.clone()]).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::HashMismatch);
    assert_eq!(f.server.hits("/x"), 2, "one fresh retry, no more");
    assert!(
        !f.file(&r).exists(),
        "corrupt bytes never reach the final path"
    );
    assert!(f.no_staging_left());

    // Corrupt once, then correct: succeeds after the single retry.
    let (bad, good2) = (bad.clone(), good.clone());
    f.server.route("/y", move |n| {
        Reply::Body(if n == 0 { bad.clone() } else { good2.clone() })
    });
    let r = request(&f.server, "/y", &good);
    let report = f.run(fast_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(report.retries, 1);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), good);
}

#[tokio::test]
async fn wrong_declared_or_actual_size_is_an_integrity_failure() {
    let f = Fixture::new().await;
    let body = content(5, 100);
    let mut r = request(&f.server, "/len", &body);
    r.size = 99;
    f.server.serve("/len", &body);
    let error = f.run(fast_config(), vec![r]).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::HashMismatch);
    assert_eq!(f.server.hits("/len"), 2);
}

#[tokio::test]
async fn short_reads_and_server_errors_are_retried_with_a_limit() {
    let f = Fixture::new().await;
    let body = content(6, 10_000);
    let (b1, b2) = (body.clone(), body.clone());
    f.server.route("/short", move |n| match n {
        0 => Reply::Short {
            declared: b1.len(),
            body: b1[..4000].to_vec(),
        },
        1 => Reply::Status(503, vec![]),
        _ => Reply::Body(b2.clone()),
    });
    let r = request(&f.server, "/short", &body);
    let report = f.run(fast_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(report.attempts, 3);
    assert_eq!(
        report.network_bytes, 14_000,
        "failed attempt bytes are counted"
    );
    assert_eq!(report.committed_bytes, 10_000);

    f.server.route("/down", |_| Reply::Status(503, vec![]));
    let error = f
        .run(
            fast_config(),
            vec![request(&f.server, "/down", &content(60, 10))],
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ServiceUnavailable);
    assert_eq!(
        f.server.hits("/down"),
        4,
        "initial attempt plus three retries"
    );
}

#[tokio::test]
async fn a_not_modified_answer_to_a_plain_request_is_retried() {
    let f = Fixture::new().await;
    let body = content(8, 10_000);
    let b = body.clone();
    f.server.route("/stale", move |n| match n {
        0 => Reply::Status(304, vec![]),
        _ => Reply::Body(b.clone()),
    });
    let report = f
        .run(fast_config(), vec![request(&f.server, "/stale", &body)])
        .await
        .unwrap();
    assert_eq!(report.attempts, 2);
    assert_eq!(report.committed_bytes, 10_000);
    assert_eq!(f.server.hits("/stale"), 2);
}

#[tokio::test]
async fn permanent_errors_are_not_retried() {
    let f = Fixture::new().await;
    let body = content(7, 10);
    let error = f
        .run(fast_config(), vec![request(&f.server, "/missing", &body)])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkError);
    assert_eq!(f.server.hits("/missing"), 1);
}

#[tokio::test]
async fn retry_after_is_honoured_and_bounded() {
    let f = Fixture::new().await;
    let body = content(8, 10);
    let b = body.clone();
    f.server.route("/limited", move |n| {
        if n == 0 {
            Reply::Status(429, vec![("Retry-After", "1".into())])
        } else {
            Reply::Body(b.clone())
        }
    });
    let started = Instant::now();
    f.run(fast_config(), vec![request(&f.server, "/limited", &body)])
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_millis(950));

    f.server.route("/later", |_| {
        Reply::Status(429, vec![("Retry-After", "3600".into())])
    });
    let started = Instant::now();
    let error = f
        .run(
            fast_config(),
            vec![request(&f.server, "/later", &content(80, 10))],
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RateLimited);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "does not wait an hour"
    );
    assert_eq!(f.server.hits("/later"), 1);
}

#[tokio::test]
async fn stalled_transfers_time_out() {
    let f = Fixture::new().await;
    let body = content(9, 1000);
    let b = body.clone();
    f.server.route("/stall", move |_| Reply::Stall {
        body: b.clone(),
        first: 10,
        wait: Duration::from_secs(30),
    });
    let config = ExecutorConfig {
        stall_timeout: Duration::from_millis(200),
        max_retries: 1,
        ..fast_config()
    };
    let started = Instant::now();
    let error = f
        .run(config, vec![request(&f.server, "/stall", &body)])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkError);
    assert_eq!(
        error.safe_details.unwrap().get("transport"),
        Some(&crate::error::SafeValue::Text("stall".into()))
    );
    assert_eq!(f.server.hits("/stall"), 2);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_job_cancelled_before_it_starts_never_reports_success() {
    let f = Fixture::new().await;
    let executor = f.executor(fast_config());
    let cancel = CancelToken::new();
    cancel.cancel();
    // With nothing left to check, the end of the checks races the cancel.
    for _ in 0..50 {
        let error = executor
            .run(Uuid::new_v4(), Vec::new(), &cancel, &NoProgress)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::OperationCancelled);
    }
}

#[tokio::test]
async fn cancel_keeps_verified_files_and_retry_reuses_them() {
    let f = Fixture::new().await;
    let small = content(10, 500);
    let big = content(11, 64 * 1024);
    f.server.serve("/small", &small);
    let b = big.clone();
    f.server.route("/big", move |n| {
        if n == 0 {
            Reply::Stall {
                body: b.clone(),
                first: 1024,
                wait: Duration::from_secs(30),
            }
        } else {
            Reply::Body(b.clone())
        }
    });
    let rs = request(&f.server, "/small", &small);
    let rb = request(&f.server, "/big", &big);
    let executor = Arc::new(f.executor(ExecutorConfig {
        concurrency: 1,
        ..fast_config()
    }));
    let cancel = CancelToken::new();
    let job = Uuid::new_v4();
    let speeds = Arc::new(Speeds::default());
    let task = tokio::spawn({
        let (executor, cancel, requests, speeds) = (
            Arc::clone(&executor),
            cancel.clone(),
            vec![rs.clone(), rb.clone()],
            Arc::clone(&speeds),
        );
        async move { executor.run(job, requests, &cancel, &*speeds).await }
    });
    // Wait until the big transfer has started streaming.
    while f.server.hits("/big") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    cancel.cancel();
    let error = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("cancellation is prompt")
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::OperationCancelled);
    assert!(f.file(&rs).exists(), "verified file retained");
    assert!(!f.file(&rb).exists(), "partial content never marked ready");
    assert!(!f.root.download_staging(job).exists());
    // The log says how fast it was for a cancelled run too, the unfinished file counted.
    let told = std::mem::take(&mut *speeds.0.lock().unwrap());
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].sources, BTreeMap::from([("origin", (1, 500))]));
    assert!((500..64 * 1024).contains(&told[0].received), "{told:?}");
    assert!(told[0].took >= Duration::from_millis(100));

    let report = f.run(fast_config(), vec![rs, rb.clone()]).await.unwrap();
    assert_eq!((report.reused_files, report.downloaded_files), (1, 1));
    assert_eq!(f.server.hits("/small"), 1);
    assert_eq!(std::fs::read(f.file(&rb)).unwrap(), big);
}

#[tokio::test]
async fn redirects_cannot_leave_the_source() {
    let f = Fixture::new().await;
    let body = content(12, 50);
    f.server.serve("/target", &body);
    let port = f.server.base.rsplit(':').next().unwrap().to_owned();
    let inside = format!("{}/target", f.server.base);
    f.server
        .route("/inside", move |_| Reply::Redirect(inside.clone()));
    let outside = format!("http://localhost:{port}/target");
    f.server
        .route("/outside", move |_| Reply::Redirect(outside.clone()));
    f.server.route("/loop", |_| Reply::Redirect("/loop".into()));

    f.run(fast_config(), vec![request(&f.server, "/inside", &body)])
        .await
        .unwrap();
    for path in ["/outside", "/loop"] {
        let error = f
            .run(
                fast_config(),
                vec![request(&f.server, path, &content(13, 50))],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NetworkError, "{path}");
        assert!(error.message.contains("redirected"), "{path}");
    }
    assert_eq!(
        f.server.hits("/outside"),
        1,
        "policy violations are not retried"
    );
    assert_eq!(f.server.hits("/loop"), 1 + crate::net::MAX_REDIRECTS);
    assert_eq!(
        f.server.hits("/target"),
        1,
        "the escaping redirect was never followed"
    );
}

#[tokio::test]
async fn conflicting_metadata_and_unsafe_paths_fail_before_any_request() {
    let f = Fixture::new().await;
    let a = content(14, 10);
    let r = request(&f.server, "/a", &a);
    let mut other_size = r.clone();
    other_size.size += 1;
    other_size.path = "shared/libraries/other/artifact.jar".into();
    let error = f
        .run(fast_config(), vec![r.clone(), other_size])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::MetadataConflict);

    let mut other_digest = request(&f.server, "/b", &content(15, 10));
    other_digest.path = r.path.clone();
    let error = f
        .run(fast_config(), vec![r.clone(), other_digest])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::MetadataConflict);

    for path in [
        "../escape.jar",
        "shared/../../x",
        "/abs",
        "a//b",
        "a\\b",
        "c:x",
    ] {
        let mut bad = r.clone();
        bad.path = path.into();
        assert!(f.run(fast_config(), vec![bad]).await.is_err(), "{path}");
    }
    assert_eq!(f.server.total_hits(), 0);
}

#[tokio::test]
async fn insufficient_disk_space_is_reported_before_downloading() {
    let f = Fixture::new().await;
    let a = content(16, 1000);
    f.server.serve("/a", &a);
    let config = ExecutorConfig {
        space_probe: |_| Some(10),
        disk_reserve: 0,
        ..fast_config()
    };
    let error = f
        .run(config, vec![request(&f.server, "/a", &a)])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskFull);
    assert_eq!(f.server.total_hits(), 0);
}

#[tokio::test]
async fn existing_corrupt_files_are_replaced_and_sha256_is_supported() {
    let f = Fixture::new().await;
    let body = content(17, 3000);
    f.server.serve("/rt", &body);
    let sha256 = Sha256::parse(&hex::encode(sha2::Sha256::digest(&body))).unwrap();
    let r = DownloadRequest {
        source: SourcePolicy::Adoptium,
        url: f.server.url("/rt"),
        path: format!("downloads-cache/{sha256}.tar.gz"),
        size: body.len() as u64,
        digest: Digest::Sha256(sha256),
        label: None,
    };
    let path = f.file(&r);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, content(18, 3000)).unwrap();
    let report = f.run(fast_config(), vec![r]).await.unwrap();
    assert_eq!(report.downloaded_files, 1);
    assert_eq!(std::fs::read(path).unwrap(), body);
}

/// How fast each run was, as told at its end.
#[derive(Default)]
struct Speeds(Mutex<Vec<Speed>>);

impl ProgressSink for Speeds {
    fn progress(&self, _progress: &DownloadProgress) {}

    fn speed(&self, speed: &Speed) {
        self.0.lock().unwrap().push(speed.clone());
    }
}

#[test]
fn a_speed_reads_as_one_line_of_the_log() {
    let speed = Speed {
        took: Duration::from_secs(400),
        received: 200 << 20,
        sources: BTreeMap::from([("origin", (2, 1 << 20)), ("mirror", (7, 3 << 20))]),
    };
    assert_eq!(
        speed.to_string(),
        "200.0 MiB came in 400.0 s (0.5 MiB/s), mirror: 7 file(s), 3.0 MiB, origin: 2 file(s), 1.0 MiB"
    );
}

#[derive(Default)]
struct Recorder(Mutex<Vec<(Instant, DownloadProgress)>>);

impl ProgressSink for Recorder {
    fn progress(&self, progress: &DownloadProgress) {
        self.0
            .lock()
            .unwrap()
            .push((Instant::now(), progress.clone()));
    }
}

#[tokio::test]
async fn concurrency_and_progress_stay_bounded() {
    let f = Fixture::new().await;
    let mut requests = Vec::new();
    for i in 0..24u8 {
        let body = content(i, 20_000);
        let path = format!("/f{i}");
        let b = body.clone();
        f.server.route(&path, move |n| {
            if n == 0 && i % 3 == 0 {
                // A failed partial attempt must not push progress past the total.
                Reply::Short {
                    declared: b.len(),
                    body: b[..15_000].to_vec(),
                }
            } else {
                Reply::Stall {
                    body: b.clone(),
                    first: 1,
                    wait: Duration::from_millis(30),
                }
            }
        });
        requests.push(request(&f.server, &path, &body));
    }
    let recorder = Recorder::default();
    let config = ExecutorConfig {
        concurrency: 3,
        ..fast_config()
    };
    let started = Instant::now();
    let report = f
        .executor(config)
        .run(Uuid::new_v4(), requests, &CancelToken::new(), &recorder)
        .await
        .unwrap();
    let elapsed = started.elapsed();
    assert!(
        f.server.peak.load(Ordering::SeqCst) <= 3,
        "never more than 3 transfers"
    );
    assert_eq!(report.retries, 8);
    let events = recorder.0.lock().unwrap();
    // One event per 20 ms interval across both phases, plus each phase ticker's
    // immediate first tick and the three explicit phase/final events.
    let max_events = (elapsed.as_millis() / 20) as usize + 6;
    assert!(
        events.len() <= max_events,
        "{} > {max_events}",
        events.len()
    );
    let downloading: Vec<_> = events
        .iter()
        .filter(|(_, p)| p.phase == DownloadPhase::Downloading)
        .map(|(_, p)| p)
        .collect();
    assert!(
        downloading
            .windows(2)
            .all(|w| w[0].downloaded_bytes <= w[1].downloaded_bytes)
    );
    let last = downloading.last().unwrap();
    assert_eq!(last.downloaded_bytes, 24 * 20_000);
    assert_eq!(last.total_download_bytes, 24 * 20_000);
    assert_eq!(last.verified_files, 24);
    // Progress names the files in flight: never more than the transfers, and
    // nothing once every file is done.
    assert!(
        downloading.iter().any(|p| !p.current_files.is_empty()),
        "some progress names the files being downloaded"
    );
    assert!(downloading.iter().all(|p| p.current_files.len() <= 3));
    // The stored file name, not its path.
    assert!(
        downloading
            .iter()
            .flat_map(|p| &p.current_files)
            .all(|name| name == "artifact.jar")
    );
    assert!(last.current_files.is_empty());
}

#[test]
fn receipts_record_one_terminal_outcome_and_interruptions() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let done = Uuid::new_v4();
    let mut receipt = JobReceipt::start(&root, done, OperationKind::Install, None, None).unwrap();
    assert!(
        receipt
            .finish(&root, &Ok(DownloadReport::default()))
            .unwrap()
    );
    let cancelled = Err(cancelled_error());
    assert!(
        !receipt.finish(&root, &cancelled).unwrap(),
        "first outcome wins"
    );
    assert_eq!(
        JobReceipt::load(&root, done).unwrap().unwrap().state,
        JobState::Succeeded
    );

    let crashed = Uuid::new_v4();
    JobReceipt::start(&root, crashed, OperationKind::Repair, None, None).unwrap();
    let staging = root.download_part(crashed, "sha1", "ab");
    std::fs::create_dir_all(staging.parent().unwrap()).unwrap();
    std::fs::write(&staging, b"partial").unwrap();
    let big = root.download_part(crashed, "sha256", &"c".repeat(64));
    std::fs::File::create(&big)
        .unwrap()
        .set_len(super::partial::KEEP_MIN)
        .unwrap();
    assert_eq!(
        reconcile_jobs(&root)
            .unwrap()
            .iter()
            .map(|r| r.job_id)
            .collect::<Vec<_>>(),
        vec![crashed]
    );
    let reloaded = JobReceipt::load(&root, crashed).unwrap().unwrap();
    assert_eq!(reloaded.state, JobState::Interrupted);
    assert_eq!(reloaded.error_code, Some(ErrorCode::OperationInterrupted));
    assert!(!root.downloads_dir().exists());
    let kept = root
        .partial_downloads_dir()
        .join(format!("sha256-{}.part", "c".repeat(64)));
    assert_eq!(
        std::fs::metadata(&kept).unwrap().len(),
        super::partial::KEEP_MIN,
        "a big piece waits for the next job"
    );
    assert!(reconcile_jobs(&root).unwrap().is_empty(), "idempotent");
    drop(dir);
}

#[test]
fn old_receipts_and_those_of_removed_installations_go() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let here = crate::storage::paths::InstanceId::generate();
    let gone = crate::storage::paths::InstanceId::generate();
    std::fs::create_dir_all(root.instance_dir(here)).unwrap();
    let job = |instance, days: i64| {
        let id = Uuid::new_v4();
        let mut receipt =
            JobReceipt::start(&root, id, OperationKind::Install, instance, None).unwrap();
        receipt
            .finish(&root, &Ok(DownloadReport::default()))
            .unwrap();
        receipt.created_at -= chrono::Duration::days(days);
        crate::storage::document::save(&root.job_receipt(id), &receipt, None).unwrap();
        id
    };
    let fresh = job(Some(here), 1);
    let old = job(Some(here), 8);
    let removed = job(Some(gone), 0);
    let other = job(None, 2);
    reconcile_jobs(&root).unwrap();
    let left: Vec<Uuid> = list(&root).unwrap().iter().map(|r| r.job_id).collect();
    assert!(left.contains(&fresh) && left.contains(&other));
    assert!(!left.contains(&old) && !left.contains(&removed));
}

#[test]
fn free_space_is_read_from_the_directory_itself() {
    let dir = tempfile::tempdir().unwrap();
    let available = super::available_space(dir.path()).expect("free space is known");
    assert!(available > 0);
    assert!(super::available_space(&dir.path().join("missing")).is_none());
}

#[test]
fn assets_show_their_logical_name_in_progress() {
    assert_eq!(
        label(
            ArtifactRole::AssetObject,
            Some("minecraft/sounds/ambient/cave/cave1.ogg")
        ),
        Some("cave1.ogg".to_owned())
    );
    assert_eq!(label(ArtifactRole::AssetObject, None), None);
    // Libraries are named by their stored file; the coordinate is provenance.
    assert_eq!(
        label(ArtifactRole::Library, Some("org.lwjgl:lwjgl:3.3.3")),
        None
    );
}

// ------------------------------------------------------------ mirror

impl Fixture {
    /// Routing with the mirror on the fixture server under `/mirror/`.
    fn routing(&self, mode: crate::mirror::DownloadSource) -> Arc<crate::mirror::Routing> {
        let routing = crate::mirror::Routing::new(self.server.url("/mirror/").as_str());
        routing.set_mode(mode);
        Arc::new(routing)
    }

    async fn run_with(
        &self,
        routing: &Arc<crate::mirror::Routing>,
        requests: Vec<DownloadRequest>,
    ) -> LauncherResult<DownloadReport> {
        Executor::new(
            HttpTransport::loopback_with(Arc::clone(routing)),
            self.root.clone(),
            fast_config(),
        )
        .run(Uuid::new_v4(), requests, &CancelToken::new(), &NoProgress)
        .await
    }
}

/// The mirror's copy of a fixture path.
fn copy(path: &str) -> String {
    format!("/mirror/127.0.0.1{path}")
}

#[tokio::test]
async fn an_unanswering_origin_hands_the_file_to_the_mirror() {
    use crate::mirror::{DownloadSource, Route};
    let f = Fixture::new().await;
    let body = content(1, 40_000);
    f.server.route("/down.jar", |_| Reply::Status(503, vec![]));
    f.server.serve(&copy("/down.jar"), &body);
    let routing = f.routing(DownloadSource::Automatic);
    let request = request(&f.server, "/down.jar", &body);
    f.run_with(&routing, vec![request.clone()]).await.unwrap();
    assert_eq!(std::fs::read(f.file(&request)).unwrap(), body);
    assert_eq!(f.server.hits("/down.jar"), 2, "two tries at the origin");
    assert_eq!(f.server.hits(&copy("/down.jar")), 1);
    // A second failing file marks the host down: the next goes to the mirror first.
    let other = content(2, 1000);
    f.server.route("/down2.jar", |_| Reply::Status(503, vec![]));
    f.server.serve(&copy("/down2.jar"), &other);
    f.run_with(
        &routing,
        vec![request_at(&f.server, "/down2.jar", &other, "b")],
    )
    .await
    .unwrap();
    assert_eq!(routing.first("127.0.0.1"), Route::Mirror);
    assert_eq!(routing.mirrored(), ["127.0.0.1"]);
}

fn request_at(server: &Server, path: &str, body: &[u8], name: &str) -> DownloadRequest {
    DownloadRequest {
        path: format!("shared/libraries/{name}/artifact.jar"),
        ..request(server, path, body)
    }
}

#[tokio::test]
async fn deleted_or_corrupt_files_come_from_the_mirror() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(3, 5000);
    let good = content(6, 5000);
    // Deleted at the origin.
    f.server.serve(&copy("/gone.jar"), &body);
    // Corrupt at the origin.
    let mut bad = good.clone();
    bad[10] ^= 0xff;
    f.server.serve("/bad.jar", &bad);
    f.server.serve(&copy("/bad.jar"), &good);
    let routing = f.routing(DownloadSource::Automatic);
    let gone = request_at(&f.server, "/gone.jar", &body, "gone");
    let corrupt = request_at(&f.server, "/bad.jar", &good, "bad");
    // One at a time: of two at once either may start at the mirror.
    for file in [&gone, &corrupt] {
        f.run_with(&routing, vec![file.clone()]).await.unwrap();
    }
    assert_eq!(std::fs::read(f.file(&gone)).unwrap(), body);
    assert_eq!(std::fs::read(f.file(&corrupt)).unwrap(), good);
    assert_eq!(
        f.server.hits("/bad.jar"),
        1,
        "no second try of a corrupt origin"
    );
}

#[tokio::test]
async fn mirror_first_falls_back_to_the_origin_and_origin_only_never_asks_the_mirror() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(4, 3000);
    f.server.serve("/a.jar", &body);
    f.server
        .route(&copy("/a.jar"), |_| Reply::Status(502, vec![]));
    let routing = f.routing(DownloadSource::MirrorFirst);
    let a = request_at(&f.server, "/a.jar", &body, "a");
    f.run_with(&routing, vec![a.clone()]).await.unwrap();
    assert!(f.server.hits(&copy("/a.jar")) >= 1);
    assert_eq!(f.server.hits("/a.jar"), 1);

    let routing = f.routing(DownloadSource::OriginOnly);
    f.server.serve(&copy("/b.jar"), &body);
    let b = request_at(&f.server, "/b.jar", &body, "b");
    assert!(
        f.run_with(&routing, vec![b]).await.is_err(),
        "the origin has no b.jar"
    );
    assert_eq!(f.server.hits(&copy("/b.jar")), 0);
}

#[tokio::test]
async fn cloudflare_errors_and_refusals_hand_the_file_to_the_other_source() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(9, 2000);
    // A server down behind Cloudflare: 522 is asked again, then the mirror.
    f.server.route("/cf.jar", |_| Reply::Status(522, vec![]));
    f.server.serve(&copy("/cf.jar"), &body);
    let routing = f.routing(DownloadSource::Automatic);
    let cf = request_at(&f.server, "/cf.jar", &body, "cf");
    f.run_with(&routing, vec![cf.clone()]).await.unwrap();
    assert_eq!(std::fs::read(f.file(&cf)).unwrap(), body);
    assert_eq!(f.server.hits("/cf.jar"), 2, "two tries at the origin");
    // A mirror that refuses the file: the origin brings it, after one ask.
    f.server.serve("/refused.jar", &body);
    f.server
        .route(&copy("/refused.jar"), |_| Reply::Status(403, vec![]));
    let routing = f.routing(DownloadSource::MirrorFirst);
    let refused = request_at(&f.server, "/refused.jar", &body, "refused");
    f.run_with(&routing, vec![refused.clone()]).await.unwrap();
    assert_eq!(std::fs::read(f.file(&refused)).unwrap(), body);
    assert_eq!(f.server.hits(&copy("/refused.jar")), 1);
    // An origin that asks to wait an hour: the mirror, not a failure.
    f.server.route("/wait.jar", |_| {
        Reply::Status(503, vec![("Retry-After", "3600".into())])
    });
    f.server.serve(&copy("/wait.jar"), &body);
    let routing = f.routing(DownloadSource::Automatic);
    let wait = request_at(&f.server, "/wait.jar", &body, "wait");
    f.run_with(&routing, vec![wait.clone()]).await.unwrap();
    assert_eq!(std::fs::read(f.file(&wait)).unwrap(), body);
    assert_eq!(f.server.hits("/wait.jar"), 1);
}

#[tokio::test]
async fn a_file_missing_everywhere_fails_once_each() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(5, 100);
    let routing = f.routing(DownloadSource::Automatic);
    let error = f
        .run_with(
            &routing,
            vec![request_at(&f.server, "/none.jar", &body, "n")],
        )
        .await
        .unwrap_err();
    assert_eq!(
        error.code,
        crate::error::ErrorCode::NetworkError,
        "{error:?}"
    );
    assert_eq!(
        (
            f.server.hits("/none.jar"),
            f.server.hits(&copy("/none.jar"))
        ),
        (1, 1)
    );
}

#[tokio::test]
async fn a_very_slow_origin_brings_the_file_when_the_mirror_cannot() {
    use crate::mirror::{DownloadSource, SLOW_AFTER};
    let f = Fixture::new().await;
    let body = content(7, 4000);
    // The first answer stops after a few bytes for longer than a watched
    // origin waits; the next comes at once.
    let b = body.clone();
    f.server.route("/crawl.jar", move |nth| match nth {
        0 => Reply::Stall {
            body: b.clone(),
            first: 10,
            wait: SLOW_AFTER + Duration::from_secs(5),
        },
        _ => Reply::Body(b.clone()),
    });
    f.server
        .route(&copy("/crawl.jar"), |_| Reply::Status(502, vec![]));
    let routing = f.routing(DownloadSource::Automatic);
    let request = request_at(&f.server, "/crawl.jar", &body, "crawl");
    let config = ExecutorConfig {
        stall_timeout: SLOW_AFTER * 3,
        ..fast_config()
    };
    Executor::new(
        HttpTransport::loopback_with(Arc::clone(&routing)),
        f.root.clone(),
        config,
    )
    .run(
        Uuid::new_v4(),
        vec![request.clone()],
        &CancelToken::new(),
        &NoProgress,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(f.file(&request)).unwrap(), body);
    assert_eq!(
        (
            f.server.hits("/crawl.jar"),
            f.server.hits(&copy("/crawl.jar"))
        ),
        (2, 1),
        "the mirror once, then the origin again"
    );
}

#[tokio::test]
async fn a_slow_origin_of_small_files_is_compared_and_handed_to_a_faster_mirror() {
    use crate::mirror::{DownloadSource, ENOUGH, FIRST_PROBES, Route};
    let f = Fixture::new().await;
    let routing = f.routing(DownloadSource::Automatic);
    let mut requests = Vec::new();
    let mut paths = Vec::new();
    for i in 0..60u8 {
        let body = content(i, 2000);
        let path = format!("/small{i}.png");
        let slow = body.clone();
        // Each file waits 600 ms at the origin; the mirror takes 50 ms.
        f.server.route(&path, move |_| Reply::Stall {
            body: slow.clone(),
            first: 1000,
            wait: Duration::from_millis(600),
        });
        let quick = body.clone();
        f.server.route(&copy(&path), move |_| Reply::Stall {
            body: quick.clone(),
            first: 1000,
            wait: Duration::from_millis(50),
        });
        requests.push(request_at(&f.server, &path, &body, &format!("s{i}")));
        paths.push(path);
    }
    let report = Executor::new(
        HttpTransport::loopback_with(Arc::clone(&routing)),
        f.root.clone(),
        ExecutorConfig {
            concurrency: 8,
            ..fast_config()
        },
    )
    .run(Uuid::new_v4(), requests, &CancelToken::new(), &NoProgress)
    .await;
    report.unwrap();
    let origin: usize = paths.iter().map(|p| f.server.hits(p)).sum();
    let mirror: usize = paths.iter().map(|p| f.server.hits(&copy(p))).sum();
    assert_eq!(origin + mirror, 60, "each file once");
    // The origin gets its streams until its first files came, then one at a time.
    let streams = 8 - FIRST_PROBES;
    assert!(
        (ENOUGH[0]..=3 * streams).contains(&origin),
        "{origin} files from the slow origin"
    );
    assert_eq!(routing.first("127.0.0.1"), Route::Mirror);
    assert_eq!(routing.mirrored(), ["127.0.0.1"]);
}

/// Some networks let a connection to the mirror open and then cut it: what was asked of
/// it for the comparison goes back to the origin in seconds, small files and big ones.
#[tokio::test]
async fn a_mirror_that_is_cut_off_holds_nothing_up() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let routing = f.routing(DownloadSource::Automatic);
    let mut requests = Vec::new();
    for i in 0..40u8 {
        let body = content(i, if i < 10 { 200_000 } else { 30_000 });
        let path = format!("/c{i}");
        f.server.serve(&path, &body);
        let cut = body.clone();
        f.server.route(&copy(&path), move |_| Reply::Stall {
            body: cut.clone(),
            first: 16 * 1024,
            wait: Duration::from_secs(60),
        });
        requests.push(request_at(&f.server, &path, &body, &format!("c{i}")));
    }
    let started = Instant::now();
    let config = ExecutorConfig {
        stall_timeout: Duration::from_secs(60),
        ..fast_config()
    };
    Executor::new(
        HttpTransport::loopback_with(Arc::clone(&routing)),
        f.root.clone(),
        config,
    )
    .run(Uuid::new_v4(), requests, &CancelToken::new(), &NoProgress)
    .await
    .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
}

/// A mirror that fails while it is only compared gets no retries: the origin brings the
/// file at once.
#[tokio::test]
async fn a_failing_mirror_hands_its_files_back_at_once() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let routing = f.routing(DownloadSource::Automatic);
    let mut requests = Vec::new();
    for i in 0..20u8 {
        let body = content(i, 3000);
        let path = format!("/e{i}");
        f.server.serve(&path, &body);
        f.server.route(&copy(&path), |_| Reply::Status(502, vec![]));
        requests.push(request_at(&f.server, &path, &body, &format!("e{i}")));
    }
    f.run_with(&routing, requests).await.unwrap();
    let asked: usize = (0..20u8)
        .map(|i| f.server.hits(&copy(&format!("/e{i}"))))
        .sum();
    assert!((1..=4).contains(&asked), "{asked} asked of the mirror");
}

/// A big file that crawls from one side goes on from the other, and nothing counts as
/// a failure.
#[tokio::test]
async fn a_big_file_far_behind_goes_on_from_the_faster_side() {
    use crate::mirror::{DownloadSource, ENOUGH};
    let f = Fixture::new().await;
    let routing = f.routing(DownloadSource::Automatic);
    for _ in 0..ENOUGH[1] {
        routing.mirror_served("127.0.0.1", 1024 * 1024, Duration::from_millis(100));
    }
    let body = content(7, 4_000_000);
    let crawl = body.clone();
    f.server.route("/big.jar", move |_| Reply::Crawl {
        body: crawl.clone(),
        chunk: 8192,
        wait: Duration::from_millis(100),
    });
    f.server.serve(&copy("/big.jar"), &body);
    let request = request(&f.server, "/big.jar", &body);
    let started = Instant::now();
    f.run_with(&routing, vec![request.clone()]).await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(8));
    assert_eq!(std::fs::read(f.file(&request)).unwrap(), body);
    assert_eq!(f.server.hits(&copy("/big.jar")), 1);
    assert!(routing.mirrored().is_empty(), "one slow file is no failure");
}

/// Small files go more at once, and big ones do not wait for all of them.
#[tokio::test]
async fn small_files_get_more_streams_and_big_ones_start_with_them() {
    let f = Fixture::new().await;
    let mut requests = Vec::new();
    for i in 0..60u8 {
        let body = content(i, if i < 6 { 100_000 } else { 1000 });
        let path = format!("/f{i}");
        f.server.route(&path, {
            let body = body.clone();
            move |_| Reply::Stall {
                body: body.clone(),
                first: 1,
                wait: Duration::from_millis(100),
            }
        });
        requests.push(DownloadRequest {
            path: format!("shared/libraries/f{i}"),
            ..request(&f.server, &path, &body)
        });
    }
    let config = ExecutorConfig {
        concurrency: 4,
        more_small: 8,
        ..fast_config()
    };
    let recorder = Recorder::default();
    f.executor(config)
        .run(Uuid::new_v4(), requests, &CancelToken::new(), &recorder)
        .await
        .unwrap();
    let peak = f.server.peak.load(Ordering::SeqCst);
    assert!((9..=12).contains(&peak), "{peak} at once");
    let events = recorder.0.lock().unwrap();
    let first = events
        .iter()
        .find(|(_, p)| !p.current_files.is_empty())
        .unwrap();
    let big = |names: &[String]| {
        names
            .iter()
            .filter(|n| n[1..].parse::<u8>().is_ok_and(|i| i < 6))
            .count()
    };
    assert_eq!(big(&first.1.current_files), 2, "half of the usual streams");
    assert!(events.iter().all(|(_, p)| big(&p.current_files) <= 4));
}

// continuing broken transfers.

fn resume_config() -> ExecutorConfig {
    ExecutorConfig {
        resume_min: 64 * 1024,
        ..fast_config()
    }
}

#[tokio::test]
async fn a_broken_transfer_continues_from_where_it_stopped() {
    let f = Fixture::new().await;
    let body = content(70, 300_000);
    let b = body.clone();
    f.server.route("/r", move |n| {
        if n == 0 {
            Reply::RangedShort {
                body: b.clone(),
                first: 200_000,
            }
        } else {
            Reply::Ranged(b.clone())
        }
    });
    let r = request(&f.server, "/r", &body);
    let report = f.run(resume_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(f.server.ranges("/r"), vec![None, Some(200_000)]);
    assert_eq!(report.network_bytes, 300_000, "nothing is brought twice");
    assert_eq!(report.attempts, 2);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);
    assert!(f.no_staging_left());
}

#[tokio::test]
async fn a_small_start_is_brought_again_from_zero() {
    let f = Fixture::new().await;
    let body = content(71, 300_000);
    let b = body.clone();
    f.server.route("/r", move |n| {
        if n == 0 {
            Reply::RangedShort {
                body: b.clone(),
                first: 10_000,
            }
        } else {
            Reply::Ranged(b.clone())
        }
    });
    let r = request(&f.server, "/r", &body);
    f.run(resume_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(f.server.ranges("/r"), vec![None, None]);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);
}

#[tokio::test]
async fn only_an_exact_partial_answer_is_continued() {
    let f = Fixture::new().await;
    let body = content(72, 300_000);
    // The whole file for a range: taken from zero.
    let b = body.clone();
    f.server.route("/whole", move |n| {
        if n == 0 {
            Reply::RangedShort {
                body: b.clone(),
                first: 200_000,
            }
        } else {
            Reply::Body(b.clone())
        }
    });
    let r = request(&f.server, "/whole", &body);
    let report = f.run(resume_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(f.server.ranges("/whole"), vec![None, Some(200_000)]);
    assert_eq!(report.network_bytes, 500_000);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);

    // Another part than asked, or junk for a range: dropped, then from zero.
    for (seed, (path, content_range)) in [
        ("/other", "bytes 100000-299999/300000"),
        ("/star", "bytes 200000-299999/*"),
        ("/junk", "bytes=200000-299999/300000"),
        ("/longer", "bytes 200000-299999/400000"),
    ]
    .into_iter()
    .enumerate()
    {
        // Other bytes each time, so no file is reused.
        let body = content(seed as u8 + 100, 300_000);
        let (b, cr) = (body.clone(), content_range.to_owned());
        f.server.route(path, move |n| match n {
            0 => Reply::RangedShort {
                body: b.clone(),
                first: 200_000,
            },
            1 => Reply::Partial {
                content_range: cr.clone(),
                body: b[200_000..].to_vec(),
            },
            _ => Reply::Ranged(b.clone()),
        });
        let r = request(&f.server, path, &body);
        f.run(resume_config(), vec![r.clone()]).await.unwrap();
        assert_eq!(
            f.server.ranges(path),
            vec![None, Some(200_000), None],
            "{content_range}"
        );
        assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);
    }
}

#[tokio::test]
async fn continued_bytes_that_fail_the_check_start_again_from_zero() {
    let f = Fixture::new().await;
    let body = content(73, 300_000);
    let mut bad = body.clone();
    bad[1000] ^= 0xff;
    let (b, bad) = (body.clone(), bad);
    f.server.route("/r", move |n| match n {
        0 => Reply::RangedShort {
            body: bad.clone(),
            first: 200_000,
        },
        _ => Reply::Ranged(b.clone()),
    });
    let r = request(&f.server, "/r", &body);
    f.run(resume_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(f.server.ranges("/r"), vec![None, Some(200_000), None]);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);

    // Wrong every time: the check fails as before, never a file in place.
    let good = content(74, 300_000);
    let mut wrong = good.clone();
    wrong[10] ^= 0xff;
    f.server.route("/bad", move |n| {
        if n == 0 {
            Reply::RangedShort {
                body: wrong.clone(),
                first: 200_000,
            }
        } else {
            Reply::Ranged(wrong.clone())
        }
    });
    let r = request(&f.server, "/bad", &good);
    let error = f.run(resume_config(), vec![r.clone()]).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::HashMismatch);
    assert!(!f.file(&r).exists());
    assert!(f.no_staging_left());
}

#[tokio::test]
async fn attempts_that_move_the_file_on_do_not_count_up_to_a_limit() {
    let f = Fixture::new().await;
    let body = content(75, 1_000_000);
    let b = body.clone();
    f.server.route("/slow", move |_| Reply::RangedShort {
        body: b.clone(),
        first: 100_000,
    });
    let config = ExecutorConfig {
        max_retries: 1,
        ..resume_config()
    };
    let r = request(&f.server, "/slow", &body);
    let report = f.run(config, vec![r.clone()]).await.unwrap();
    // Ten attempts bring the file; a loaded machine may add one that brought
    // nothing (a connect timeout), which counts and still fits `max_retries`.
    assert!((10..=11).contains(&report.attempts), "{}", report.attempts);
    assert_eq!(report.network_bytes, 1_000_000);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);

    let other = content(76, 1_000_000);
    let b = other.clone();
    f.server.route("/capped", move |_| Reply::RangedShort {
        body: b.clone(),
        first: 100_000,
    });
    let config = ExecutorConfig {
        max_attempts: 4,
        ..config
    };
    let error = f
        .run(config, vec![request(&f.server, "/capped", &other)])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkError);
    assert_eq!(f.server.hits("/capped"), 4);
}

#[tokio::test]
async fn a_big_piece_of_a_failed_job_is_continued_by_the_next() {
    let f = Fixture::new().await;
    let size = super::partial::KEEP_MIN as usize + 500_000;
    let body = content(77, size);
    let first = super::partial::KEEP_MIN as usize + 100_000;
    let b = body.clone();
    f.server.route("/big", move |n| {
        if n == 0 {
            Reply::RangedShort {
                body: b.clone(),
                first,
            }
        } else {
            Reply::Status(404, vec![])
        }
    });
    let r = request(&f.server, "/big", &body);
    let error = f.run(resume_config(), vec![r.clone()]).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkError, "{error:?}");
    assert!(f.no_staging_left());
    let kept = f
        .root
        .partial_downloads_dir()
        .join(format!("sha1-{}.part", r.digest.hex()));
    assert_eq!(std::fs::metadata(&kept).unwrap().len(), first as u64);

    let b = body.clone();
    f.server.route("/big", move |_| Reply::Ranged(b.clone()));
    f.server.ranges.lock().unwrap().clear();
    let report = f.run(resume_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(f.server.ranges("/big"), vec![Some(first as u64)]);
    assert_eq!(report.network_bytes, (size - first) as u64);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);
    assert!(!kept.exists(), "the piece is taken, not copied");
}

// ------------------------------------------------- public mirror

/// A public mirror's copy of a fixture path, on the fixture server.
fn public_copy(path: &str) -> String {
    format!("/public{path}")
}

fn loopback_table(url: &Url) -> Option<String> {
    Some(url.path()[1..].to_owned())
}

impl Fixture {
    /// A public mirror for a player in China.
    fn public(&self) -> Arc<crate::public_mirror::PublicMirror> {
        let public = crate::public_mirror::PublicMirror::new(
            self.server.url("/public/").as_str(),
            loopback_table,
        );
        public.set_country("CN");
        Arc::new(public)
    }

    async fn run_public(
        &self,
        routing: &Arc<crate::mirror::Routing>,
        public: &Arc<crate::public_mirror::PublicMirror>,
        requests: Vec<DownloadRequest>,
    ) -> LauncherResult<DownloadReport> {
        Executor::new(
            HttpTransport::loopback_public(Arc::clone(routing), Arc::clone(public)),
            self.root.clone(),
            fast_config(),
        )
        .run(Uuid::new_v4(), requests, &CancelToken::new(), &NoProgress)
        .await
    }
}

#[tokio::test]
async fn a_failing_origin_hands_the_file_to_the_public_mirror_before_ours() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(21, 30_000);
    f.server.route("/p.jar", |_| Reply::Status(503, vec![]));
    f.server.serve(&public_copy("/p.jar"), &body);
    f.server.serve(&copy("/p.jar"), &body);
    let routing = f.routing(DownloadSource::Automatic);
    let public = f.public();
    let request = request_at(&f.server, "/p.jar", &body, "p");
    f.run_public(&routing, &public, vec![request.clone()])
        .await
        .unwrap();
    assert_eq!(std::fs::read(f.file(&request)).unwrap(), body);
    assert_eq!(f.server.hits(&public_copy("/p.jar")), 1);
    assert_eq!(f.server.hits(&copy("/p.jar")), 0, "ours is not asked");
    assert!(public.in_use(), "the download manager names it");
}

#[tokio::test]
async fn a_wrong_or_longer_file_from_the_public_mirror_comes_from_ours() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let routing = f.routing(DownloadSource::Automatic);
    let public = f.public();
    let mut requests = Vec::new();
    for (seed, name) in [(22, "swapped"), (23, "longer")] {
        let good = content(seed, 20_000);
        let served = if name == "swapped" {
            let mut swapped = good.clone();
            swapped[100] ^= 0xff;
            swapped
        } else {
            let mut longer = good.clone();
            longer.extend_from_slice(b"and more");
            longer
        };
        let path = format!("/{name}.jar");
        f.server.route(&path, |_| Reply::Status(404, vec![]));
        f.server.serve(&public_copy(&path), &served);
        f.server.serve(&copy(&path), &good);
        requests.push((request_at(&f.server, &path, &good, name), good, path));
    }
    f.run_public(
        &routing,
        &public,
        requests.iter().map(|(r, ..)| r.clone()).collect(),
    )
    .await
    .unwrap();
    for (request, good, path) in &requests {
        assert_eq!(&std::fs::read(f.file(request)).unwrap(), good, "{path}");
        assert_eq!(f.server.hits(&public_copy(path)), 1, "{path}: asked once");
        assert_eq!(f.server.hits(&copy(path)), 1, "{path}");
    }
    assert!(!public.in_use(), "it served nothing that checked out");
}

#[tokio::test]
async fn a_rate_limited_public_mirror_rests_and_files_come_from_ours() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let a = content(24, 5000);
    let b = content(25, 5000);
    for (path, body) in [("/a.jar", &a), ("/b.jar", &b)] {
        f.server.route(path, |_| Reply::Status(404, vec![]));
        f.server.route(&public_copy(path), |_| {
            Reply::Status(429, vec![("retry-after", "600".to_owned())])
        });
        f.server.serve(&copy(path), body);
    }
    let routing = f.routing(DownloadSource::Automatic);
    let public = f.public();
    f.run_public(
        &routing,
        &public,
        vec![request_at(&f.server, "/a.jar", &a, "a")],
    )
    .await
    .unwrap();
    assert_eq!(f.server.hits(&public_copy("/a.jar")), 1);
    assert!(!public.ready(), "it rests");
    f.run_public(
        &routing,
        &public,
        vec![request_at(&f.server, "/b.jar", &b, "b")],
    )
    .await
    .unwrap();
    assert_eq!(
        f.server.hits(&public_copy("/b.jar")),
        0,
        "not asked while it rests"
    );
    assert_eq!(f.server.hits(&copy("/b.jar")), 1);
}

#[tokio::test]
async fn the_public_mirror_is_never_asked_when_off_in_origin_only_or_for_other_hashes() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(26, 4000);
    f.server.route("/x.jar", |_| Reply::Status(404, vec![]));
    f.server.serve(&public_copy("/x.jar"), &body);
    f.server.serve(&copy("/x.jar"), &body);
    // Turned off.
    let routing = f.routing(DownloadSource::Automatic);
    let public = f.public();
    public.set_enabled(false);
    f.run_public(
        &routing,
        &public,
        vec![request_at(&f.server, "/x.jar", &body, "off")],
    )
    .await
    .unwrap();
    // A file known by SHA-256 only.
    let public = f.public();
    let sha256 = DownloadRequest {
        digest: Digest::Sha256(Sha256::parse(&hex::encode(sha2::Sha256::digest(&body))).unwrap()),
        ..request_at(&f.server, "/x.jar", &body, "sha256")
    };
    f.run_public(&routing, &public, vec![sha256]).await.unwrap();
    assert_eq!(f.server.hits(&public_copy("/x.jar")), 0);
    assert_eq!(f.server.hits(&copy("/x.jar")), 2);
    // Origin only: neither mirror.
    let routing = f.routing(DownloadSource::OriginOnly);
    let result = f
        .run_public(
            &routing,
            &public,
            vec![request_at(&f.server, "/x.jar", &body, "origin")],
        )
        .await;
    assert!(result.is_err());
    assert_eq!(f.server.hits(&public_copy("/x.jar")), 0);
    assert_eq!(f.server.hits(&copy("/x.jar")), 2);
}

#[tokio::test]
async fn outside_china_the_public_mirror_is_never_asked() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(31, 4000);
    f.server.route("/r.jar", |_| Reply::Status(503, vec![]));
    f.server.serve(&public_copy("/r.jar"), &body);
    f.server.serve(&copy("/r.jar"), &body);
    let routing = f.routing(DownloadSource::Automatic);
    for country in ["RU", "DE", "HK"] {
        let public = f.public();
        public.set_country(country);
        let request = request_at(&f.server, "/r.jar", &body, country);
        f.run_public(&routing, &public, vec![request.clone()])
            .await
            .unwrap();
        assert_eq!(std::fs::read(f.file(&request)).unwrap(), body);
    }
    assert_eq!(f.server.hits(&public_copy("/r.jar")), 0);
    assert_eq!(f.server.hits(&copy("/r.jar")), 3, "ours brings them");
}

#[tokio::test]
async fn with_our_mirror_first_the_public_one_comes_second() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    let body = content(27, 4000);
    f.server
        .route(&copy("/m.jar"), |_| Reply::Status(502, vec![]));
    f.server.serve(&public_copy("/m.jar"), &body);
    f.server.serve("/m.jar", &body);
    let routing = f.routing(DownloadSource::MirrorFirst);
    let public = f.public();
    f.run_public(
        &routing,
        &public,
        vec![request_at(&f.server, "/m.jar", &body, "m")],
    )
    .await
    .unwrap();
    assert!(f.server.hits(&copy("/m.jar")) >= 1);
    assert_eq!(f.server.hits(&public_copy("/m.jar")), 1);
    assert_eq!(f.server.hits("/m.jar"), 0, "the origin last");
}

#[tokio::test]
async fn bytes_from_the_public_mirror_never_start_the_next_copy() {
    use crate::mirror::DownloadSource;
    let f = Fixture::new().await;
    // Big enough to be worth continuing (`resume_min`).
    let body = content(28, 3 * 1024 * 1024);
    let half = body[..body.len() / 2].to_vec();
    let declared = body.len();
    f.server.route("/big.jar", |_| Reply::Status(404, vec![]));
    f.server
        .route(&public_copy("/big.jar"), move |_| Reply::Short {
            declared,
            body: half.clone(),
        });
    let ranged = body.clone();
    f.server
        .route(&copy("/big.jar"), move |_| Reply::Ranged(ranged.clone()));
    let routing = f.routing(DownloadSource::Automatic);
    let public = f.public();
    let request = request_at(&f.server, "/big.jar", &body, "big");
    f.run_public(&routing, &public, vec![request.clone()])
        .await
        .unwrap();
    assert_eq!(std::fs::read(f.file(&request)).unwrap(), body);
    assert_eq!(f.server.hits(&public_copy("/big.jar")), 1);
    assert_eq!(
        f.server.ranges(&copy("/big.jar")),
        [None],
        "our mirror brings it from the start"
    );
}

/// A quiet state of its own: the launcher's shared one belongs to the app.
fn own_quiet() -> &'static super::quiet::Quiet {
    Box::leak(Box::new(super::quiet::Quiet::new()))
}

#[tokio::test]
async fn while_the_game_runs_two_streams_share_the_floor() {
    let f = Fixture::new().await;
    let quiet = own_quiet();
    quiet.set_game(true, false);
    let mut requests = Vec::new();
    // 1.5 MiB: the burst passes, the rest waits for 1 MiB/s.
    for i in 0..6u8 {
        let body = content(i, 256 * 1024);
        let path = format!("/q{i}");
        let b = body.clone();
        f.server.route(&path, move |_| Reply::Stall {
            body: b.clone(),
            first: 1,
            wait: Duration::from_millis(30),
        });
        requests.push(request(&f.server, &path, &body));
    }
    let config = ExecutorConfig {
        quiet: Some(quiet),
        ..fast_config()
    };
    let started = Instant::now();
    let report = f.run(config, requests).await.unwrap();
    let elapsed = started.elapsed();
    assert_eq!(report.downloaded_files, 6);
    assert!(f.server.peak.load(Ordering::SeqCst) <= 2, "two streams");
    assert!(elapsed >= Duration::from_millis(1000), "{elapsed:?}");
    assert!(
        !f.root.download_speed().exists(),
        "a slowed run is no measure of the line"
    );
    assert!(!quiet.view().slowed, "nothing downloads any more");
}

#[tokio::test]
async fn faster_or_the_game_closing_brings_full_speed_back_at_once() {
    let f = Fixture::new().await;
    let quiet = own_quiet();
    quiet.set_hosting(true);
    let mut requests = Vec::new();
    for i in 0..12u8 {
        let body = content(i, 20_000);
        let path = format!("/l{i}");
        let b = body.clone();
        f.server.route(&path, move |_| Reply::Stall {
            body: b.clone(),
            first: 1,
            wait: Duration::from_millis(150),
        });
        requests.push(request(&f.server, &path, &body));
    }
    let config = ExecutorConfig {
        quiet: Some(quiet),
        ..fast_config()
    };
    let executor = f.executor(config);
    let cancel = CancelToken::new();
    let run = executor.run(Uuid::new_v4(), requests, &cancel, &NoProgress);
    let open = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(quiet.view().slowed);
        assert!(f.server.peak.load(Ordering::SeqCst) <= 2);
        // The world closes: the run takes its own streams again.
        quiet.set_hosting(false);
    };
    let (report, ()) = tokio::join!(run, open);
    report.unwrap();
    assert!(f.server.peak.load(Ordering::SeqCst) > 2, "full speed again");

    // "Faster" does the same while the game still runs.
    let g = Fixture::new().await;
    let quiet = own_quiet();
    quiet.set_game(true, false);
    let mut requests = Vec::new();
    for i in 0..12u8 {
        let body = content(i, 20_000);
        let path = format!("/b{i}");
        let b = body.clone();
        g.server.route(&path, move |_| Reply::Stall {
            body: b.clone(),
            first: 1,
            wait: Duration::from_millis(150),
        });
        requests.push(request(&g.server, &path, &body));
    }
    let executor = g.executor(ExecutorConfig {
        quiet: Some(quiet),
        ..fast_config()
    });
    let cancel = CancelToken::new();
    let run = executor.run(Uuid::new_v4(), requests, &cancel, &NoProgress);
    let press = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(quiet.boost());
    };
    let (report, ()) = tokio::join!(run, press);
    report.unwrap();
    assert!(g.server.peak.load(Ordering::SeqCst) > 2, "faster");
}

// A connection that drops for a while.

fn patient_config() -> ExecutorConfig {
    ExecutorConfig {
        patience: Duration::from_secs(20),
        ..fast_config()
    }
}

#[tokio::test]
async fn a_file_is_asked_for_until_the_connection_is_back() {
    let f = Fixture::new().await;
    let body = content(90, 3000);
    let b = body.clone();
    // Gone for longer than the retries in a row last.
    f.server.route("/back", move |n| {
        if n < 9 {
            Reply::Status(503, vec![])
        } else {
            Reply::Body(b.clone())
        }
    });
    let r = request(&f.server, "/back", &body);
    let report = f.run(patient_config(), vec![r.clone()]).await.unwrap();
    assert_eq!(report.attempts, 10);
    assert_eq!(std::fs::read(f.file(&r)).unwrap(), body);
}

#[tokio::test]
async fn patience_ends_and_a_missing_file_never_waits() {
    let f = Fixture::new().await;
    let body = content(91, 3000);
    f.server.route("/down", |_| Reply::Status(503, vec![]));
    let config = ExecutorConfig {
        patience: Duration::from_millis(400),
        ..fast_config()
    };
    let started = Instant::now();
    let error = f
        .run(config, vec![request(&f.server, "/down", &body)])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ServiceUnavailable, "{error:?}");
    assert!(started.elapsed() >= Duration::from_millis(400));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(f.server.hits("/down") > 4);

    f.server.route("/gone", |_| Reply::Status(404, vec![]));
    f.run(patient_config(), vec![request(&f.server, "/gone", &body)])
        .await
        .unwrap_err();
    assert_eq!(f.server.hits("/gone"), 1);

    let config = ExecutorConfig {
        max_attempts: 7,
        ..patient_config()
    };
    f.server.route("/capped", |_| Reply::Status(503, vec![]));
    f.run(config, vec![request(&f.server, "/capped", &body)])
        .await
        .unwrap_err();
    assert_eq!(f.server.hits("/capped"), 7);
}

#[tokio::test]
async fn a_waiting_file_is_cancelled_at_once_and_holds_no_other() {
    let f = Fixture::new().await;
    let body = content(92, 3000);
    f.server.route("/down", |_| Reply::Status(503, vec![]));
    let mut requests = vec![request(&f.server, "/down", &body)];
    for i in 0..6u8 {
        let path = format!("/fine{i}");
        let other = content(100 + i, 2000);
        f.server.serve(&path, &other);
        requests.push(request(&f.server, &path, &other));
    }
    let files: Vec<_> = requests[1..].iter().map(|r| f.file(r)).collect();
    let config = ExecutorConfig {
        concurrency: 2,
        backoff_base: Duration::from_millis(400),
        ..patient_config()
    };
    let cancel = CancelToken::new();
    let stop = cancel.clone();
    let waiting = async {
        while !files.iter().all(|file| file.exists()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stop.cancel();
        Instant::now()
    };
    let executor = f.executor(config);
    let run = executor.run(Uuid::new_v4(), requests, &cancel, &NoProgress);
    let (result, cancelled) = tokio::join!(run, waiting);
    assert!(result.is_err());
    assert!(cancelled.elapsed() < Duration::from_secs(2));
}
