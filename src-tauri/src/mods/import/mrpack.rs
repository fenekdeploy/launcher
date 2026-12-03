//! Local Modrinth `.mrpack` archives: parsing `modrinth.index.json` and fetching
//! catalog-known files through `files-mods.lapi.sh` while asking the catalog to
//! add any unknown ones.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::Value;

use super::names::clean_name;
use super::report::LeftOut;
use super::{cancelled, launchers_own, unreadable};
use crate::download::{CancelToken, Digest, DownloadRequest, Executor, ExecutorConfig};
use crate::error::{LauncherError, LauncherResult};
use crate::loader::LoaderKind;
use crate::mods::content::{self, Progress, Sink};
use crate::mods::pack::pack_path;
use crate::mods::{Catalog, Found, Version, VersionFile, our_file};
use crate::net::SourcePolicy;
use crate::storage::paths::{DataRoot, InstanceId, Sha256, is_within};

/// Largest `modrinth.index.json` read from a local `.mrpack`.
pub(super) const MAX_INDEX: u64 = 8 * 1024 * 1024;
/// Maximum `files[]` entries read from a local `.mrpack`.
const MAX_FILES: usize = 5000;
/// Largest single declared file size accepted from `modrinth.index.json`.
const MAX_FILE_SIZE: u64 = 1024 * 1024 * 1024;
/// Concurrent `catalog.version` lookups when resolving a local `.mrpack`.
const VERSION_CONCURRENCY: usize = 8;

/// A client-side file listed in a local `.mrpack`'s `modrinth.index.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MrpackFile {
    /// Validated path relative to the game directory.
    pub path: String,
    /// Lowercase 40-char hex SHA-1 from `hashes.sha1`, when valid.
    pub sha1: Option<String>,
    /// Declared file size in bytes (bounded).
    pub size: u64,
}

/// Parsed metadata and file list of a local `.mrpack`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Parsed {
    pub name: Option<String>,
    pub game: Option<String>,
    pub loader: Option<LoaderKind>,
    pub loader_hint: Option<String>,
    pub files: Vec<MrpackFile>,
    pub left_out: u64,
    pub left: LeftOut,
}

/// Result of resolving and downloading a local `.mrpack`'s `files[]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DownloadSummary {
    pub files: u64,
    pub kept: u64,
    pub left_out: u64,
}

/// Planned downloads and catalog queue counts produced by [`resolve`].
#[derive(Debug, Default)]
pub(super) struct Plan {
    pub requests: Vec<DownloadRequest>,
    pub kept: u64,
    pub left_out: u64,
    #[cfg_attr(not(test), allow(dead_code))]
    pub queued_for_catalog: u64,
    #[cfg_attr(not(test), allow(dead_code))]
    pub requested_fetch: u64,
}

fn valid_sha1(value: Option<&str>) -> Option<String> {
    let raw = value?;
    if raw.len() != 40 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(raw.to_ascii_lowercase())
}

