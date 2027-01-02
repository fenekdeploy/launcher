//! compatibility mode: the game draws through Mesa's OpenGL when the
//! graphics card's driver gives it too old an OpenGL (Minecraft needs 3.2 from 1.17),
//! or none.
//!
//! Two drivers, the fast one first:
//!
//! - [`Driver::Fast`]: Direct3D 12 on Windows (Mesa's d3d12, the card's own DirectX
//!   12), Vulkan on Linux (Zink) when the system has a Vulkan driver.
//! - [`Driver::Software`]: LLVMpipe, drawn by the processor; needs no graphics card.
//!
//! On Windows the files come from our update server only (an exception the owner made, like
//! the skins mod's jars), pinned in `data/compat-mesa.txt`, for the processor of the
//! game's Java: an x64 Java under emulation on an arm64 Windows loads only x64 files.
//! Each file is checked by its SHA-256 before every game. The launcher's own agent
//! (`java/compat-agent`) loads them by their full path before the game starts, so
//! nothing is put into the Java folder. On Linux Mesa comes with the system and only
//! its environment variables are set. macOS (Apple's OpenGL 4.1) and phones (their
//! own OpenGL layer) never take it.
//!
//! Only the player turns it on, with the crash button, the installation's switch or
//! the shared one, or the launcher: its check of a card it knows before an
//! installation's first game ([`card`]), and a game that crashed for want of OpenGL
//! while the player had not turned the mode off themselves; a pack, a code or a server
//! never does. The log gets fixed words
//! only, never a path.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256 as Sha256Hasher};
use uuid::Uuid;

use crate::download::transport::HttpTransport;
use crate::download::{
    CancelToken, Digest, DownloadRequest, Executor, ExecutorConfig, NoProgress,
    resolve_managed_path,
};
use crate::net::SourcePolicy;
use crate::storage::paths::{DataRoot, Sha256, TargetArch};

/// Which of Mesa's drivers draws the game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Driver {
    /// Direct3D 12 on Windows, Zink on Linux.
    #[default]
    Fast,
    /// LLVMpipe: the processor draws.
    Software,
}

impl Driver {
    fn is_fast(&self) -> bool {
        *self == Self::Fast
    }
}

/// Who turned the mode on for an installation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The player: the crash button or the installation's switch.
    #[default]
    Player,
    /// The launcher, before the first game, for a card known to lack OpenGL 3.2
    /// (stage 3); the player can turn it off like their own.
    Check,
}

impl By {
    fn is_player(&self) -> bool {
        *self == Self::Player
    }
}

/// An installation's compatibility mode. Nothing is written while it is off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    /// The driver the next game takes: the fast one until it failed to open the game.
    #[serde(default, skip_serializing_if = "Driver::is_fast")]
    pub driver: Driver,
    #[serde(default, skip_serializing_if = "By::is_player")]
    pub by: By,
    /// The player set the switch themselves, on or off: the check before the first
    /// game never changes it after that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chosen: bool,
}

impl Record {
    pub fn is_off(&self) -> bool {
        *self == Self::default()
    }

    /// Turned on by the player, from the fast driver.
    pub fn turned_on() -> Self {
        Self {
            on: true,
            chosen: true,
            ..Self::default()
        }
    }

    /// Turned off by the player.
    pub fn turned_off() -> Self {
        Self {
            chosen: true,
            ..Self::default()
        }
    }

    /// Turned on by the shared switch in "Shared for installations".
    pub fn shared_on() -> Self {
        Self {
            on: true,
            ..Self::default()
        }
    }

    /// Turned on by the launcher's check before the first game (stage 3).
    pub fn checked() -> Self {
        Self {
            on: true,
            by: By::Check,
            ..Self::default()
        }
    }
}

/// Whether this computer can take the mode at all.
pub const OFFERED: bool =
    cfg!(any(target_os = "windows", target_os = "linux")) && !crate::smooth::PHONE;

