//! Zink on Adreno phones (stage 8): desktop
//! OpenGL 4.6 from our own build of Mesa, zink on Turnip, for the games that draw through
//! the GLFW stand-in (up to 1.21.x), when the player picks it for an installation.
//!
//! The APK does not carry Mesa: the launcher downloads it from the update server the
//! first time a game starts with zink, as it does the phone's Javas.
//! What it takes is in `shared/phone-mesa.json`, built in and signed from the update
//! server (kind `phone-mesa`): the chip families zink is offered on, rules of
//! phones it is not offered on, and each published build with the SHA-256 and size of
//! its archive and of every file in it.
//!
//! The files are native code the game process loads, from a folder the game and its mods
//! could write to, so (security review of #1455):
//!
//! - the archive comes only from `/phone-mesa/<release>/mesa-android-arm64.tar.gz` on
//!   the update server and must have its listed sum;
//! - it is unpacked into a staging folder, plain files of the listed names only, each
//!   with its listed size and sum, then renamed into place
//!   (`runtimes/app-mesa/<archive sum>`);
//! - before every game with zink each file is hashed again and the folder holds nothing
//!   else: a file that changed means no zink for that game, and the next one unpacks
//!   again;
//! - the game process takes the folder only in that shape (`GameLaunch.kt`), and the
//!   game host clears the environment variables that could point Mesa or Vulkan at
//!   other code ([`REFUSED_ENV`]); the window stand-in sets Mesa's own itself.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256 as Sha256Hasher};
use uuid::Uuid;

use crate::download::transport::HttpTransport;
use crate::download::{CancelToken, Digest, DownloadRequest, Executor, ExecutorConfig, NoProgress};
use crate::net::SourcePolicy;
use crate::storage::paths::{DataRoot, Sha256};

/// The list the launcher is built with.
const LIST: &str = include_str!("../../shared/phone-mesa.json");
/// Where every listed archive is, before its release.
pub const BASE: &str = "https://upd.lapi.sh/phone-mesa/";
/// The archive's name for the one processor there is a build for.
pub const ARCHIVE: &str = "mesa-android-arm64.tar.gz";
/// The folder under `runtimes/` the unpacked builds are kept in.
pub const DIR: &str = "app-mesa";
/// Our build is about 10 MB packed; nothing larger is taken.
pub const MAX_ARCHIVE_BYTES: u64 = 96 * 1024 * 1024;
/// About 46 MB unpacked.
pub const MAX_UNPACKED_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_BUILDS: usize = 4;
const MAX_FAMILIES: usize = 16;
const MAX_ABOUT: usize = 2048;
/// The longest a download may take.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// The window stand-in's line on the game's output once zink made the game's context
/// (`android/game/glfw/glfw.c`, `told_zink`), followed by the version and profile.
pub const CONTEXT_LINE: &str = "gamehost: zink context OpenGL ";

/// The files of a build, all of them, in the archive as `./<path>`: Mesa's EGL, its
/// OpenGL (zink), Turnip, our libhardware and the C++ library they share, with Mesa's
/// licence and the version line.
pub const FILES: [&str; 7] = [
    "LICENSE-mesa.rst",
    "VERSION",
    "lib/libEGL_mesa.so",
    "lib/libc++_shared.so",
    "lib/libgallium_dri.so",
    "lib/libhardware.so",
    "lib/libvulkan_freedreno.so",
];

/// The environment variables the game host removes before a game (`gamehost.c`,
/// `removed_env`), so nothing but the window stand-in points Mesa or the Vulkan loader
/// at a driver, a layer or a library. Kept in the launcher, never in a signed list.
pub const REFUSED_ENV: [&str; 12] = [
    "ZINK_ICD_PATH",
    "VK_ICD_FILENAMES",
    "VK_DRIVER_FILES",
    "VK_ADD_DRIVER_FILES",
    "VK_LAYER_PATH",
    "VK_ADD_LAYER_PATH",
    "VK_INSTANCE_LAYERS",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "MESA_LOADER_DRIVER_OVERRIDE",
    "MESA_ANDROID_ZINK_NO_DRM",
    "LIBGL_DRIVERS_PATH",
];

/// One file of a build.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileSum {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

/// One published build.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub arch: String,
    pub release: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub files: Vec<FileSum>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    about: String,
    families: Vec<String>,
    #[serde(default)]
    off: Vec<Value>,
    builds: Vec<Build>,
}

/// The list as the launcher takes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct List {
    pub families: Vec<&'static str>,
    pub off: Vec<Value>,
    /// The first right build; none until one is published.
    pub build: Option<Build>,
}