/// Parses `modrinth.index.json` (formatVersion 1, game `"minecraft"`).
pub(super) fn parse(text: &str) -> LauncherResult<Parsed> {
    let value: Value = serde_json::from_str(text).map_err(|_| unreadable())?;
    if value["formatVersion"].as_u64() != Some(1) || value["game"].as_str() != Some("minecraft") {
        return Err(unreadable());
    }
    let name = value["name"]
        .as_str()
        .map(clean_name)
        .filter(|n| !n.is_empty());

    let deps = &value["dependencies"];
    let game = deps["minecraft"]
        .as_str()
        .filter(|v| crate::loader::valid_version(v))
        .map(str::to_owned);

    let (loader, loader_hint) = [
        ("neoforge", LoaderKind::NeoForge),
        ("forge", LoaderKind::Forge),
        ("quilt-loader", LoaderKind::Quilt),
        ("fabric-loader", LoaderKind::Fabric),
    ]
    .into_iter()
    .find_map(|(key, kind)| {
        let ver = deps[key]
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty() && v.len() <= 64 && !v.chars().any(char::is_control))?;
        Some((Some(kind), Some(ver.to_owned())))
    })
    .unwrap_or((None, None));

    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut left_out = 0u64;
    let mut left = LeftOut::default();

    for entry in value["files"].as_array().into_iter().flatten() {
        if entry["env"]["client"].as_str() == Some("unsupported") {
            continue;
        }
        let raw_path = entry["path"].as_str().unwrap_or_default();
        let path = raw_path.replace('\\', "/");
        if !pack_path(&path) || launchers_own(&path) {
            left_out += 1;
            left.add(&path);
            continue;
        }
        if !seen.insert(path.clone()) {
            continue;
        }
        if files.len() >= MAX_FILES {
            left_out += 1;
            left.other += 1;
            continue;
        }
        let sha1 = valid_sha1(entry["hashes"]["sha1"].as_str());
        let size = entry["fileSize"].as_u64().unwrap_or(0).min(MAX_FILE_SIZE);
        files.push(MrpackFile { path, sha1, size });
    }

    Ok(Parsed {
        name,
        game,
        loader,
        loader_hint,
        files,
        left_out,
        left,
    })
}

/// Picks the file inside a catalog `Version` that matches a `.mrpack` entry.
pub(super) fn pick_version_file<'a>(
    version: &'a Version,
    path: &str,
    size: u64,
) -> Option<&'a VersionFile> {
    let file_name = path.rsplit('/').next().unwrap_or(path);
    version
        .files
        .iter()
        .find(|f| f.name == file_name && (size == 0 || f.size == size))
        .or_else(|| version.files.iter().find(|f| f.name == file_name))
        .or_else(|| (size > 0).then(|| version.files.iter().find(|f| f.size == size))?)
        .or_else(|| version.files.iter().find(|f| f.primary))
        .or_else(|| version.files.first())
}

