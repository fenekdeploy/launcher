//! The renderer's files: the pinned jar (a release file of its own, or read
//! out of the pinned archive), kept in the launcher's own files under `rtx/`, and the list of the runtime files that
//! the jar unpacks into the game folder, made from the verified jar itself.
//!
//! The list is checked before every game: a runtime file that differs, is missing,
//! or a program that is not on it, and the runtime's files and the mod's marker go,
//! so the mod unpacks them again from the pinned jar.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use super::Release;
use crate::download::{
    CancelToken, Digest, DownloadRequest, Executor, ProgressSink, resolve_managed_path,
};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::net::SourcePolicy;
use crate::storage::paths::{DataRoot, Sha256 as Sha256Hex};

/// Under the data root.
const FOLDER: &str = "rtx";
/// The runtime folders in the jar, by the machine they are for (the mod's names).
const SDK_IN_JAR: &[(&str, &str)] = &[
    ("win64", "native/remix-sdk-win64/"),
    ("arm64", "native/remix-sdk-arm64/"),
];
/// In the game folder, as the mod names them.
pub const SDK_DIR: &str = "remix-sdk";
pub const MARKER: &str = ".rtx-remix-version";
/// Bounds for the jar's runtime and the game folder's copy of it.
const MAX_SDK_FILES: usize = 20_000;
const MAX_SDK_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MAX_PATH_CHARS: usize = 400;
const MAX_LIST_BYTES: u64 = 16 * 1024 * 1024;
/// Files of the runtime that Windows can run or load, or that change what it loads
/// (`.manifest`, `.local`): checked by their SHA-256 before every game. The rest
/// (shaders, textures, settings) by their size.
const PROGRAMS: &[&str] = &[
    "dll", "exe", "sys", "drv", "ocx", "cpl", "scr", "com", "pyd", "bat", "cmd", "ps1", "vbs",
    "js", "jar", "msi", "py", "manifest", "local",
];

/// One runtime file in the jar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    size: u64,
    sha256: String,
}

/// What the launcher made from the verified jar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct List {
    jar_sha256: String,
    jar_size: u64,
    /// The jar's modification time when it was verified, seconds; a jar with
    /// another time is hashed again.
    jar_modified: u64,
    /// By machine (`win64`, `arm64`), by path under `remix-sdk/` with `/`.
    sdk: BTreeMap<String, BTreeMap<String, Entry>>,
}

fn place(root: &DataRoot, name: &str) -> LauncherResult<PathBuf> {
    resolve_managed_path(root, &format!("{FOLDER}/{name}"))
}

fn modified_secs(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// The SHA-256 of a file of exactly `size` bytes; `None` for any other size.
fn hash_file(path: &Path, size: u64) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() != size {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut read = 0u64;
    loop {
        let n = file.read(&mut buffer).ok()?;
        if n == 0 {
            break;
        }
        read += n as u64;
        if read > size {
            return None;
        }
        hasher.update(&buffer[..n]);
    }
    (read == size).then(|| hex::encode(hasher.finalize()))
}

fn read_list(path: &Path) -> Option<List> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_LIST_BYTES {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// The pinned jar and its runtime list, when both are here and the jar is the
/// pinned one (hashed again when its size or time changed).
fn verified(root: &DataRoot, release: &Release) -> Option<(PathBuf, List)> {
    let jar = place(root, &format!("{}.jar", release.jar.sha256)).ok()?;
    let list_path = place(root, &format!("{}.files.json", release.jar.sha256)).ok()?;
    let mut list = read_list(&list_path)?;
    if list.jar_sha256 != release.jar.sha256 || list.jar_size != release.jar.size {
        return None;
    }
    let meta = std::fs::symlink_metadata(&jar).ok()?;
    if !meta.is_file() || meta.len() != release.jar.size {
        return None;
    }
    let modified = modified_secs(&jar)?;
    if modified != list.jar_modified {
        if hash_file(&jar, release.jar.size)? != release.jar.sha256 {
            return None;
        }
        list.jar_modified = modified;
        let bytes = serde_json::to_vec(&list).ok()?;
        crate::storage::atomic::write(&list_path, &bytes).ok()?;
    }
    Some((jar, list))
}

/// The pinned jar's path, when it is here and verified.
pub fn verified_jar(root: &DataRoot, release: &Release) -> Option<PathBuf> {
    verified(root, release).map(|(jar, _)| jar)
}

/// A path in the jar's runtime folder as a plain relative path, else `None`.
fn relative(name: &str) -> Option<String> {
    if name.is_empty() || name.chars().count() > MAX_PATH_CHARS || name.contains('\\') {
        return None;
    }
    let parts: Vec<&str> = name.split('/').collect();
    let ok = parts.iter().all(|part| {
        !part.is_empty()
            && *part != "."
            && *part != ".."
            && !part
                .chars()
                .any(|c| c.is_control() || matches!(c, ':' | '\0'))
    });
    ok.then(|| parts.join("/"))
}

/// The runtime list of a verified jar.
fn list_of(jar: &Path, release: &Release) -> io::Result<List> {
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let mut zip = zip::ZipArchive::new(File::open(jar)?).map_err(|_| bad("jar"))?;
    let mut sdk: BTreeMap<String, BTreeMap<String, Entry>> = BTreeMap::new();
    let mut count = 0usize;
    let mut total = 0u64;
    let mut buffer = vec![0u8; 1 << 20];
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|_| bad("entry"))?;
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name().map(|n| n.into_owned()) else {
            return Err(bad("entry name"));
        };
        let Some((arch, rest)) = SDK_IN_JAR
            .iter()
            .find_map(|(arch, prefix)| name.strip_prefix(prefix).map(|rest| (*arch, rest)))
        else {
            continue;
        };
        let path = relative(rest).ok_or_else(|| bad("runtime path"))?;
        count += 1;
        let declared = entry.size();
        total = total.saturating_add(declared);
        if count > MAX_SDK_FILES || total > MAX_SDK_BYTES {
            return Err(bad("runtime too big"));
        }
        let mut hasher = Sha256::new();
        let mut read = 0u64;
        loop {
            let n = entry.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            read += n as u64;
            if read > declared {
                return Err(bad("entry size"));
            }
            hasher.update(&buffer[..n]);
        }
        if read != declared {
            return Err(bad("entry size"));
        }
        let entry = Entry {
            size: read,
            sha256: hex::encode(hasher.finalize()),
        };
        sdk.entry(arch.to_owned()).or_default().insert(path, entry);
    }
    if sdk.values().all(BTreeMap::is_empty) {
        return Err(bad("no runtime"));
    }
    Ok(List {
        jar_sha256: release.jar.sha256.clone(),
        jar_size: release.jar.size,
        jar_modified: modified_secs(jar).unwrap_or(0),
        sdk,
    })
}