/// A release like `26.3.0-1`: Mesa's version and our number.
pub fn release_ok(release: &str) -> bool {
    let Some((mesa, ours)) = release.split_once('-') else {
        return false;
    };
    let number =
        |part: &str| (1..=6).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = mesa.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| number(p)) && number(ours)
}

pub(crate) fn sha256_ok(text: &str) -> bool {
    Sha256::parse(text).is_ok() && !text.bytes().all(|b| b == b'0')
}

/// A build as the launcher takes it: aarch64, its one address, real sums and sizes,
/// and exactly the files of [`FILES`] within the bounds.
fn build_ok(build: &Build) -> bool {
    let url = format!("{BASE}{}/{ARCHIVE}", build.release);
    let mut total = 0u64;
    let files_ok = build.files.len() == FILES.len()
        && FILES
            .iter()
            .all(|name| build.files.iter().filter(|f| f.path == *name).count() == 1)
        && build.files.iter().all(|file| {
            total = total.saturating_add(file.size);
            sha256_ok(&file.sha256) && (1..=MAX_FILE_BYTES).contains(&file.size)
        });
    build.arch == "aarch64"
        && release_ok(&build.release)
        && build.url == url
        && sha256_ok(&build.sha256)
        && (1..=MAX_ARCHIVE_BYTES).contains(&build.size)
        && files_ok
        && total <= MAX_UNPACKED_BYTES
}

/// Reads a list: None when it is not right as a whole. Unknown families are left out;
/// a build that is not right is skipped.
pub fn parse(text: &str) -> Option<List> {
    let raw: Raw = serde_json::from_str(text).ok()?;
    if raw.about.len() > MAX_ABOUT
        || raw.families.len() > MAX_FAMILIES
        || raw.off.len() > crate::phone_pace::MAX_RULES
        || raw.builds.len() > MAX_BUILDS
    {
        return None;
    }
    let families = raw
        .families
        .iter()
        .filter_map(|name| {
            crate::launch::phone::GPU_FAMILIES
                .iter()
                .find(|family| {
                    **family == name.as_str() && !matches!(name.as_str(), "other" | "unknown")
                })
                .copied()
        })
        .collect();
    Some(List {
        families,
        off: raw.off,
        build: raw.builds.into_iter().find(build_ok),
    })
}

/// The list in use: the signed one while it holds and is right, else the built-in one.
pub fn list() -> List {
    if let Some(data) = crate::signed_data::current(crate::signed_data::PHONE_MESA)
        && let Ok(text) = serde_json::to_string(&*data)
        && let Some(list) = parse(&text)
    {
        return list;
    }
    parse(LIST).unwrap_or_default()
}

/// Why a game does not get zink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The game draws through SDL (26.x) or asks for a newer Java than 21.
    Version,
    /// Not a chip family the list offers zink on, or a rule turns it off for this phone.
    Phone,
    /// No build is published yet.
    NoBuild,
}

impl Refusal {
    /// A fixed word for the console.
    pub fn word(self) -> &'static str {
        match self {
            Self::Version => "version",
            Self::Phone => "phone",
            Self::NoBuild => "no_build",
        }
    }
}

/// This phone as the list's rules see it: chip family, model and Android version. It is
/// asked off the app state's lock, by [`remember_phone`]; until then no installation
/// offers zink.
static PHONE: std::sync::OnceLock<(&'static str, Option<String>, u32)> = std::sync::OnceLock::new();

/// How often a phone that has not named its chip yet is asked again at the start, and how
/// long apart; the launcher's screen coming back asks anew (`stay::follow_screen`).
#[cfg(target_os = "android")]
const ASKS: u32 = 5;
#[cfg(target_os = "android")]
const ASK_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);

/// Asks the phone for its chip and model, for [`shown`], until it names the chip. Called
/// on a worker thread, since the answer comes from the app's Kotlin side.
#[cfg(target_os = "android")]
pub fn remember_phone() {
    for ask in 0..ASKS {
        if ask > 0 {
            std::thread::sleep(ASK_AGAIN);
        }
        if PHONE.get().is_some() {
            return;
        }
        if let Some(device) = crate::launch::phone::device()
            && crate::launch::android::device_known()
        {
            let model = crate::launch::android::phone_model();
            let _ = PHONE.set((device.gpu, model, device.android));
            return;
        }
    }
}

/// Whether an installation whose game runs on `java` (known once it is installed) shows
/// the zink choice on this phone (Settings → Installations, "Graphics").
pub fn shown(java: Option<u16>) -> bool {
    let phone = PHONE
        .get()
        .map(|(gpu, model, android)| crate::phone_pace::Phone {
            model: model.as_deref(),
            gpu,
            android: *android,
        });
    shown_on(&list(), java, phone)
}