/// The pinned files, as the Compat Mesa workflow checked them.
const PINNED: &str = include_str!("../../data/compat-mesa.txt");
/// Where the launcher downloads them: `<BASE><release>/<file>`.
const BASE: &str = "https://upd.lapi.sh/compat-mesa/";
/// Where they are kept under DATA_ROOT: `<MANAGED_DIR>/<release>/<processor>/...`,
/// each driver's OpenGL as `opengl32.dll` in its own folder, since Windows matches a
/// loaded library by its file name.
pub const MANAGED_DIR: &str = "shared/compat-mesa";
/// LLVMpipe for arm64 is about 56 MB.
const MAX_FILE_BYTES: u64 = 96 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// The agent's own words in the game's output (`java/compat-agent`).
pub const AGENT_LOADED: &str = "[launcher-compat] mesa loaded";
pub const AGENT_FAILED: &str = "[launcher-compat] mesa not loaded";
const AGENT_JAR: &[u8] = include_bytes!("../../java/compat-agent/compat-agent.jar");
/// What the agent and the launcher expect of each other (`data/launcher-jars.json`): a
/// signed jar from the update server is used only with this number.
/// 2: the agent also takes `servers=<file>`, the game's closed servers.
/// 4: and `world=<port>`, a hosted world server's gate.
/// 5: and `low`, Java's write check at Low integrity.
/// 6: and `spawn=<radius>,keep-rule`, which an older agent refuses as a wrong radius.
pub const COMPAT_AGENT_INTERFACE: u64 = 6;
/// The classes the launcher names, which a signed jar must hold.
const AGENT_CLASSES: &[&str] = &[
    "to/fenek/compat/Agent.class",
    "to/fenek/compat/ClosedServers.class",
    "to/fenek/compat/WorldGate.class",
    "to/fenek/compat/LowWrites.class",
    // Older signed jars know no `labymod=`, `spawn=`, `ticks=`, `flywheel`,
    // `low-files` and `main-thread`.
    "to/fenek/compat/LabyModGuard.class",
    "to/fenek/compat/SpawnChunks.class",
    "to/fenek/compat/SpawnLand.class",
    "to/fenek/compat/CatchUp.class",
    "to/fenek/compat/FlywheelLevel.class",
    "to/fenek/compat/FlywheelShaders.class",
    "to/fenek/compat/LowFiles.class",
    "to/fenek/compat/MainThread.class",
    // What the agent does with no option of its own.
    "to/fenek/compat/OldClassCache.class",
    "to/fenek/compat/ForgeNames.class",
    "to/fenek/compat/PhosphorSlice.class",
    "to/fenek/compat/MemoryPieces.class",
];

/// The agent in use: the signed one from the update server while it holds and fits
/// this launcher, else the one built in.
fn agent_bytes() -> std::borrow::Cow<'static, [u8]> {
    crate::signed_data::launcher_jars::jar("compat-agent", COMPAT_AGENT_INTERFACE, AGENT_CLASSES)
        .map_or(
            std::borrow::Cow::Borrowed(AGENT_JAR),
            std::borrow::Cow::Owned,
        )
}
/// The licenses of the code in those files, written beside them.
const LICENSES: &str = include_str!("../../data/compat-mesa-licenses.txt");

/// One pinned file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

/// The pinned release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinned {
    pub release: String,
    pub files: Vec<File>,
}

/// The names a release holds: one OpenGL per driver and processor. These static
/// builds need no other file (their Direct3D 12 driver writes DirectX IL's hash itself
/// and never loads Microsoft's `dxil.dll`).
pub const NAMES: &[&str] = &[
    "d3d12-x64-opengl32.dll",
    "llvmpipe-x64-opengl32.dll",
    "d3d12-arm64-opengl32.dll",
    "llvmpipe-arm64-opengl32.dll",
];

fn release_ok(release: &str) -> bool {
    let Some((mesa, ours)) = release.split_once('-') else {
        return false;
    };
    let digits = |p: &str| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = mesa.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| digits(p)) && digits(ours)
}