/// Resolves a local `.mrpack`'s `files[]` strictly against `mods.lapi.sh`.
/// Unknown SHA-1s are submitted to `catalog.find()` so the catalog queues them,
/// and catalog versions without cached files are nudged via `catalog.fetch()`.
pub(super) async fn resolve<C: Catalog>(
    catalog: &C,
    game: &Path,
    id: InstanceId,
    files: &[MrpackFile],
    harmful: &HashSet<String>,
    cancel: &CancelToken,
) -> LauncherResult<Plan> {
    if files.is_empty() {
        return Ok(Plan::default());
    }
    if cancel.is_cancelled() {
        return Err(cancelled());
    }

    // Deduplicated SHA-1s to look up in the catalog.
    let mut unique_sha1s: Vec<String> = Vec::new();
    let mut sha1_seen: HashSet<&str> = HashSet::new();
    for file in files {
        if let Some(sha1) = file.sha1.as_deref()
            && sha1_seen.insert(sha1)
        {
            unique_sha1s.push(sha1.to_owned());
        }
    }

    let mut found_by_sha1: HashMap<String, Found> = HashMap::new();
    for chunk in unique_sha1s.chunks(200) {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        for found in catalog.lookup(chunk).await? {
            found_by_sha1.entry(found.hash.clone()).or_insert(found);
        }
    }

    // Queue unknown non-harmful SHA-1s so the catalog adds them for everyone.
    let missing_for_find: Vec<(String, Option<u64>)> = unique_sha1s
        .iter()
        .filter(|sha| !found_by_sha1.contains_key(*sha) && !harmful.contains(*sha))
        .map(|sha| (sha.clone(), None))
        .collect();
    let queued_for_catalog = missing_for_find.len() as u64;
    for chunk in missing_for_find.chunks(200) {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let _ = catalog.find(chunk).await;
    }

    // Fetch catalog Version details for every matched version_id in bounded parallel batches.
    let mut version_ids: Vec<String> = Vec::new();
    let mut vid_seen: HashSet<&str> = HashSet::new();
    for found in found_by_sha1.values() {
        if vid_seen.insert(found.version_id.as_str()) {
            version_ids.push(found.version_id.clone());
        }
    }

    let mut versions: HashMap<String, Version> = HashMap::new();
    for chunk in version_ids.chunks(VERSION_CONCURRENCY) {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let results =
            futures_util::future::join_all(chunk.iter().map(|vid| catalog.version(vid))).await;
        for (vid, result) in chunk.iter().zip(results) {
            if let Ok(version) = result {
                versions.insert(vid.clone(), version);
            }
        }
    }

    let mut plan = Plan {
        queued_for_catalog,
        ..Plan::default()
    };
    let mut fetched_versions: HashSet<String> = HashSet::new();

    for file in files {
        let Some(sha1) = file.sha1.as_deref() else {
            plan.left_out += 1;
            continue;
        };
        if harmful.contains(sha1) {
            plan.left_out += 1;
            continue;
        }
        let Some(found) = found_by_sha1.get(sha1) else {
            plan.left_out += 1;
            continue;
        };
        let Some(version) = versions.get(&found.version_id) else {
            plan.left_out += 1;
            continue;
        };
        let Some(vf) = pick_version_file(version, &file.path, file.size) else {
            plan.left_out += 1;
            continue;
        };
        if vf.held {
            plan.left_out += 1;
            continue;
        }
        let (Some(url_str), Some(sha256_str)) = (vf.url.as_deref(), vf.sha256.as_deref()) else {
            if fetched_versions.insert(found.version_id.clone()) {
                let _ = catalog.fetch(&found.version_id).await;
                plan.requested_fetch += 1;
            }
            plan.left_out += 1;
            continue;
        };
        let Some(url) = our_file(url_str, sha256_str) else {
            plan.left_out += 1;
            continue;
        };
        let Ok(sha256) = Sha256::parse(sha256_str) else {
            plan.left_out += 1;
            continue;
        };
        let target = file
            .path
            .split('/')
            .fold(game.to_path_buf(), |p, s| p.join(s));
        if !is_within(game, &target) {
            plan.left_out += 1;
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.is_file() && meta.len() == vf.size {
                plan.kept += 1;
                continue;
            }
            plan.left_out += 1;
            continue;
        }
        plan.requests.push(DownloadRequest {
            source: SourcePolicy::ModsCatalog,
            url,
            path: format!("instances/{id}/game/{}", file.path),
            size: vf.size,
            digest: Digest::Sha256(sha256),
            label: file.path.rsplit('/').next().map(str::to_owned),
        });
    }

    Ok(plan)
}

/// Resolves and downloads catalog-known files of a local `.mrpack` into the
/// installation's game directory.
#[allow(clippy::too_many_arguments)]
pub async fn download<C: Catalog>(
    catalog: &C,
    installer: &content::Installer,
    root: &DataRoot,
    id: InstanceId,
    files: &[MrpackFile],
    harmful: &HashSet<String>,
    cancel: &CancelToken,
    emit: &(dyn Fn(Progress) + Send + Sync),
) -> LauncherResult<DownloadSummary> {
    if files.is_empty() {
        return Ok(DownloadSummary::default());
    }
    let game = root.game_dir(id);
    let plan = resolve(catalog, &game, id, files, harmful, cancel).await?;
    let total_to_download = plan.requests.len() as u64;

    if !plan.requests.is_empty() {
        let requests = {
            let root = root.clone();
            let requests = plan.requests;
            tokio::task::spawn_blocking(move || super::super::depot::take(&root, requests))
                .await
                .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?
        };
        let executor = Executor::new(
            installer.transport.clone(),
            root.clone(),
            ExecutorConfig::default(),
        );
        let sink = Sink {
            instance: id.to_string(),
            emit,
        };
        executor
            .run(uuid::Uuid::new_v4(), requests.clone(), cancel, &sink)
            .await?;
        let root_keep = root.clone();
        let _ =
            tokio::task::spawn_blocking(move || super::super::depot::keep(&root_keep, &requests))
                .await;
    }

    Ok(DownloadSummary {
        files: total_to_download,
        kept: plan.kept,
        left_out: plan.left_out,
    })
}