fn shown_on(list: &List, java: Option<u16>, phone: Option<crate::phone_pace::Phone<'_>>) -> bool {
    match (java, phone) {
        (Some(java), Some(phone)) => offered(list, java, phone).is_ok(),
        _ => false,
    }
}

/// The build a game of `java` (the major its version asks for) gets on `phone`, or why not.
pub fn offered<'a>(
    list: &'a List,
    java: u16,
    phone: crate::phone_pace::Phone<'_>,
) -> Result<&'a Build, Refusal> {
    if java > 21 {
        return Err(Refusal::Version);
    }
    if !list.families.contains(&phone.gpu)
        || list
            .off
            .iter()
            .any(|rule| crate::phone_pace::holds(rule, phone))
    {
        return Err(Refusal::Phone);
    }
    list.build.as_ref().ok_or(Refusal::NoBuild)
}

/// Where a build is kept: `runtimes/app-mesa/<archive sum>`.
pub fn build_dir(root: &DataRoot, build: &Build) -> PathBuf {
    root.runtimes_dir().join(DIR).join(&build.sha256)
}

/// Whether `path` is a plain file of `size` bytes with this sum, never a link.
pub(crate) fn file_ok(path: &Path, sha256: &str, size: u64) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Ok(Some(mut handle)) = crate::storage::plain::open_found(path, name) else {
        return false;
    };
    if !handle
        .metadata()
        .is_ok_and(|found| found.is_file() && found.len() == size)
    {
        return false;
    }
    let mut hasher = Sha256Hasher::new();
    let mut buffer = vec![0u8; 1 << 16];
    let mut read = 0u64;
    loop {
        match handle.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                read += n as u64;
                if read > size {
                    return false;
                }
                hasher.update(&buffer[..n]);
            }
            Err(_) => return false,
        }
    }
    read == size && hex::encode(hasher.finalize()) == sha256
}

/// The names in `dir`, when it is a plain folder (not a link).
pub(crate) fn names(dir: &Path) -> Option<Vec<String>> {
    if !std::fs::symlink_metadata(dir).ok()?.is_dir() {
        return None;
    }
    std::fs::read_dir(dir)
        .ok()?
        .map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect()
}

/// Whether `dir` holds the build exactly: every file with its sum, nothing else.
pub fn verified(dir: &Path, build: &Build) -> bool {
    let mut top: Vec<String> = FILES
        .iter()
        .filter(|f| !f.contains('/'))
        .map(|f| (*f).to_owned())
        .collect();
    top.push("lib".to_owned());
    let mut libs: Vec<String> = FILES
        .iter()
        .filter_map(|f| f.strip_prefix("lib/").map(str::to_owned))
        .collect();
    let same = |found: Option<Vec<String>>, wanted: &mut Vec<String>| {
        found.is_some_and(|mut found| {
            found.sort();
            wanted.sort();
            found == *wanted
        })
    };
    same(names(dir), &mut top)
        && same(names(&dir.join("lib")), &mut libs)
        && build
            .files
            .iter()
            .all(|file| file_ok(&dir.join(&file.path), &file.sha256, file.size))
}

/// An archive's entry name as a listed path: `./lib/x.so` is `lib/x.so`; the folders
/// `./` and `./lib/` are None; anything else is refused.
fn entry_path(raw: &str) -> Result<Option<&'static str>, ()> {
    let name = raw.strip_prefix("./").unwrap_or(raw);
    if name.is_empty() || name == "lib/" || name == "lib" {
        return Ok(None);
    }
    FILES
        .iter()
        .find(|f| **f == name)
        .map(|f| Some(*f))
        .ok_or(())
}