/// Reads the pinned jar out of the verified archive into `to`, checked by size and
/// SHA-256 as it is written. Nothing else of the archive is read.
fn take_jar(archive: &Path, release: &Release, to: &Path) -> io::Result<()> {
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let mut zip = zip::ZipArchive::new(File::open(archive)?).map_err(|_| bad("archive"))?;
    let mut entry = zip.by_name(&release.jar.at).map_err(|_| bad("no jar"))?;
    if entry.size() != release.jar.size {
        return Err(bad("jar size"));
    }
    let part = to.with_extension("jar.part");
    let mut out = File::create(&part)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut read = 0u64;
    let copied = (|| -> io::Result<()> {
        loop {
            let n = entry.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            read += n as u64;
            if read > release.jar.size {
                return Err(bad("jar size"));
            }
            hasher.update(&buffer[..n]);
            out.write_all(&buffer[..n])?;
        }
        out.sync_all()
    })();
    drop(out);
    if copied.is_err()
        || read != release.jar.size
        || hex::encode(hasher.finalize()) != release.jar.sha256
    {
        let _ = std::fs::remove_file(&part);
        return copied.and(Err(bad("jar")));
    }
    std::fs::rename(&part, to)
}

/// The pinned jar, downloaded and read out of its archive when it is not here yet:
/// the archive from GitHub, else from our mirror (the download's own fallback),
/// then the jar and its runtime list; the archive goes after.
pub async fn ensure_jar(
    root: &DataRoot,
    executor: &Executor,
    release: &Release,
    cancel: &CancelToken,
    sink: &dyn ProgressSink,
) -> LauncherResult<PathBuf> {
    let check = {
        let (root, release) = (root.clone(), release.clone());
        move || verified_jar(&root, &release)
    };
    let have = tokio::task::spawn_blocking(check.clone())
        .await
        .map_err(|_| LauncherError::internal("Checking RTX Remix stopped unexpectedly."))?;
    if let Some(jar) = have {
        return Ok(jar);
    }
    let download = release.download();
    let direct = release.archive.is_none();
    let name = if direct {
        format!("{FOLDER}/{}.jar", download.sha256)
    } else {
        format!("{FOLDER}/{}.zip", download.sha256)
    };
    let request = DownloadRequest {
        source: SourcePolicy::RtxRemix,
        url: SourcePolicy::RtxRemix.check(&download.at)?,
        path: name.clone(),
        size: download.size,
        digest: Digest::Sha256(Sha256Hex::parse(&download.sha256)?),
        label: Some(format!("RTX Remix {}", release.version)),
    };
    executor
        .run(Uuid::new_v4(), vec![request], cancel, sink)
        .await?;
    let fetched = resolve_managed_path(root, &name)?;
    let jar = place(root, &format!("{}.jar", release.jar.sha256))?;
    let list_path = place(root, &format!("{}.files.json", release.jar.sha256))?;
    let release = release.clone();
    tokio::task::spawn_blocking(move || -> io::Result<()> {
        if !direct {
            take_jar(&fetched, &release, &jar)?;
        }
        let list = list_of(&jar, &release)?;
        crate::storage::atomic::write(&list_path, &serde_json::to_vec(&list)?)?;
        if !direct {
            let _ = std::fs::remove_file(&fetched);
        }
        Ok(())
    })
    .await
    .map_err(|_| LauncherError::internal("RTX Remix stopped loading unexpectedly."))?
    .map_err(|e| {
        if e.kind() == io::ErrorKind::InvalidData {
            LauncherError::new(
                ErrorCode::HashMismatch,
                "This RTX Remix archive doesn’t match the one pinned in the launcher.",
            )
        } else {
            LauncherError::from_io(&e, "Reading RTX Remix")
        }
    })?;
    tokio::task::spawn_blocking(check)
        .await
        .map_err(|_| LauncherError::internal("Checking RTX Remix stopped unexpectedly."))?
        .ok_or_else(|| {
            LauncherError::new(
                ErrorCode::HashMismatch,
                "This RTX Remix jar doesn’t match the one pinned in the launcher.",
            )
        })
}

