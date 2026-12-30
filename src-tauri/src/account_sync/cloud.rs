//! The player's own cloud as the [`Blobs`] of their worlds: the
//! launcher's app folder in OneDrive (Microsoft Graph, `Files.ReadWrite.AppFolder`)
//! or in Google Drive (`drive.appdata`). Only that folder is reached, only
//! with names the launcher makes (`o-<sha256>`, `w-<sha256>`), and every URL
//! the cloud hands back (the next page, an upload session) is checked against
//! the provider's hosts before anything goes there. The provider's token goes
//! to its API host only: OneDrive's upload sessions carry their own rights.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use url::Url;

use super::worlds::{Blobs, CloudProblem, is_cloud_name};
use crate::net::{GOOGLE_API_HOST, ONEDRIVE_API_HOST, SourcePolicy};

pub(crate) type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The bytes of one upload request: a multiple of both 256 KiB (Google) and
/// 320 KiB (OneDrive).
pub const CHUNK: u64 = 8 * 1280 * 1024;
/// Files up to this size go to OneDrive in one request, as Graph advises.
const ONEDRIVE_SIMPLE: u64 = 4 * 1024 * 1024;
/// The largest answer that is not a file: a page of names, an upload session.
pub const MAX_PAGE: usize = 8 * 1024 * 1024;
/// Names the app folder may list; the rest are not read.
const MAX_NAMES: usize = 1_000_000;
/// Pages of names read at most.
const MAX_PAGES: usize = 2_000;
const PAGE_SIZE: &str = "1000";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    OneDrive,
    Google,
}

impl Provider {
    /// The name the screen, the account's `cloud` item and the commands use.
    pub fn name(self) -> &'static str {
        match self {
            Self::OneDrive => "onedrive",
            Self::Google => "google",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::OneDrive, Self::Google]
            .into_iter()
            .find(|p| p.name() == name)
    }

    pub fn policy(self) -> SourcePolicy {
        match self {
            Self::OneDrive => SourcePolicy::OneDrive,
            Self::Google => SourcePolicy::GoogleDrive,
        }
    }
}

/// One request to the cloud. With `save`, a successful answer's body goes
/// into that file, refusing more than that many bytes.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: &'static str,
    pub url: Url,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    pub token: Option<String>,
    pub save: Option<(PathBuf, u64)>,
    /// Counts the bytes written into `save` as they come.
    pub count: Option<std::sync::Arc<AtomicU64>>,
}

/// The answer: its status, the two headers uploads read, and the body unless
/// it went into the file.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// The network under a cloud; tests put a fake provider here.
pub trait Web: Send + Sync {
    fn send(&self, request: Request) -> Boxed<'_, Result<Answer, CloudProblem>>;
}

/// The player's token for the cloud, kept in the device vault. `renew` asks
/// for a new one after the cloud refused the last.
pub trait Access: Send + Sync {
    fn token(&self, renew: bool) -> Boxed<'_, Result<String, CloudProblem>>;
}

impl<T: Access + ?Sized> Access for std::sync::Arc<T> {
    fn token(&self, renew: bool) -> Boxed<'_, Result<String, CloudProblem>> {
        (**self).token(renew)
    }
}

/// The network as it is, through the provider's source policy.
pub struct Http(crate::net::PublicClient);

impl Http {
    pub fn new(provider: Provider, app_version: &str) -> crate::error::LauncherResult<Self> {
        crate::net::PublicClient::new(provider.policy(), app_version).map(Self)
    }
}

impl Web for Http {
    fn send(&self, request: Request) -> Boxed<'_, Result<Answer, CloudProblem>> {
        Box::pin(async move {
            let method = reqwest::Method::from_bytes(request.method.as_bytes())
                .map_err(|_| CloudProblem::Junk)?;
            let mut builder = self
                .0
                .request(method, &request.url)
                .map_err(|_| CloudProblem::Junk)?
                .timeout(Duration::from_secs(600))
                .body(request.body);
            for (name, value) in request.headers {
                builder = builder.header(name, value);
            }
            if let Some(token) = request.token {
                builder = builder.bearer_auth(token);
            }
            let mut response = crate::connectivity::send(builder)
                .await
                .map_err(|_| CloudProblem::Later)?;
            let status = response.status().as_u16();
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let into_file = request.save.filter(|_| (200..300).contains(&status));
            let mut body = Vec::new();
            match into_file {
                Some((path, most)) => {
                    let mut file = tokio::fs::File::create(&path)
                        .await
                        .map_err(|_| CloudProblem::Later)?;
                    let mut taken = 0u64;
                    let written = async {
                        while let Some(chunk) =
                            response.chunk().await.map_err(|_| CloudProblem::Later)?
                        {
                            taken += chunk.len() as u64;
                            if let Some(count) = &request.count {
                                count.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                            }
                            if taken > most {
                                return Err(CloudProblem::Junk);
                            }
                            file.write_all(&chunk)
                                .await
                                .map_err(|_| CloudProblem::Later)?;
                        }
                        file.flush().await.map_err(|_| CloudProblem::Later)
                    }
                    .await;
                    drop(file);
                    if let Err(problem) = written {
                        let _ = tokio::fs::remove_file(&path).await;
                        return Err(problem);
                    }
                }
                None => {
                    while let Some(chunk) =
                        response.chunk().await.map_err(|_| CloudProblem::Later)?
                    {
                        if body.len() + chunk.len() > MAX_PAGE {
                            return Err(CloudProblem::Junk);
                        }
                        body.extend_from_slice(&chunk);
                    }
                }
            }
            Ok(Answer {
                status,
                location,
                body,
            })
        })
    }
}