/// Reads `data/compat-mesa.txt`: every name once, real sums and sizes, or nothing.
pub fn parse(text: &str) -> Option<Pinned> {
    let mut release = None;
    let mut files: Vec<File> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("release ") {
            if release.is_some() || !release_ok(rest) {
                return None;
            }
            release = Some(rest.to_owned());
            continue;
        }
        let mut parts = line.split_ascii_whitespace();
        let (Some(sum), Some(size), Some(name), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let size: u64 = size.parse().ok()?;
        let sum_ok = sum.len() == 64 && sum.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !sum_ok
            || sum.bytes().all(|b| b == b'0')
            || size == 0
            || size > MAX_FILE_BYTES
            || !NAMES.contains(&name)
            || files.iter().any(|f| f.name == name)
        {
            return None;
        }
        files.push(File {
            name: name.to_owned(),
            sha256: sum.to_owned(),
            size,
        });
    }
    (files.len() == NAMES.len()).then_some(Pinned {
        release: release?,
        files,
    })
}

/// The release built into this launcher; `None` until its sums are filled in.
pub fn pinned() -> Option<Pinned> {
    pinned_with_licenses().map(|(pinned, _)| pinned)
}

/// The release in use and its licenses: the signed copy from the update server while
/// it holds and reads, else the one built into this launcher.
pub fn pinned_with_licenses() -> Option<(Pinned, String)> {
    if let Some((pins, licenses)) = crate::signed_data::compat_mesa::texts()
        && let Some(pinned) = parse(&pins)
    {
        return Some((pinned, licenses));
    }
    parse(PINNED).map(|pinned| (pinned, LICENSES.to_owned()))
}

fn processor(arch: TargetArch) -> &'static str {
    match arch {
        TargetArch::X64 => "x64",
        TargetArch::Aarch64 => "arm64",
    }
}

fn driver_word(driver: Driver) -> &'static str {
    match driver {
        Driver::Fast => "d3d12",
        Driver::Software => "llvmpipe",
    }
}

/// A file to have in place: its pin, its address and its place under DATA_ROOT.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Want {
    file: File,
    url: String,
    managed: String,
}

/// The file the agent loads for `driver` on a Java for `arch`.
fn wanted(pinned: &Pinned, arch: TargetArch, driver: Driver) -> Option<Want> {
    let cpu = processor(arch);
    let word = driver_word(driver);
    let name = format!("{word}-{cpu}-opengl32.dll");
    let file = pinned.files.iter().find(|f| f.name == name)?.clone();
    Some(Want {
        url: format!("{BASE}{}/{}", pinned.release, file.name),
        managed: format!("{MANAGED_DIR}/{}/{cpu}/{word}/opengl32.dll", pinned.release),
        file,
    })
}

/// Whether the file at `path` is the pinned one: a plain file, never a link.
fn verified(path: &Path, file: &File) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() != file.size {
        return false;
    }
    let Ok(mut handle) = std::fs::File::open(path) else {
        return false;
    };
    let mut hasher = Sha256Hasher::new();
    let mut buffer = vec![0u8; 1 << 16];
    let mut read = 0u64;
    loop {
        match handle.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                read += n as u64;
                if read > file.size {
                    return false;
                }
                hasher.update(&buffer[..n]);
            }
            Err(_) => return false,
        }
    }
    read == file.size && hex::encode(hasher.finalize()) == file.sha256
}

/// The verified file's path, downloaded first when missing or damaged.
async fn have(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    want: &Want,
    cancel: &CancelToken,
) -> Option<PathBuf> {
    let path = resolve_managed_path(root, &want.managed).ok()?;
    let check = |path: PathBuf| {
        let file = want.file.clone();
        async move {
            let ok_path = path.clone();
            tokio::task::spawn_blocking(move || verified(&ok_path, &file))
                .await
                .unwrap_or(false)
                .then_some(path)
        }
    };
    if let Some(path) = check(path.clone()).await {
        return Some(path);
    }
    let transport = transport?;
    let request = DownloadRequest {
        source: SourcePolicy::SkinsMod,
        url: SourcePolicy::SkinsMod.check(&want.url).ok()?,
        path: want.managed.clone(),
        size: want.file.size,
        digest: Digest::Sha256(Sha256::parse(&want.file.sha256).ok()?),
        label: Some(want.file.name.clone()),
    };
    let executor = Executor::new(transport.clone(), root.clone(), ExecutorConfig::default());
    let job = Uuid::new_v4();
    let run = executor.run(job, vec![request], cancel, &NoProgress);
    if tokio::time::timeout(DOWNLOAD_TIMEOUT, run).await.is_err() {
        let _ = tokio::fs::remove_dir_all(root.download_staging(job)).await;
        return None;
    }
    // Checked again: what the game loads is what was verified.
    check(path).await
}