/// The machine the game runs on, as the mod names its runtime folder.
fn this_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "win64"
    }
}

fn is_program(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| PROGRAMS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Whether the game folder's runtime is the jar's: every file of the list there with
/// its size (programs with their SHA-256 too), no link, and no program not on it.
fn runtime_matches(sdk: &Path, wanted: &BTreeMap<String, Entry>) -> bool {
    let mut seen = 0usize;
    let mut stack = vec![(sdk.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return false;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                return false;
            };
            seen += 1;
            if seen > wanted.len() + MAX_SDK_FILES {
                return false;
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                return false;
            };
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                return false;
            };
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if meta.file_type().is_symlink() || is_reparse(&meta) {
                return false;
            }
            if meta.is_dir() {
                // A `<program>.local` folder redirects the DLLs Windows loads.
                if is_program(&path) && !wanted.keys().any(|w| w.starts_with(&format!("{path}/"))) {
                    return false;
                }
                stack.push((entry.path(), path));
                continue;
            }
            match wanted.get(&path) {
                Some(want) if meta.len() != want.size => return false,
                Some(want) if is_program(&path) => {
                    if hash_file(&entry.path(), want.size).as_deref() != Some(&want.sha256) {
                        return false;
                    }
                }
                Some(_) => {}
                None if is_program(&path) => return false,
                None => {}
            }
        }
    }
    wanted.iter().all(|(path, want)| {
        std::fs::symlink_metadata(sdk.join(path)).is_ok_and(|m| m.is_file() && m.len() == want.size)
    })
}

#[cfg(windows)]
fn is_reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Removes a file or folder of the game folder without following a link.
fn remove(path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() && !is_reparse(&meta) => {
            std::fs::remove_dir_all(path)
        }
        Ok(meta) if meta.is_dir() => {
            std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
        }
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Before every game: the game folder's runtime stays only when it is the pinned
/// jar's; otherwise it, the mod's marker and its half-made copies go, and the mod
/// unpacks the runtime again on start.
pub fn check_runtime(root: &DataRoot, release: &Release, game_dir: &Path) -> io::Result<bool> {
    let (_, list) = verified(root, release)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no verified jar"))?;
    let sdk = game_dir.join(SDK_DIR);
    let fine = std::fs::symlink_metadata(&sdk).is_ok_and(|m| m.is_dir())
        && list
            .sdk
            .get(this_arch())
            .is_some_and(|wanted| runtime_matches(&sdk, wanted));
    if fine {
        return Ok(true);
    }
    remove(&game_dir.join(MARKER))?;
    remove(&sdk)?;
    remove(&game_dir.join(format!("{SDK_DIR}.staging")))?;
    // 0.1.1's extractor stages the runtime's settings the same way.
    remove(&game_dir.join("rtx.conf.staging"))?;
    if let Ok(entries) = std::fs::read_dir(game_dir) {
        for entry in entries.flatten().take(10_000) {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|n| n.starts_with(&format!("{SDK_DIR}.old-")))
            {
                remove(&entry.path())?;
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
pub(super) mod testing {
    use super::*;

    pub fn list_of_jar(jar: &Path, release: &Release) -> io::Result<()> {
        list_of(jar, release).map(|_| ())
    }

    pub fn take(archive: &Path, release: &Release, to: &Path) -> io::Result<()> {
        take_jar(archive, release, to)
    }

    /// Writes the list for a test jar as `ensure_jar` would.
    pub fn keep(root: &DataRoot, release: &Release, jar_bytes: &[u8]) -> io::Result<PathBuf> {
        let jar = place(root, &format!("{}.jar", release.jar.sha256)).unwrap();
        std::fs::create_dir_all(jar.parent().unwrap())?;
        std::fs::write(&jar, jar_bytes)?;
        let list = list_of(&jar, release)?;
        let list_path = place(root, &format!("{}.files.json", release.jar.sha256)).unwrap();
        std::fs::write(list_path, serde_json::to_vec(&list)?)?;
        Ok(jar)
    }

    pub fn relative_path(name: &str) -> Option<String> {
        relative(name)
    }
}