/// What an answer that did not work means.
fn problem_of(status: u16, body: &[u8]) -> CloudProblem {
    let text = String::from_utf8_lossy(&body[..body.len().min(4096)]);
    match status {
        401 => CloudProblem::SignedOut,
        507 => CloudProblem::Full,
        403 | 413
            if text.contains("storageQuotaExceeded") || text.contains("quotaLimitReached") =>
        {
            CloudProblem::Full
        }
        403 if text.contains("ateLimitExceeded") => CloudProblem::Later,
        // The folder's right was taken back: connect the cloud again.
        403 => CloudProblem::SignedOut,
        408 | 409 | 423 | 429 | 500..=599 => CloudProblem::Later,
        _ => CloudProblem::Junk,
    }
}

fn ok(answer: &Answer) -> bool {
    (200..300).contains(&answer.status)
}

/// A Drive file ID as Google makes them.
fn google_id_ok(id: &str) -> bool {
    (1..=256).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub struct Cloud {
    provider: Provider,
    web: Box<dyn Web>,
    access: Box<dyn Access>,
    chunk: u64,
    /// Google's IDs of the names [`Blobs::names`] saw last.
    ids: Mutex<BTreeMap<String, String>>,
    /// The last answer that did not work, in fixed words and numbers for the
    /// launcher's log: the method, whose host and the status.
    failed: Mutex<Option<String>>,
    /// The bytes of files that went or came so far, piece by piece.
    streamed: std::sync::Arc<AtomicU64>,
}

#[derive(Deserialize)]
struct GraphPage {
    #[serde(default)]
    value: Vec<GraphItem>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
}

#[derive(Deserialize)]
struct GraphItem {
    name: String,
}

#[derive(Deserialize)]
struct GraphSize {
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct GraphSession {
    #[serde(rename = "uploadUrl")]
    upload_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DrivePage {
    #[serde(default)]
    files: Vec<DriveFile>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct DriveFile {
    id: String,
    name: String,
}

fn url(raw: &str) -> Url {
    Url::parse(raw).expect("a fixed URL")
}

fn graph(path: &str) -> Url {
    url(&format!(
        "https://{ONEDRIVE_API_HOST}/v1.0/me/drive/special/approot{path}"
    ))
}

fn google(path: &str) -> Url {
    url(&format!("https://{GOOGLE_API_HOST}{path}"))
}

impl Cloud {
    pub fn provider(&self) -> Provider {
        self.provider
    }

    pub fn new(provider: Provider, web: Box<dyn Web>, access: Box<dyn Access>) -> Self {
        Self {
            provider,
            web,
            access,
            chunk: CHUNK,
            ids: Mutex::new(BTreeMap::new()),
            failed: Mutex::new(None),
            streamed: std::sync::Arc::new(AtomicU64::new(0)),
        }
    }

    /// Sends with the token; once more with a new token when it was refused.
    async fn authorized(&self, request: Request) -> Result<Answer, CloudProblem> {
        let mut first = request.clone();
        first.token = Some(self.access.token(false).await?);
        let answer = self.sent(first).await?;
        if answer.status != 401 {
            return Ok(answer);
        }
        let mut again = request;
        again.token = Some(self.access.token(true).await?);
        self.sent(again).await
    }

    /// Sends `request`, noting an answer that did not work.
    async fn sent(&self, request: Request) -> Result<Answer, CloudProblem> {
        let method = request.method;
        let api = matches!(
            request.url.host_str(),
            Some(ONEDRIVE_API_HOST | GOOGLE_API_HOST)
        );
        let answer = self.web.send(request).await;
        let status = match &answer {
            Ok(a) if ok(a) || a.status == 308 => None,
            Ok(a) => Some(a.status.to_string()),
            Err(CloudProblem::Later) => Some("no answer".to_owned()),
            Err(_) => Some("refused".to_owned()),
        };
        if let Some(status) = status {
            let host = if api { "api" } else { "upload" };
            self.note(format!("{method} {host} {status}"));
        }
        answer
    }

    fn note(&self, what: String) {
        *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(what);
    }

    /// The last answer that did not work since the last call, for the log.
    pub fn last_failure(&self) -> Option<String> {
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn request(&self, method: &'static str, url: Url) -> Request {
        Request {
            method,
            url,
            headers: Vec::new(),
            body: Vec::new(),
            token: None,
            save: None,
            count: None,
        }
    }

    /// A URL the cloud handed back, on its own hosts only.
    fn handed(&self, raw: &str, host: Option<&str>) -> Result<Url, CloudProblem> {
        let url = Url::parse(raw).map_err(|_| CloudProblem::Junk)?;
        let host_ok = host.is_none_or(|host| url.host_str() == Some(host));
        if host_ok && self.provider.policy().allows(&url) {
            Ok(url)
        } else {
            self.note("an address on a host it may not use".to_owned());
            Err(CloudProblem::Junk)
        }
    }

    /// What the launcher's own folder holds, in bytes; `None` where the
    /// cloud does not say it in one answer (Google, postponed).
    pub async fn used(&self) -> Result<Option<u64>, CloudProblem> {
        match self.provider {
            Provider::OneDrive => {
                let mut at = graph("");
                at.query_pairs_mut().append_pair("$select", "size");
                let answer = self.authorized(self.request("GET", at)).await?;
                if !ok(&answer) {
                    return Err(problem_of(answer.status, &answer.body));
                }
                let folder: GraphSize =
                    serde_json::from_slice(&answer.body).map_err(|_| CloudProblem::Junk)?;
                Ok(Some(folder.size))
            }
            Provider::Google => Ok(None),
        }
    }

    async fn onedrive_names(&self) -> Result<BTreeSet<String>, CloudProblem> {
        let mut next = graph("/children");
        next.query_pairs_mut()
            .append_pair("$select", "name")
            .append_pair("$top", PAGE_SIZE);
        let mut names = BTreeSet::new();
        for _ in 0..MAX_PAGES {
            let answer = self.authorized(self.request("GET", next)).await?;
            if !ok(&answer) {
                return Err(problem_of(answer.status, &answer.body));
            }
            let page: GraphPage =
                serde_json::from_slice(&answer.body).map_err(|_| CloudProblem::Junk)?;
            take_names(&mut names, page.value.into_iter().map(|item| item.name))?;
            match page.next {
                Some(raw) => next = self.handed(&raw, Some(ONEDRIVE_API_HOST))?,
                None => return Ok(names),
            }
        }
        Err(CloudProblem::Junk)
    }

    async fn google_names(&self) -> Result<BTreeSet<String>, CloudProblem> {
        let mut names = BTreeSet::new();
        let mut ids = BTreeMap::new();
        let mut token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut list = google("/drive/v3/files");
            {
                let mut query = list.query_pairs_mut();
                query
                    .append_pair("spaces", "appDataFolder")
                    .append_pair("fields", "nextPageToken,files(id,name)")
                    .append_pair("pageSize", PAGE_SIZE);
                if let Some(token) = &token {
                    query.append_pair("pageToken", token);
                }
            }
            let answer = self.authorized(self.request("GET", list)).await?;
            if !ok(&answer) {
                return Err(problem_of(answer.status, &answer.body));
            }
            let page: DrivePage =
                serde_json::from_slice(&answer.body).map_err(|_| CloudProblem::Junk)?;
            for file in page.files {
                if is_cloud_name(&file.name) && google_id_ok(&file.id) {
                    ids.entry(file.name.clone()).or_insert(file.id);
                    take_names(&mut names, [file.name])?;
                }
            }
            match page.next_page_token {
                Some(next) if (1..=1024).contains(&next.len()) => token = Some(next),
                Some(_) => return Err(CloudProblem::Junk),
                None => {
                    *self.ids.lock().unwrap_or_else(|e| e.into_inner()) = ids;
                    return Ok(names);
                }
            }
        }
        Err(CloudProblem::Junk)
    }

    /// The bytes of `[from, from + length)` of `file`.
    async fn piece(
        file: &mut tokio::fs::File,
        from: u64,
        length: u64,
    ) -> Result<Vec<u8>, CloudProblem> {
        let mut bytes = vec![0; usize::try_from(length).map_err(|_| CloudProblem::Junk)?];
        file.seek(std::io::SeekFrom::Start(from))
            .await
            .map_err(|_| CloudProblem::Junk)?;
        file.read_exact(&mut bytes)
            .await
            .map_err(|_| CloudProblem::Junk)?;
        Ok(bytes)
    }

    /// Sends `file` to an upload session in pieces. Google's session takes
    /// the token and says 308 between pieces; OneDrive's takes none and says
    /// 202.
    async fn pieces(&self, session: Url, path: &Path, size: u64) -> Result<Answer, CloudProblem> {
        let mut file = tokio::fs::File::open(path)
            .await
            .map_err(|_| CloudProblem::Junk)?;
        let mut from = 0;
        loop {
            let length = self.chunk.min(size - from);
            let body = Self::piece(&mut file, from, length).await?;
            let range = if size == 0 {
                "bytes */0".to_owned()
            } else {
                format!("bytes {from}-{}/{size}", from + length - 1)
            };
            let mut request = self.request("PUT", session.clone());
            request.headers.push(("Content-Range", range));
            request.body = body;
            let answer = match self.provider {
                Provider::Google => self.authorized(request).await?,
                Provider::OneDrive => self.sent(request).await?,
            };
            from += length;
            let between = match self.provider {
                Provider::Google => answer.status == 308,
                Provider::OneDrive => answer.status == 202,
            };
            if between || ok(&answer) {
                self.streamed.fetch_add(length, Ordering::Relaxed);
            }
            if from >= size {
                return if ok(&answer) && answer.status != 202 {
                    Ok(answer)
                } else {
                    Err(problem_of(answer.status, &answer.body))
                };
            }
            if !between {
                return Err(problem_of(answer.status, &answer.body));
            }
        }
    }

    async fn onedrive_put(&self, name: &str, path: &Path, size: u64) -> Result<(), CloudProblem> {
        if size <= ONEDRIVE_SIMPLE {
            let mut file = tokio::fs::File::open(path)
                .await
                .map_err(|_| CloudProblem::Junk)?;
            let mut target = graph(&format!(":/{name}:/content"));
            target
                .query_pairs_mut()
                .append_pair("@microsoft.graph.conflictBehavior", "replace");
            let mut request = self.request("PUT", target);
            request
                .headers
                .push(("Content-Type", "application/octet-stream".to_owned()));
            request.body = Self::piece(&mut file, 0, size).await?;
            let answer = self.authorized(request).await?;
            return if ok(&answer) {
                self.streamed.fetch_add(size, Ordering::Relaxed);
                Ok(())
            } else {
                Err(problem_of(answer.status, &answer.body))
            };
        }
        let mut request = self.request("POST", graph(&format!(":/{name}:/createUploadSession")));
        request
            .headers
            .push(("Content-Type", "application/json".to_owned()));
        request.body = br#"{"item":{"@microsoft.graph.conflictBehavior":"replace"}}"#.to_vec();
        let answer = self.authorized(request).await?;
        if !ok(&answer) {
            return Err(problem_of(answer.status, &answer.body));
        }
        let session: GraphSession =
            serde_json::from_slice(&answer.body).map_err(|_| CloudProblem::Junk)?;
        let session = self.handed(&session.upload_url, None)?;
        self.pieces(session, path, size).await.map(drop)
    }

    async fn google_put(&self, name: &str, path: &Path, size: u64) -> Result<(), CloudProblem> {
        let mut start = google("/upload/drive/v3/files");
        start
            .query_pairs_mut()
            .append_pair("uploadType", "resumable")
            .append_pair("fields", "id,name");
        let mut request = self.request("POST", start);
        request.headers.extend([
            ("Content-Type", "application/json; charset=UTF-8".to_owned()),
            (
                "X-Upload-Content-Type",
                "application/octet-stream".to_owned(),
            ),
            ("X-Upload-Content-Length", size.to_string()),
        ]);
        request.body = serde_json::to_vec(&serde_json::json!({
            "name": name,
            "parents": ["appDataFolder"],
        }))
        .map_err(|_| CloudProblem::Junk)?;
        let answer = self.authorized(request).await?;
        if !ok(&answer) {
            return Err(problem_of(answer.status, &answer.body));
        }
        let raw = answer.location.ok_or(CloudProblem::Junk)?;
        let session = self.handed(&raw, Some(GOOGLE_API_HOST))?;
        let done = self.pieces(session, path, size).await?;
        if let Ok(file) = serde_json::from_slice::<DriveFile>(&done.body)
            && file.name == name
            && google_id_ok(&file.id)
        {
            self.ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(file.name, file.id);
        }
        Ok(())
    }

    async fn google_id(&self, name: &str) -> Result<String, CloudProblem> {
        if let Some(id) = self.ids.lock().unwrap_or_else(|e| e.into_inner()).get(name) {
            return Ok(id.clone());
        }
        let mut find = google("/drive/v3/files");
        find.query_pairs_mut()
            .append_pair("spaces", "appDataFolder")
            .append_pair("fields", "files(id,name)")
            // The name is checked: letters, digits and a hyphen only.
            .append_pair("q", &format!("name = '{name}'"));
        let answer = self.authorized(self.request("GET", find)).await?;
        if !ok(&answer) {
            return Err(problem_of(answer.status, &answer.body));
        }
        let page: DrivePage =
            serde_json::from_slice(&answer.body).map_err(|_| CloudProblem::Junk)?;
        page.files
            .into_iter()
            .find(|file| file.name == name && google_id_ok(&file.id))
            .map(|file| file.id)
            .ok_or(CloudProblem::Missing)
    }
}

fn take_names(
    names: &mut BTreeSet<String>,
    more: impl IntoIterator<Item = String>,
) -> Result<(), CloudProblem> {
    for name in more {
        if is_cloud_name(&name) {
            names.insert(name);
            if names.len() > MAX_NAMES {
                return Err(CloudProblem::Junk);
            }
        }
    }
    Ok(())
}

impl Blobs for Cloud {
    fn streamed(&self) -> u64 {
        self.streamed.load(Ordering::Relaxed)
    }

    fn names(&self) -> Boxed<'_, Result<BTreeSet<String>, CloudProblem>> {
        Box::pin(async move {
            match self.provider {
                Provider::OneDrive => self.onedrive_names().await,
                Provider::Google => self.google_names().await,
            }
        })
    }

    fn put<'a>(&'a self, name: &'a str, file: &'a Path) -> Boxed<'a, Result<(), CloudProblem>> {
        Box::pin(async move {
            if !is_cloud_name(name) {
                return Err(CloudProblem::Junk);
            }
            let size = std::fs::metadata(file)
                .map_err(|_| CloudProblem::Junk)?
                .len();
            if size > super::worlds::MAX_FILE {
                return Err(CloudProblem::Junk);
            }
            match self.provider {
                Provider::OneDrive => self.onedrive_put(name, file, size).await,
                Provider::Google => self.google_put(name, file, size).await,
            }
        })
    }

    fn remove<'a>(&'a self, name: &'a str) -> Boxed<'a, Result<(), CloudProblem>> {
        Box::pin(async move {
            if !is_cloud_name(name) {
                return Err(CloudProblem::Junk);
            }
            let target = match self.provider {
                Provider::OneDrive => graph(&format!(":/{name}:")),
                Provider::Google => match self.google_id(name).await {
                    Ok(id) => google(&format!("/drive/v3/files/{id}")),
                    Err(CloudProblem::Missing) => return Ok(()),
                    Err(problem) => return Err(problem),
                },
            };
            let answer = self.authorized(self.request("DELETE", target)).await?;
            if ok(&answer) || answer.status == 404 {
                self.ids
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(name);
                Ok(())
            } else {
                Err(problem_of(answer.status, &answer.body))
            }
        })
    }

    fn get<'a>(
        &'a self,
        name: &'a str,
        into: &'a Path,
        most: u64,
    ) -> Boxed<'a, Result<(), CloudProblem>> {
        Box::pin(async move {
            if !is_cloud_name(name) {
                return Err(CloudProblem::Junk);
            }
            let source = match self.provider {
                // Graph answers with a redirect to the bytes' own host,
                // which the client follows without the token.
                Provider::OneDrive => graph(&format!(":/{name}:/content")),
                Provider::Google => {
                    let id = self.google_id(name).await?;
                    let mut url = google(&format!("/drive/v3/files/{id}"));
                    url.query_pairs_mut().append_pair("alt", "media");
                    url
                }
            };
            let mut request = self.request("GET", source);
            request.save = Some((into.to_path_buf(), most));
            request.count = Some(std::sync::Arc::clone(&self.streamed));
            let answer = self.authorized(request).await?;
            let too_big = std::fs::metadata(into).is_ok_and(|m| m.len() > most);
            if !ok(&answer) || too_big {
                let _ = std::fs::remove_file(into);
                return Err(if too_big {
                    CloudProblem::Junk
                } else {
                    match answer.status {
                        404 => CloudProblem::Missing,
                        status => problem_of(status, &answer.body),
                    }
                });
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A provider in memory, answering as Graph or Drive do.
    #[derive(Default)]
    struct Fake {
        files: Mutex<BTreeMap<String, Vec<u8>>>,
        /// Upload sessions: their name and what they took so far.
        sessions: Mutex<BTreeMap<String, (String, Vec<u8>)>>,
        log: Mutex<Vec<(String, String, bool)>>,
        /// Names a page lists at most.
        page: usize,
        /// Where OneDrive's upload sessions are, or a foreign host.
        session_host: Mutex<String>,
        /// The next page of names on another host.
        foreign_page: bool,
        /// The tokens it takes.
        token: Mutex<String>,
        full: bool,
        /// Sends more than asked, ignoring the bound.
        greedy: bool,
    }

    struct FakeWeb(Arc<Fake>, Provider);

    fn json(status: u16, value: serde_json::Value) -> Answer {
        Answer {
            status,
            location: None,
            body: serde_json::to_vec(&value).unwrap(),
        }
    }

    impl Fake {
        fn new(page: usize) -> Arc<Self> {
            Arc::new(Self {
                page,
                session_host: Mutex::new("my.microsoftpersonalcontent.com".to_owned()),
                token: Mutex::new("t1".to_owned()),
                ..Self::default()
            })
        }

        fn query(url: &Url, key: &str) -> Option<String> {
            url.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        }

        fn page_of(&self, after: usize) -> (Vec<(String, String)>, Option<usize>) {
            let files = self.files.lock().unwrap();
            let all: Vec<_> = files.keys().cloned().collect();
            let end = (after + self.page).min(all.len());
            let names = all[after..end]
                .iter()
                .map(|n| (format!("id{}", &n[n.len() - 8..]), n.clone()))
                .collect();
            (names, (end < all.len()).then_some(end))
        }

        fn name_of_id(&self, id: &str) -> Option<String> {
            self.files
                .lock()
                .unwrap()
                .keys()
                .find(|n| format!("id{}", &n[n.len() - 8..]) == id)
                .cloned()
        }

        fn piece(&self, key: &str, request: &Request, between: u16) -> Answer {
            let mut sessions = self.sessions.lock().unwrap();
            let Some((name, taken)) = sessions.get_mut(key) else {
                return json(404, serde_json::json!({}));
            };
            let range = &request
                .headers
                .iter()
                .find(|(h, _)| *h == "Content-Range")
                .unwrap()
                .1;
            let total: usize = range.rsplit('/').next().unwrap().parse().unwrap();
            if range != "bytes */0" {
                let from: usize = range[6..].split('-').next().unwrap().parse().unwrap();
                assert_eq!(from, taken.len(), "pieces in order");
            }
            taken.extend_from_slice(&request.body);
            if taken.len() < total {
                return json(between, serde_json::json!({}));
            }
            let (name, bytes) = (name.clone(), std::mem::take(taken));
            sessions.remove(key);
            self.files.lock().unwrap().insert(name.clone(), bytes);
            json(
                201,
                serde_json::json!({"id": format!("id{}", &name[name.len() - 8..]), "name": name}),
            )
        }

        fn save(&self, request: &Request, bytes: &[u8]) -> Answer {
            let (path, most) = request.save.clone().unwrap();
            let mut bytes = bytes.to_vec();
            if self.greedy {
                bytes.extend_from_slice(&[0; 16]);
            } else if bytes.len() as u64 > most {
                return Answer {
                    status: 200,
                    ..Answer::default()
                };
            }
            std::fs::write(path, bytes).unwrap();
            Answer {
                status: 200,
                ..Answer::default()
            }
        }

        fn answer(&self, provider: Provider, request: &Request) -> Answer {
            let url = &request.url;
            let host = url.host_str().unwrap().to_owned();
            let path = url.path().to_owned();
            // Upload sessions are their own URLs.
            if let Some(key) = Self::query(url, "session") {
                return match provider {
                    Provider::OneDrive => {
                        assert!(request.token.is_none(), "no token to a session");
                        self.piece(&key, request, 202)
                    }
                    Provider::Google => self.piece(&key, request, 308),
                };
            }
            if request.token.as_deref() != Some(self.token.lock().unwrap().as_str()) {
                return json(401, serde_json::json!({}));
            }
            match provider {
                Provider::OneDrive => {
                    assert_eq!(host, ONEDRIVE_API_HOST);
                    let base = "/v1.0/me/drive/special/approot";
                    let rest = path.strip_prefix(base).expect("the app folder only");
                    if rest.is_empty() {
                        assert_eq!(Self::query(url, "$select").as_deref(), Some("size"));
                        let size: usize = self.files.lock().unwrap().values().map(Vec::len).sum();
                        return json(200, serde_json::json!({"size": size, "name": "Fenek"}));
                    }
                    if rest == "/children" {
                        let after = Self::query(url, "skip").map_or(0, |s| s.parse().unwrap());
                        let (names, next) = self.page_of(after);
                        let value: Vec<_> = names
                            .into_iter()
                            .map(|(_, n)| serde_json::json!({"name": n}))
                            .chain([serde_json::json!({"name": "notes.txt"})])
                            .collect();
                        let next = next.map(|n| {
                            let host = if self.foreign_page {
                                "graph.example.com"
                            } else {
                                ONEDRIVE_API_HOST
                            };
                            format!("https://{host}{base}/children?skip={n}")
                        });
                        return json(
                            200,
                            serde_json::json!({"value": value, "@odata.nextLink": next}),
                        );
                    }
                    if request.method == "DELETE" {
                        let name = rest.trim_start_matches(":/").trim_end_matches(':');
                        let gone = self.files.lock().unwrap().remove(name).is_some();
                        return json(if gone { 204 } else { 404 }, serde_json::json!({}));
                    }
                    let (name, verb) = rest
                        .strip_prefix(":/")
                        .and_then(|r| r.split_once(":/"))
                        .unwrap();
                    match (request.method, verb) {
                        ("PUT", "content") => {
                            if self.full {
                                return json(507, serde_json::json!({}));
                            }
                            self.files
                                .lock()
                                .unwrap()
                                .insert(name.to_owned(), request.body.clone());
                            json(201, serde_json::json!({}))
                        }
                        ("POST", "createUploadSession") => {
                            let key = format!("s{}", self.sessions.lock().unwrap().len());
                            self.sessions
                                .lock()
                                .unwrap()
                                .insert(key.clone(), (name.to_owned(), Vec::new()));
                            let host = self.session_host.lock().unwrap().clone();
                            json(
                                200,
                                serde_json::json!({"uploadUrl": format!("https://{host}/up?session={key}")}),
                            )
                        }
                        ("GET", "content") => match self.files.lock().unwrap().get(name) {
                            Some(bytes) => self.save(request, bytes),
                            None => json(404, serde_json::json!({})),
                        },
                        _ => json(400, serde_json::json!({})),
                    }
                }
                Provider::Google => {
                    assert_eq!(host, GOOGLE_API_HOST);
                    match (request.method, path.as_str()) {
                        ("GET", "/drive/v3/files") => {
                            assert_eq!(
                                Self::query(url, "spaces").as_deref(),
                                Some("appDataFolder")
                            );
                            if let Some(q) = Self::query(url, "q") {
                                let name = q.trim_start_matches("name = '").trim_end_matches('\'');
                                let found = self.files.lock().unwrap().contains_key(name);
                                let files: Vec<_> = found
                                    .then(|| serde_json::json!({"id": format!("id{}", &name[name.len() - 8..]), "name": name}))
                                    .into_iter()
                                    .collect();
                                return json(200, serde_json::json!({"files": files}));
                            }
                            let after =
                                Self::query(url, "pageToken").map_or(0, |s| s.parse().unwrap());
                            let (names, next) = self.page_of(after);
                            let files: Vec<_> = names
                                .into_iter()
                                .map(|(id, n)| serde_json::json!({"id": id, "name": n}))
                                .chain([serde_json::json!({"id": "x/../y", "name": "o-bad"})])
                                .collect();
                            json(
                                200,
                                serde_json::json!({"files": files, "nextPageToken": next.map(|n| n.to_string())}),
                            )
                        }
                        ("POST", "/upload/drive/v3/files") => {
                            if self.full {
                                return json(
                                    403,
                                    serde_json::json!({"error": {"errors": [{"reason": "storageQuotaExceeded"}]}}),
                                );
                            }
                            let meta: serde_json::Value =
                                serde_json::from_slice(&request.body).unwrap();
                            assert_eq!(meta["parents"][0], "appDataFolder");
                            let name = meta["name"].as_str().unwrap().to_owned();
                            let key = format!("g{}", self.sessions.lock().unwrap().len());
                            self.sessions
                                .lock()
                                .unwrap()
                                .insert(key.clone(), (name, Vec::new()));
                            Answer {
                                status: 200,
                                location: Some(format!(
                                    "https://{GOOGLE_API_HOST}/upload/drive/v3/files?uploadType=resumable&session={key}"
                                )),
                                body: Vec::new(),
                            }
                        }
                        ("DELETE", file) => {
                            let id = file.strip_prefix("/drive/v3/files/").unwrap();
                            let name = self.name_of_id(id);
                            let gone = name
                                .and_then(|n| self.files.lock().unwrap().remove(&n))
                                .is_some();
                            json(if gone { 204 } else { 404 }, serde_json::json!({}))
                        }
                        ("GET", files) => {
                            assert_eq!(Self::query(url, "alt").as_deref(), Some("media"));
                            let id = files.strip_prefix("/drive/v3/files/").unwrap();
                            let name = self.name_of_id(id);
                            match name.and_then(|n| self.files.lock().unwrap().get(&n).cloned()) {
                                Some(bytes) => self.save(request, &bytes),
                                None => json(404, serde_json::json!({})),
                            }
                        }
                        _ => json(400, serde_json::json!({})),
                    }
                }
            }
        }
    }

    impl Web for FakeWeb {
        fn send(&self, request: Request) -> Boxed<'_, Result<Answer, CloudProblem>> {
            Box::pin(async move {
                assert!(
                    self.1.policy().allows(&request.url),
                    "a request outside the provider's hosts"
                );
                self.0.log.lock().unwrap().push((
                    request.method.to_owned(),
                    request.url.host_str().unwrap().to_owned(),
                    request.token.is_some(),
                ));
                Ok(self.0.answer(self.1, &request))
            })
        }
    }

    /// Hands out the fake's token; a renewal hands out its next one.
    struct Keys(Arc<Fake>, AtomicUsize, bool);

    impl Access for Keys {
        fn token(&self, renew: bool) -> Boxed<'_, Result<String, CloudProblem>> {
            Box::pin(async move {
                if renew {
                    self.1.fetch_add(1, Ordering::SeqCst);
                    if !self.2 {
                        return Err(CloudProblem::SignedOut);
                    }
                    return Ok(self.0.token.lock().unwrap().clone());
                }
                Ok("t0".to_owned())
            })
        }
    }

    fn make(fake: &Arc<Fake>, provider: Provider) -> (Cloud, Arc<Fake>) {
        let mut cloud = Cloud::new(
            provider,
            Box::new(FakeWeb(fake.clone(), provider)),
            Box::new(Keys(fake.clone(), AtomicUsize::new(0), true)),
        );
        cloud.chunk = 1280 * 1024;
        (cloud, fake.clone())
    }

    fn name(n: u8) -> String {
        format!("o-{:064x}", u64::from(n) + 0x1000_0000)
            .chars()
            .take(66)
            .collect()
    }

    fn file(dir: &Path, n: usize) -> (PathBuf, Vec<u8>) {
        let bytes: Vec<u8> = (0..n).map(|i| (i * 7 % 251) as u8).collect();
        let path = dir.join(format!("f{n}"));
        std::fs::write(&path, &bytes).unwrap();
        (path, bytes)
    }

    #[tokio::test]
    async fn files_go_and_come_back_through_both_clouds() {
        for provider in [Provider::OneDrive, Provider::Google] {
            let dir = tempfile::tempdir().unwrap();
            let fake = Fake::new(2);
            let (cloud, fake) = make(&fake, provider);
            // Empty, small, over OneDrive's one-request size, several pieces.
            let sizes = [0, 1000, 5 * 1024 * 1024 + 3];
            for (i, size) in sizes.into_iter().enumerate() {
                let (path, bytes) = file(dir.path(), size);
                let n = name(i as u8);
                let before = cloud.streamed();
                cloud.put(&n, &path).await.unwrap();
                assert_eq!(fake.files.lock().unwrap()[&n], bytes, "{provider:?} {size}");
                assert_eq!(
                    cloud.streamed() - before,
                    size as u64,
                    "{provider:?}: every piece counted once"
                );
            }
            let names = cloud.names().await.unwrap();
            assert_eq!(
                names.len(),
                3,
                "{provider:?}: pages followed, junk left out"
            );
            let fresh = Cloud::new(
                provider,
                Box::new(FakeWeb(fake.clone(), provider)),
                Box::new(Keys(fake.clone(), AtomicUsize::new(0), true)),
            );
            for (i, size) in sizes.into_iter().enumerate() {
                let into = dir.path().join("got");
                fresh.get(&name(i as u8), &into, size as u64).await.unwrap();
                assert_eq!(std::fs::read(&into).unwrap(), file(dir.path(), size).1);
            }
            // The token went to the API host only.
            for (_, host, token) in fake.log.lock().unwrap().iter() {
                let api = host == ONEDRIVE_API_HOST || host == GOOGLE_API_HOST;
                assert!(api || !token, "{provider:?}: a token went to {host}");
            }
        }
    }

    #[tokio::test]
    async fn only_the_named_file_of_ours_is_removed() {
        for provider in [Provider::OneDrive, Provider::Google] {
            let dir = tempfile::tempdir().unwrap();
            let fake = Fake::new(10);
            let (cloud, fake) = make(&fake, provider);
            let (path, _) = file(dir.path(), 10);
            for n in [1, 2] {
                cloud.put(&name(n), &path).await.unwrap();
            }
            cloud.remove(&name(1)).await.unwrap();
            assert!(!fake.files.lock().unwrap().contains_key(&name(1)));
            assert!(fake.files.lock().unwrap().contains_key(&name(2)));
            // One already gone (another device removed it) is no failure.
            cloud.remove(&name(1)).await.unwrap();
            // A name that is not the launcher's own never leaves here.
            for bad in ["notes.txt", "../o-1", ""] {
                assert_eq!(cloud.remove(bad).await, Err(CloudProblem::Junk), "{bad}");
            }
        }
    }

    #[tokio::test]
    async fn the_folder_says_what_it_holds() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Fake::new(2);
        let (cloud, fake) = make(&fake, Provider::OneDrive);
        assert_eq!(cloud.used().await.unwrap(), Some(0));
        let (path, _) = file(dir.path(), 1000);
        cloud.put(&name(1), &path).await.unwrap();
        assert_eq!(cloud.used().await.unwrap(), Some(1000));
        *fake.token.lock().unwrap() = "t9".to_owned();
        assert_eq!(cloud.used().await.unwrap(), Some(1000), "renewed once");
        let (google, _) = make(&Fake::new(2), Provider::Google);
        assert_eq!(google.used().await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_refused_token_is_renewed_once() {
        let dir = tempfile::tempdir().unwrap();
        for provider in [Provider::OneDrive, Provider::Google] {
            let fake = Fake::new(10);
            let keys = Keys(fake.clone(), AtomicUsize::new(0), true);
            let cloud = Cloud::new(
                provider,
                Box::new(FakeWeb(fake.clone(), provider)),
                Box::new(keys),
            );
            let (path, _) = file(dir.path(), 10);
            cloud.put(&name(1), &path).await.unwrap();
            let gone = Cloud::new(
                provider,
                Box::new(FakeWeb(fake.clone(), provider)),
                Box::new(Keys(fake.clone(), AtomicUsize::new(0), false)),
            );
            assert_eq!(gone.names().await, Err(CloudProblem::SignedOut));
        }
    }

    #[tokio::test]
    async fn urls_the_cloud_hands_back_stay_on_its_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Fake::new(10);
        *fake.session_host.lock().unwrap() = "uploads.example.com".to_owned();
        let (cloud, fake) = make(&fake, Provider::OneDrive);
        let (path, _) = file(dir.path(), 5 * 1024 * 1024);
        assert_eq!(cloud.put(&name(1), &path).await, Err(CloudProblem::Junk));
        assert!(fake.files.lock().unwrap().is_empty());
        // The log says why, in fixed words; once.
        assert_eq!(
            cloud.last_failure().as_deref(),
            Some("an address on a host it may not use")
        );
        assert_eq!(cloud.last_failure(), None);

        let paged = Arc::new(Fake {
            page: 1,
            foreign_page: true,
            token: Mutex::new("t1".to_owned()),
            ..Fake::default()
        });
        let (cloud, paged) = make(&paged, Provider::OneDrive);
        for n in 0..3 {
            paged.files.lock().unwrap().insert(name(n), vec![n]);
        }
        assert_eq!(cloud.names().await, Err(CloudProblem::Junk));
    }

    #[tokio::test]
    async fn a_full_cloud_and_junk_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        for provider in [Provider::OneDrive, Provider::Google] {
            let full = Arc::new(Fake {
                page: 10,
                full: true,
                token: Mutex::new("t1".to_owned()),
                ..Fake::default()
            });
            let (cloud, _) = make(&full, provider);
            let (path, _) = file(dir.path(), 10);
            assert_eq!(cloud.put(&name(1), &path).await, Err(CloudProblem::Full));

            let greedy = Arc::new(Fake {
                page: 10,
                greedy: true,
                token: Mutex::new("t1".to_owned()),
                ..Fake::default()
            });
            let (cloud, greedy) = make(&greedy, provider);
            greedy.files.lock().unwrap().insert(name(2), vec![1; 10]);
            let into = dir.path().join("got");
            assert_eq!(
                cloud.get(&name(2), &into, 10).await,
                Err(CloudProblem::Junk)
            );
            assert!(!into.exists(), "what was too big is not kept");
            assert_eq!(
                cloud.get(&name(3), &into, 10).await,
                Err(CloudProblem::Missing)
            );
        }
    }

    #[tokio::test]
    async fn names_the_launcher_did_not_make_are_never_sent() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Fake::new(10);
        for provider in [Provider::OneDrive, Provider::Google] {
            let (cloud, fake) = make(&fake, provider);
            let (path, _) = file(dir.path(), 10);
            for bad in ["../x", "o-' or name contains '", "w-ABC", "", "notes.txt"] {
                assert_eq!(cloud.put(bad, &path).await, Err(CloudProblem::Junk));
                assert_eq!(
                    cloud.get(bad, &dir.path().join("x"), 10).await,
                    Err(CloudProblem::Junk)
                );
            }
            assert!(fake.log.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn answers_mean_what_they_say() {
        assert_eq!(problem_of(401, b""), CloudProblem::SignedOut);
        assert_eq!(problem_of(507, b""), CloudProblem::Full);
        assert_eq!(
            problem_of(403, br#"{"error":{"code":"quotaLimitReached"}}"#),
            CloudProblem::Full
        );
        assert_eq!(
            problem_of(403, br#"{"errors":[{"reason":"userRateLimitExceeded"}]}"#),
            CloudProblem::Later
        );
        assert_eq!(problem_of(403, b"{}"), CloudProblem::SignedOut);
        assert_eq!(problem_of(429, b""), CloudProblem::Later);
        assert_eq!(problem_of(503, b""), CloudProblem::Later);
        assert_eq!(problem_of(400, b""), CloudProblem::Junk);
        assert!(google_id_ok("1AbC_-x"));
        assert!(!google_id_ok("a/b") && !google_id_ok(""));
    }
}