/// Writes the agent jar into the shared files, named by its content so a game still
/// running with an older one keeps it.
fn agent_jar(root: &DataRoot) -> std::io::Result<PathBuf> {
    let jar = agent_bytes();
    let digest = hex::encode(Sha256Hasher::digest(&*jar));
    let path = root.compat_agent(&digest[..16]);
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
        && std::fs::read(&path).is_ok_and(|bytes| bytes == *jar)
    {
        return Ok(path);
    }
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::remove_file(&path)?;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::storage::atomic::write(&path, &jar)?;
    Ok(path)
}

fn write_licenses(path: &Path, licenses: &str) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        && std::fs::read(path).is_ok_and(|bytes| bytes == licenses.as_bytes())
    {
        return Ok(());
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::remove_file(path)?;
    }
    crate::storage::atomic::write(path, licenses.as_bytes())
}

/// The environment variable the gate reads this start's key from.
pub const WORLD_GATE_KEY: &str = "LAUNCHER_WORLD_KEY";

/// A hosted world server's gate:
/// `-javaagent:<agent>=world=<port>`, which lets into the server on `port` only
/// connections that start with the launcher's mark line. `None` when the agent cannot
/// be written or its path does not fit an option: the world is then not hosted.
pub fn world_gate_option(root: &DataRoot, port: u16) -> Option<String> {
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    Some(format!("-javaagent:{jar}=world={port}"))
}

/// The game's closed servers: `-javaagent:<agent>=servers=<file>`, which points
/// Mojang's list reader in the game at the run's file of our signed list. `None` when
/// the agent cannot be written or a path does not fit an option: the game then reads
/// Mojang's list as it would.
pub fn closed_servers_option(root: &DataRoot, file: &Path) -> Option<String> {
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    let file = file
        .to_str()
        .filter(|f| !f.is_empty() && !f.contains('\0'))?;
    Some(format!("-javaagent:{jar}=servers={file}"))
}

/// Java's write check in a game or server the Windows sandbox runs at Low integrity
/// `-javaagent:<agent>=low`. Java asks Windows about a file without its label, so
/// a Low game is told it may write nothing, and Fabric and Quilt cannot prepare their
/// remapped jar. The agent changes nothing unless the sandbox's Low stage started the
/// game. `None` off Windows, without the sandbox, or when the agent cannot be written
/// or its path does not fit an option.
pub fn low_writes_option(root: &DataRoot, sandbox: crate::sandbox::Record) -> Option<String> {
    if !cfg!(windows) || !sandbox.on {
        return None;
    }
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    Some(format!("-javaagent:{jar}=low"))
}

/// A new world's spawn chunks on a weak phone: `-javaagent:<agent>=spawn=<radius>`,
/// which lowers the default of the game's rule `spawnChunkRadius` or, in a game before the
/// rule, the size fixed in its code (`SpawnChunks.java`, `SpawnLand.java`,
/// `phone_pace::spawn_chunks`). `keep_rule` leaves the rule's default as it is. `None` for
/// a radius other than 0 or 1, or when the agent cannot be written or its path does not
/// fit an option: the game keeps its own.
pub fn spawn_chunks_option(root: &DataRoot, radius: u8, keep_rule: bool) -> Option<String> {
    if radius > 1 {
        return None;
    }
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    let rule = if keep_rule { ",keep-rule" } else { "" };
    Some(format!("-javaagent:{jar}=spawn={radius}{rule}"))
}