/// Unpacks `archive` into the empty folder `dest`: folders `.` and `lib`, plain files of
/// the build's names only, each once, with its listed size and sum.
pub fn unpack(archive: &Path, dest: &Path, build: &Build) -> Result<(), &'static str> {
    use tar::EntryType;
    let file = std::fs::File::open(archive).map_err(|_| "unreadable")?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file)));
    std::fs::create_dir_all(dest.join("lib")).map_err(|_| "unwritable")?;
    let mut seen: Vec<&str> = Vec::new();
    let mut total = 0u64;
    for entry in tar.entries().map_err(|_| "unreadable")? {
        let mut entry = entry.map_err(|_| "unreadable")?;
        let raw = entry.path_bytes();
        let raw = std::str::from_utf8(&raw).map_err(|_| "a name")?.to_owned();
        let kind = entry.header().entry_type();
        let path = entry_path(&raw).map_err(|_| "an unknown file")?;
        let Some(path) = path else {
            if kind != EntryType::Directory {
                return Err("not a folder");
            }
            continue;
        };
        if kind != EntryType::Regular || seen.contains(&path) {
            return Err("not a plain file");
        }
        seen.push(path);
        let listed = build
            .files
            .iter()
            .find(|f| f.path == path)
            .ok_or("an unlisted file")?;
        total = total.saturating_add(listed.size);
        if entry.size() != listed.size || total > MAX_UNPACKED_BYTES {
            return Err("a size");
        }
        let target = dest.join(path);
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|_| "unwritable")?;
        let mut hasher = Sha256Hasher::new();
        let mut buffer = vec![0u8; 1 << 16];
        let mut written = 0u64;
        loop {
            let n = entry.read(&mut buffer).map_err(|_| "unreadable")?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > listed.size {
                return Err("a size");
            }
            hasher.update(&buffer[..n]);
            std::io::Write::write_all(&mut out, &buffer[..n]).map_err(|_| "unwritable")?;
        }
        if written != listed.size || hex::encode(hasher.finalize()) != listed.sha256 {
            return Err("a sum");
        }
        out.sync_all().map_err(|_| "unwritable")?;
    }
    if seen.len() != FILES.len() {
        return Err("a missing file");
    }
    Ok(())
}

/// The build's folder, checked file by file; downloaded and unpacked first when it is
/// missing or not right. None when it cannot be had: the game then starts without zink.
pub async fn have(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    build: &Build,
    cancel: &CancelToken,
) -> Option<PathBuf> {
    let dir = build_dir(root, build);
    let check = |dir: PathBuf| {
        let build = build.clone();
        async move {
            let checked = dir.clone();
            tokio::task::spawn_blocking(move || verified(&checked, &build))
                .await
                .unwrap_or(false)
                .then_some(dir)
        }
    };
    if let Some(dir) = check(dir.clone()).await {
        return Some(dir);
    }
    let transport = transport?;
    let staging_name = format!(".staging-mesa-{}", Uuid::new_v4());
    let staging = root.runtimes_dir().join(&staging_name);
    let archive_managed = format!("runtimes/{staging_name}/{ARCHIVE}");
    let request = DownloadRequest {
        source: SourcePolicy::PhoneMesa,
        url: SourcePolicy::PhoneMesa.check(&build.url).ok()?,
        path: archive_managed.clone(),
        size: build.size,
        digest: Digest::Sha256(Sha256::parse(&build.sha256).ok()?),
        label: Some(ARCHIVE.to_owned()),
    };
    let executor = Executor::new(transport.clone(), root.clone(), ExecutorConfig::default());
    let job = Uuid::new_v4();
    let run = executor.run(job, vec![request], cancel, &NoProgress);
    let downloaded = matches!(tokio::time::timeout(DOWNLOAD_TIMEOUT, run).await, Ok(Ok(_)));
    if !downloaded {
        let _ = tokio::fs::remove_dir_all(root.download_staging(job)).await;
        let _ = tokio::fs::remove_dir_all(&staging).await;
        return None;
    }
    let (unpack_build, unpack_staging, unpack_dir) = (build.clone(), staging.clone(), dir.clone());
    let placed = tokio::task::spawn_blocking(move || {
        let archive = unpack_staging.join(ARCHIVE);
        let tree = unpack_staging.join("tree");
        let unpacked =
            unpack(&archive, &tree, &unpack_build).is_ok() && verified(&tree, &unpack_build);
        let _ = std::fs::remove_file(&archive);
        if !unpacked {
            return false;
        }
        // A damaged folder of the same build goes first; the others stay until this one
        // is in place, then go: one game at a time on a phone.
        if std::fs::symlink_metadata(&unpack_dir).is_ok() {
            let _ = std::fs::remove_dir_all(&unpack_dir);
            let _ = std::fs::remove_file(&unpack_dir);
        }
        let Some(parent) = unpack_dir.parent() else {
            return false;
        };
        if std::fs::create_dir_all(parent).is_err() || std::fs::rename(&tree, &unpack_dir).is_err()
        {
            return false;
        }
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                if entry.path() != unpack_dir {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        true
    })
    .await
    .unwrap_or(false);
    let _ = tokio::fs::remove_dir_all(&staging).await;
    if !placed {
        return None;
    }
    // Checked again: what the game loads is what was verified.
    check(dir).await
}

#[cfg(test)]
mod tests;
