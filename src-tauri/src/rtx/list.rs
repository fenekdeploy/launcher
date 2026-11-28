//! The signed list of NVIDIA's RTX Remix releases at upd.lapi.sh: a new
//! release the security review checked reaches players without a launcher update.
//!
//! CI signs `shared/rtx-remix.json` with the update key when it changes on main and
//! again every month (`services/upd/src/rtx_remix.rs`); the trusted comment names
//! the kind `rtx-remix` and a serial that grows with every list, and the list holds
//! for 120 days. The launcher asks for it with the update check, takes it only when
//! the signature verifies with the built-in public key, it still holds and its
//! serial is higher than the one it has, keeps it in `rtx/list.json` and reads it
//! again at the next start. Every release in it is checked as the built-in ones are
//! (`super::parse`: NVIDIA's GitHub releases or the pinned CurseForge files, by
//! size and SHA-256). Nothing about the player is sent: the request is a plain GET
//! of one file.

use std::io::Read as _;

use base64::Engine as _;
use serde::Deserialize;

use super::Release;
use crate::download::resolve_managed_path;
use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;

/// What every list's signature names.
const KIND: &str = "rtx-remix";
/// Its address on the update server.
pub const PATH: &str = "/v1/rtx-remix.json";
/// Where the launcher keeps it.
const KEPT: &str = "rtx/list.json";
/// Bounds, as the server's.
const MAX_BYTES: u64 = 64 * 1024;
const MAX_VALID_SECONDS: u64 = 120 * 24 * 60 * 60;

#[derive(Deserialize)]
struct Envelope {
    list: String,
    signature: String,
}

#[derive(Deserialize)]
struct Head {
    kind: String,
    serial: u64,
    expires: u64,
}

/// A verified list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub serial: u64,
    pub expires: u64,
    /// Newest first.
    pub releases: Vec<Release>,
}

/// The list in `bytes` when its signature verifies with `public_key` (Tauri's
/// base64 form), names this kind and the list's serial, it holds at `now`, and
/// every release in it is as the built-in list's would have to be.
pub fn verify(public_key: &str, bytes: &[u8], now: u64) -> Option<Listed> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let envelope: Envelope = serde_json::from_slice(bytes).ok()?;
    let b64 = |s: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let key = minisign_verify::PublicKey::decode(&b64(public_key)?).ok()?;
    let signature = minisign_verify::Signature::decode(&b64(&envelope.signature)?).ok()?;
    key.verify(envelope.list.as_bytes(), &signature, false)
        .ok()?;
    let head: Head = serde_json::from_str(&envelope.list).ok()?;
    let field = |name: &str| {
        signature
            .trusted_comment()
            .split('\t')
            .find_map(|f| f.strip_prefix(name))
    };
    let named = head.kind == KIND
        && field("kind:") == Some(KIND)
        && field("serial:") == Some(head.serial.to_string().as_str());
    let holds = head.serial > 0
        && head.expires > head.serial
        && head.expires - head.serial <= MAX_VALID_SECONDS
        && head.expires > now;
    if !(named && holds) {
        return None;
    }
    Some(Listed {
        serial: head.serial,
        expires: head.expires,
        releases: super::parse(&envelope.list)?,
    })
}

fn kept_path(root: &DataRoot) -> Option<std::path::PathBuf> {
    resolve_managed_path(root, KEPT).ok()
}

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Uses the list kept on disk when it verifies and still holds.
pub fn load_kept(root: &DataRoot, public_key: &str) {
    let Some(path) = kept_path(root) else {
        return;
    };
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .is_ok();
    if read && let Some(listed) = verify(public_key, &bytes, now()) {
        super::use_listed(listed);
    }
}

/// What [`take`] did with a fetched list.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    /// Kept and in use: newer than the one before. Its newest release.
    New(String),
    /// Not newer than the list in use.
    Same,
    /// Not signed with the update key as a list, or not valid, or expired, or it could
    /// not be kept.
    Refused,
}

impl Taken {
    /// Whether the list was accepted (in use, or not newer than the one in use): only
    /// then is its ETag kept, so a refused or unwritten list is asked for again.
    pub fn accepted(&self) -> bool {
        !matches!(self, Self::Refused)
    }
}

/// Keeps `bytes` and uses the list when it verifies and is newer.
pub fn take(root: &DataRoot, public_key: &str, bytes: &[u8], now: u64) -> Taken {
    let Some(listed) = verify(public_key, bytes, now) else {
        return Taken::Refused;
    };
    if super::listed_serial().is_some_and(|serial| listed.serial <= serial) {
        return Taken::Same;
    }
    let Some(path) = kept_path(root) else {
        return Taken::Refused;
    };
    let newest = listed
        .releases
        .first()
        .map(|r| r.version.clone())
        .unwrap_or_default();
    let written = path
        .parent()
        .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
        && crate::storage::atomic::write(&path, bytes).is_ok();
    if written {
        super::use_listed(listed);
        Taken::New(newest)
    } else {
        Taken::Refused
    }
}

/// The ETag of the last list [`take`] accepted: a refused or unwritten one is asked again.
static RTX_ETAG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Asks the update server, on the way in use, for the list, and keeps it as
/// [`take`] says. `None` when it could not be asked or there is none yet.
pub async fn refresh(root: &DataRoot, client: &PublicClient, public_key: &str) -> Option<Taken> {
    let url = SourcePolicy::Routes
        .check(&format!(
            "{}{PATH}",
            crate::routes::base(crate::routes::Service::Upd)
        ))
        .ok()?;
    let cached_etag = RTX_ETAG.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let (status, headers, bytes) = match client
        .fetch_document(
            &url,
            |mut req| {
                req = req.timeout(std::time::Duration::from_secs(30));
                if let Some(etag) = cached_etag.as_deref() {
                    req = req.header(reqwest::header::IF_NONE_MATCH, etag);
                }
                req
            },
            usize::try_from(MAX_BYTES).unwrap_or(usize::MAX),
        )
        .await
    {
        Ok(answer) => answer,
        Err(error) if error.code == crate::error::ErrorCode::UnsupportedVersionMetadata => {
            return Some(Taken::Refused);
        }
        Err(_) => return None,
    };
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Some(Taken::Same);
    }
    if status != reqwest::StatusCode::OK {
        return None;
    }
    let etag = PublicClient::etag_header(&headers);
    let root = root.clone();
    let key = public_key.to_owned();
    let taken = tokio::task::spawn_blocking(move || take(&root, &key, &bytes, now()))
        .await
        .ok()?;
    *RTX_ETAG.lock().unwrap_or_else(|e| e.into_inner()) = etag.filter(|_| taken.accepted());
    Some(taken)
}