/// How long a weak phone catches its world up before a frame:
/// `-javaagent:<agent>=ticks=<ms>` (`CatchUp.java`, `phone_pace::catch_up`); 0 leaves the
/// game as it is. A debug build also has it say what the steps took, for the phone lab.
/// `None` when the agent cannot be written or its path does not fit an option.
pub fn catch_up_option(root: &DataRoot, ms: u16) -> Option<String> {
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    let say = if cfg!(debug_assertions) { ",say" } else { "" };
    Some(format!("-javaagent:{jar}=ticks={ms}{say}"))
}

/// Room for what Create's drawing library writes past its memory (`FlywheelLevel.java`), and
/// with gl4es its way without shaders (`FlywheelShaders.java`):
/// `-javaagent:<agent>=flywheel`. `None` when the agent cannot be
/// written or its path does not fit an option.
pub fn flywheel_option(root: &DataRoot) -> Option<String> {
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    Some(format!("-javaagent:{jar}=flywheel"))
}

/// Low file numbers for the window of a game with mods on Linux:
/// `-javaagent:<agent>=low-files` (`LowFiles.java`). With over a thousand files open, as
/// in a large pack, GLFW up to LWJGL 3.3.1 (Minecraft 1.13 to 1.20.1) ends the game as it
/// opens its window. Only for a game whose libraries hold GLFW. `None` on another system,
/// or when the agent cannot be written or its path does not fit an option.
pub fn low_files_option(
    root: &DataRoot,
    libraries: &[crate::install::plan::PlannedArtifact],
) -> Option<String> {
    let glfw = libraries.iter().any(|library| {
        library
            .provenance
            .as_deref()
            .is_some_and(|name| name.starts_with("org.lwjgl:lwjgl-glfw:"))
    });
    if !cfg!(target_os = "linux") || !glfw {
        return None;
    }
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    Some(format!("-javaagent:{jar}=low-files"))
}

/// An old game's window calls on macOS's main thread:
/// `-javaagent:<agent>=main-thread` (`MainThread.java`). LWJGL 2 (Minecraft before 1.13)
/// ties its OpenGL context to the window from the game's own thread, for which AppKit now
/// and then ends the game as the window opens. `None` on another system or for a newer
/// game, or when the agent cannot be written or its path does not fit an option. `None`
/// too when Java's `arguments` start the game on the main thread itself: the calls are
/// there already, and macOS ends a game that waits there for its own thread.
pub fn main_thread_option<'a>(
    root: &DataRoot,
    libraries: &[crate::install::plan::PlannedArtifact],
    mut arguments: impl Iterator<Item = &'a String>,
) -> Option<String> {
    if !cfg!(target_os = "macos")
        || !crate::launch::phone::lwjgl2(libraries)
        || arguments.any(|argument| argument == "-XstartOnFirstThread")
    {
        return None;
    }
    let jar = agent_jar(root).ok()?;
    let jar = agent_text(&jar)?;
    Some(format!("-javaagent:{jar}=main-thread"))
}

/// LabyMod's guard: `-javaagent:<agent>=labymod=<file>`, which keeps LabyMod to
/// the files the launcher pinned, and the agent jar itself (one of the run's verified
/// jars). `None` when the agent cannot be written or a path does not fit an option:
/// LabyMod then does not start.
pub fn labymod_option(root: &DataRoot, file: &Path) -> Option<(String, PathBuf)> {
    let jar = agent_jar(root).ok()?;
    let text = agent_text(&jar)?.to_owned();
    let file = file
        .to_str()
        .filter(|f| !f.is_empty() && !f.contains('\0'))?;
    Some((format!("-javaagent:{text}=labymod={file}"), jar))
}

/// What one game takes for the mode.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// On Windows `-javaagent:<jar>=<opengl32.dll>` and LWJGL's
    /// `-Dorg.lwjgl.opengl.libname=<opengl32.dll>`, before the player's options.
    pub jvm: Vec<String>,
    /// Set for the game's process only.
    pub env: Vec<(&'static str, String)>,
    /// Fixed words for the log: `compat d3d12`, `compat llvmpipe`, `compat zink`.
    pub words: &'static str,
}

/// A path as the agent's options take it: no `|`, which separates them, and no `=`,
/// which would cut `-javaagent:<jar>=` short in the jar's own path.
fn agent_text(path: &Path) -> Option<&str> {
    path.to_str()
        .filter(|p| !p.contains('|') && !p.contains('='))
}

/// The mode on Windows: the verified files for the game's Java and the agent that
/// loads them. `None` when they cannot be had: the game then starts as it would.
pub async fn prepare_windows(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    arch: TargetArch,
    driver: Driver,
    cancel: &CancelToken,
) -> Option<Prepared> {
    let (pinned, licenses) = pinned_with_licenses()?;
    let gl = have(root, transport, &wanted(&pinned, arch, driver)?, cancel).await?;
    // Beside the files, as their licenses ask; the game starts without it all the same.
    if let Ok(path) = resolve_managed_path(
        root,
        &format!("{MANAGED_DIR}/{}/LICENSES.txt", pinned.release),
    ) {
        let _ = tokio::task::spawn_blocking(move || write_licenses(&path, &licenses)).await;
    }
    let agent_root = root.clone();
    let agent = tokio::task::spawn_blocking(move || agent_jar(&agent_root))
        .await
        .ok()?
        .ok()?;
    let gl_text = agent_text(&gl)?;
    let jvm = vec![
        format!("-javaagent:{}={gl_text}", agent_text(&agent)?),
        format!("-Dorg.lwjgl.opengl.libname={gl_text}"),
    ];
    Some(Prepared {
        jvm,
        env: vec![
            ("GALLIUM_DRIVER", driver_word(driver).to_owned()),
            ("MESA_SHADER_CACHE_DIR", shader_cache(root)?),
        ],
        words: match driver {
            Driver::Fast => "compat d3d12",
            Driver::Software => "compat llvmpipe",
        },
    })
}

/// Mesa's own shader cache, in the launcher's folder rather than the player's.
fn shader_cache(root: &DataRoot) -> Option<String> {
    let path = resolve_managed_path(root, &format!("{MANAGED_DIR}/shader-cache")).ok()?;
    path.to_str().map(str::to_owned)
}

/// Whether the system has a Vulkan driver other than Mesa's own software one, for
/// Zink: its driver files in the usual folders.
pub fn linux_vulkan(folders: &[&Path]) -> bool {
    folders.iter().any(|folder| {
        std::fs::read_dir(folder).is_ok_and(|entries| {
            entries.flatten().take(64).any(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.ends_with(".json") && !name.starts_with("lvp_")
            })
        })
    })
}

pub const LINUX_VULKAN_FOLDERS: &[&str] = &[
    "/usr/share/vulkan/icd.d",
    "/etc/vulkan/icd.d",
    "/usr/local/share/vulkan/icd.d",
];

/// The mode on Linux: the system's Mesa, through Zink when there is a Vulkan driver
/// and the fast driver is asked for, else LLVMpipe.
pub fn prepare_linux(root: &DataRoot, driver: Driver, vulkan: bool) -> Prepared {
    // GLVND would hand the game to NVIDIA's own library otherwise.
    let mut env = vec![("__GLX_VENDOR_LIBRARY_NAME", "mesa".to_owned())];
    let words = if driver == Driver::Fast && vulkan {
        env.push(("MESA_LOADER_DRIVER_OVERRIDE", "zink".to_owned()));
        env.push(("GALLIUM_DRIVER", "zink".to_owned()));
        "compat zink"
    } else {
        env.push(("LIBGL_ALWAYS_SOFTWARE", "1".to_owned()));
        env.push(("GALLIUM_DRIVER", "llvmpipe".to_owned()));
        "compat llvmpipe"
    };
    if let Some(cache) = shader_cache(root) {
        env.push(("MESA_SHADER_CACHE_DIR", cache));
    }
    Prepared {
        jvm: Vec::new(),
        env,
        words,
    }
}

/// Whether a run with the fast driver that ended before the game's window opened
/// should be tried once more with LLVMpipe: only from the fast driver, and only for a
/// failure of the graphics.
pub fn falls_back(record: &Record, graphics_failed: bool) -> bool {
    record.on && record.driver == Driver::Fast && graphics_failed
}

pub mod card;
pub mod driver;

#[cfg(test)]
mod tests;
