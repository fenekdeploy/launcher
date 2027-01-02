//! Unified client-side safety gate for local mod/pack files.
//!
//! All local file entry points (desktop drag-and-drop, Android "Open with" and file
//! picker, legacy jar mods, and pre-launch checks for files dropped manually into
//! `mods/`) route through this module so they apply one consistent set of rules:
//!
//! 1. **Catalog blocklist** (`mods.harmful()`): hard refusal, never copied or launched.
//! 2. **Pure structural archive inspection**: flags embedded executable programs/scripts,
//!    disguised PE/ELF/Mach-O headers under non-native extensions, embedded native
//!    libraries (`.dll`/`.so`/`.dylib`/`.jnilib`), and corrupted nested `.jar`/`.zip`
//!    archives. No platform-specific string lists or AV signatures are embedded in the
//!    client binary.
//! 3. **Unverified external mods**: offers the installation's sandbox before
//!    copying when the file is not in the catalog and the sandbox is off.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::commands::content_drop::ContentDropReport;
use crate::file_dialog::PickedGuard;
use crate::loader::LoaderKind;
use crate::opened::Sniffed;
use crate::storage::paths::{DataRoot, InstanceId};

/// Maximum zip entries inspected per archive, the catalog's scanner's own; an archive with
/// more has entries hidden from the check.
const MAX_ENTRIES: usize = 100_000;
/// Maximum nested `.jar`/`.zip` recursion depth, as deep as the catalog's scanner looks;
/// an archive deeper than that counts as one that could not be read.
const MAX_DEPTH: usize = 3;
/// Maximum uncompressed size of a nested `.jar`/`.zip` inspected in memory (64 MiB, the
/// catalog's scanner's own); a larger one counts as one that could not be read.
const MAX_NESTED_BYTES: u64 = 64 * 1024 * 1024;
/// Unpacked bytes of nested archives one file may cost in all (256 MiB).
const MAX_NESTED_TOTAL: u64 = 256 * 1024 * 1024;
/// Nested archives one file may open in all.
const MAX_NESTED_ARCHIVES: u32 = 512;
/// Header bytes peeked per archive entry to detect disguised executables.
const HEADER_PEEK_BYTES: usize = 512;
/// Maximum findings reported per file to keep the UI concise.
const MAX_FINDINGS: usize = 6;
/// Maximum staged pending batches kept in memory at once.
const MAX_PENDING_BATCHES: usize = 16;
/// Time-to-live for an unanswered pending safety prompt.
const PENDING_TTL: Duration = Duration::from_secs(15 * 60);
/// Maximum file size scanned during pre-launch checks (512 MiB).
const MAX_PRELAUNCH_FILE_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum cached pre-launch scan entries kept in memory.
const MAX_SCAN_CACHE: usize = 2_048;

/// Native shared library extensions (non-Java binary code).
const NATIVE_LIB_EXTS: &[&str] = &["dll", "so", "dylib", "jnilib"];

/// Standalone executable and script extensions (aligned with `pack::PROGRAMS`).
const PROGRAM_EXTS: &[&str] = &[
    "exe", "bat", "cmd", "com", "scr", "msi", "ps1", "psm1", "vbs", "vbe", "wsf", "lnk", "sh",
    "command", "reg", "hta", "cpl", "app",
];

/// Structural finding inside a local `.jar`/`.zip` archive.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SafetyFinding {
    /// Embedded executable or script file (`.exe`, `.ps1`, `.bat`, `.sh`, etc.).
    EmbeddedProgram { entry: String },
    /// Disguised PE/ELF/Mach-O executable header under a non-native extension.
    DisguisedExecutable { entry: String },
    /// Embedded native library (`.dll`, `.so`, `.dylib`, `.jnilib`).
    NativeLibrary { entry: String },
    /// Nested `.jar`/`.zip` that could not be opened as a valid archive.
    UnreadableNested { entry: String },
    /// An archive that reads one way here and another way in other readers
    /// (`mod_meta::archive`): what this check lists may not be all it holds.
    HiddenEntries { entry: String },
}

impl SafetyFinding {
    fn priority(&self) -> u8 {
        match self {
            Self::DisguisedExecutable { .. } | Self::HiddenEntries { .. } => 0,
            Self::EmbeddedProgram { .. } => 1,
            Self::UnreadableNested { .. } => 2,
            Self::NativeLibrary { .. } => 3,
        }
    }

    pub fn is_program_risk(&self) -> bool {
        !matches!(self, Self::NativeLibrary { .. })
    }
}

/// Overall safety verdict for one local file or a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SafetyLevel {
    /// Known clean catalog file, benign pack, or sandbox already active with no structural risks.
    Safe,
    /// External mod not from the catalog (when sandbox is off or unavailable).
    Unverified,
    /// Structural red flags found inside the archive.
    StructuralRisk,
    /// SHA-1 is in `mods.harmful()` (hard refusal; never copied or launched).
    Blocked,
}

/// Safety evaluation summary for a single local file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyFileReport {
    pub name: String,
    pub bytes: u64,
    pub sha1: String,
    pub level: SafetyLevel,
    pub findings: Vec<SafetyFinding>,
    /// True when the catalog recognises this exact SHA-1 as a clean file.
    pub in_catalog: bool,
    /// True when findings include embedded/disguised executables or broken nested archives.
    pub has_program: bool,
}

/// Prompt sent to the unified `ModSafetyDialog` UI before copying or launching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyPrompt {
    /// Staging token used by `mods_safety_confirm`; empty for blocked-only or pre-launch prompts.
    pub token: String,
    pub instance_id: InstanceId,
    pub level: SafetyLevel,
    /// Whether this computer supports enabling the mod sandbox.
    pub sandbox_offered: bool,
    /// Whether this computer supports the offline ("No network") sandbox mode.
    pub offline_sandbox_offered: bool,
    pub files: Vec<SafetyFileReport>,
}

impl SafetyPrompt {
    /// The names of the files the catalog blocks as harmful.
    pub fn blocked_names(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|f| f.level == SafetyLevel::Blocked)
            .map(|f| f.name.clone())
            .collect()
    }

    pub fn new(token: String, instance_id: InstanceId, files: Vec<SafetyFileReport>) -> Self {
        let level = files
            .iter()
            .map(|f| f.level)
            .max()
            .unwrap_or(SafetyLevel::Safe);
        let support = crate::sandbox::support();
        Self {
            token,
            instance_id,
            level,
            sandbox_offered: crate::sandbox::OFFERED && support != crate::sandbox::Support::None,
            offline_sandbox_offered: crate::sandbox::OFFERED
                && support == crate::sandbox::Support::Full,
            files,
        }
    }
}

/// Player's choice in `ModSafetyDialog` for staged local files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SafetyConfirmChoice {
    Cancel,
    EnableSandbox,
    EnableOfflineSandbox,
    AllowAsIs,
}

/// Player's choice in `ModSafetyDialog` when flagged files are detected before launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrelaunchSafetyAction {
    /// Delete the flagged files from `mods/` (or `jar_mods`) and proceed to launch.
    RemoveAndPlay,
    /// Enable offline sandbox on the installation and proceed (never allowed for `Blocked`).
    EnableOfflineSandbox,
    /// Acknowledge the warning for this session and proceed (never allowed for `Blocked`).
    AllowAsIs,
}

/// Result returned by the unified `mods_safety_confirm` command.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SafetyConfirmResult {
    Cancelled,
    ContentDrop { report: ContentDropReport },
    JarMod { view: crate::jar_mods::JarModsView },
    PhoneFile { name: String },
}

/// A single desktop-dropped file staged until the player answers `ModSafetyDialog`.
pub struct StagedDropFile {
    pub path: PathBuf,
    pub name: String,
    pub sniffed: Sniffed,
    pub sha1: String,
}

/// Staged local file operation waiting for player confirmation.
pub enum StagedBatch {
    ContentDrop {
        instance_id: InstanceId,
        instance_loader: Option<LoaderKind>,
        files: Vec<StagedDropFile>,
        partial_report: ContentDropReport,
    },
    JarMod {
        instance_id: InstanceId,
        path: PathBuf,
        _guard: PickedGuard,
        name: String,
        sha1: String,
    },
    /// A mod or pack picked on the phone (`phone_pick_game_file`), for the folder its kind
    /// goes in.
    PhonePick {
        instance_id: InstanceId,
        path: PathBuf,
        _guard: PickedGuard,
        sha1: String,
        sniffed: Sniffed,
    },
}

struct PendingEntry {
    created_at: Instant,
    batch: StagedBatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    size: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
}

#[derive(Debug, Clone)]
struct CachedScan {
    stamp: FileStamp,
    sha1: String,
    sha256: String,
    findings: Vec<SafetyFinding>,
}

/// What the pre-launch scan learned of one file.
pub struct Scanned {
    pub bytes: u64,
    pub sha1: String,
    pub sha256: String,
    pub findings: Vec<SafetyFinding>,
}

/// In-memory staging store and fast pre-launch scan cache owned by `mods::Mods`.
#[derive(Default)]
pub struct SafetyGate {
    pending: Mutex<HashMap<String, PendingEntry>>,
    scan_cache: Mutex<HashMap<PathBuf, CachedScan>>,
    /// A turn per file being scanned, so a second Play waits for the first scan.
    scanning: Mutex<HashMap<PathBuf, std::sync::Arc<Mutex<()>>>>,
    allowed_prelaunch: Mutex<HashSet<(InstanceId, String)>>,
}

impl SafetyGate {
    /// Stores a staged batch and returns its opaque confirmation token.
    pub fn stage(&self, batch: StagedBatch) -> String {
        let token = Uuid::new_v4().to_string();
        let now = Instant::now();
        let mut guard = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.retain(|_, entry| now.duration_since(entry.created_at) < PENDING_TTL);
        while guard.len() >= MAX_PENDING_BATCHES {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, entry)| entry.created_at)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            } else {
                break;
            }
        }
        guard.insert(
            token.clone(),
            PendingEntry {
                created_at: now,
                batch,
            },
        );
        token
    }

    /// Removes and returns a staged batch by token, if still present and unexpired.
    pub fn take(&self, token: &str) -> Option<StagedBatch> {
        let now = Instant::now();
        let mut guard = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.retain(|_, entry| now.duration_since(entry.created_at) < PENDING_TTL);
        guard.remove(token).map(|entry| entry.batch)
    }

    /// Records that the player acknowledged non-blocked pre-launch warnings for these SHA-1s.
    pub fn allow_prelaunch(
        &self,
        instance_id: InstanceId,
        sha1s: impl IntoIterator<Item = String>,
    ) {
        let mut guard = self
            .allowed_prelaunch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for sha1 in sha1s {
            guard.insert((instance_id, sha1));
        }
    }

    /// Returns true if the player already allowed this `(instance_id, sha1)` in this session.
    pub fn is_prelaunch_allowed(&self, instance_id: InstanceId, sha1: &str) -> bool {
        let guard = self
            .allowed_prelaunch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.contains(&(instance_id, sha1.to_owned()))
    }

    /// Reads a file's hashes and findings, using the `(size, mtime)` cache when
    /// valid. A file already being scanned is waited for, not scanned again.
    pub fn cached_scan(&self, path: &Path) -> Option<Scanned> {
        let turn = self
            .scanning
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(path.to_path_buf())
            .or_default()
            .clone();
        let scanned = {
            let _mine = turn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.scan_through_cache(path)
        };
        let mut scanning = self
            .scanning
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // The map's own handle and this one: nobody else waits for the file.
        if std::sync::Arc::strong_count(&turn) == 2 {
            scanning.remove(path);
        }
        scanned
    }

    fn scan_through_cache(&self, path: &Path) -> Option<Scanned> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() || meta.len() > MAX_PRELAUNCH_FILE_BYTES {
            return None;
        }
        let stamp = stamp_of(&meta);
        {
            let guard = self
                .scan_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(cached) = guard.get(path)
                && cached.stamp == stamp
            {
                return Some(Scanned {
                    bytes: meta.len(),
                    sha1: cached.sha1.clone(),
                    sha256: cached.sha256.clone(),
                    findings: cached.findings.clone(),
                });
            }
        }
        let (sha1, _, sha256) = super::pack::hashes_of(path).ok()?;
        let findings = inspect_archive(path);
        {
            let mut guard = self
                .scan_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.len() >= MAX_SCAN_CACHE {
                guard.clear();
            }
            guard.insert(
                path.to_path_buf(),
                CachedScan {
                    stamp,
                    sha1: sha1.clone(),
                    sha256: sha256.clone(),
                    findings: findings.clone(),
                },
            );
        }
        Some(Scanned {
            bytes: meta.len(),
            sha1,
            sha256,
            findings,
        })
    }
}

fn stamp_of(meta: &std::fs::Metadata) -> FileStamp {
    let (mtime_secs, mtime_nanos) = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()))
        .unwrap_or((0, 0));
    FileStamp {
        size: meta.len(),
        mtime_secs,
        mtime_nanos,
    }
}

/// Evaluates a single local file against `harmful`, catalog status, sandbox state, and
/// pure structural archive inspection.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_file(
    path: &Path,
    name: &str,
    bytes: u64,
    sha1: &str,
    is_mod: bool,
    harmful: &HashSet<String>,
    in_catalog: bool,
    sandbox_on: bool,
) -> SafetyFileReport {
    if harmful.contains(sha1) {
        return SafetyFileReport {
            name: name.to_owned(),
            bytes,
            sha1: sha1.to_owned(),
            level: SafetyLevel::Blocked,
            findings: Vec::new(),
            in_catalog,
            has_program: false,
        };
    }

    let findings = if in_catalog {
        Vec::new()
    } else {
        inspect_archive(path)
    };
    let has_program = findings.iter().any(SafetyFinding::is_program_risk);

    let level = if is_mod {
        if !findings.is_empty() {
            SafetyLevel::StructuralRisk
        } else if !in_catalog && (!sandbox_on || !crate::sandbox::OFFERED) {
            SafetyLevel::Unverified
        } else {
            SafetyLevel::Safe
        }
    } else if has_program {
        // Even a resource pack or shader pack hiding executables/scripts is flagged.
        SafetyLevel::StructuralRisk
    } else {
        SafetyLevel::Safe
    };

    SafetyFileReport {
        name: name.to_owned(),
        bytes,
        sha1: sha1.to_owned(),
        level,
        findings,
        in_catalog,
        has_program,
    }
}

/// Files a loader may start as mods, by path under the game folder: archives right in
/// `mods/`, in the folders right inside it (`mods/1.7.10`, which Forge reads) and in
/// `coremods/`. Folders reached through a link are passed over; a link to a file is
/// read as the game reads it.
pub(crate) fn launch_mod_files(game: &Path) -> Vec<(String, PathBuf)> {
    const MAX_FILES: usize = 5000;
    let loadable = |name: &str| {
        let name = name.to_ascii_lowercase();
        name.ends_with(".jar") || name.ends_with(".zip") || name.ends_with(".litemod")
    };
    let mut found = Vec::new();
    let mut folders = vec![("mods".to_owned(), true), ("coremods".to_owned(), false)];
    while let Some((folder, deeper)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(game.join(&folder)) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if found.len() >= MAX_FILES {
                break;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                if deeper {
                    folders.push((format!("{folder}/{name}"), false));
                }
            } else if loadable(&name) && path.is_file() {
                found.push((format!("{folder}/{name}"), path));
            }
        }
    }
    found.sort();
    found
}

/// Inspects an installation's `mods/` folder and legacy `jar_mods` right before launch.
///
/// Catches files that were copied manually into `mods/` bypassing the launcher UI, as well
/// as any installed mod whose SHA-1 was later added to `mods.harmful()`. Catalog-locked
/// files without harmful hits are skipped instantly; repeat scans use the `(size, mtime)`
/// cache so normal launches stay fast.
pub fn inspect_installation_before_launch(
    gate: &SafetyGate,
    root: &DataRoot,
    instance_id: InstanceId,
    jar_mods: &[crate::jar_mods::OwnJarMod],
    harmful: &HashSet<String>,
) -> Option<SafetyPrompt> {
    let lock = super::content::load_lock(root, instance_id);
    // Map active locked paths (`mods/foo.jar`) to the SHA-256 the catalog gave them when
    // not held: a file of the same name but other bytes is scanned like any other.
    let locked_mods: HashMap<&str, &str> = lock
        .items
        .iter()
        .filter(|item| item.held_code.is_none() && item.path.starts_with("mods/"))
        .map(|item| (item.path.as_str(), item.sha256.as_str()))
        .collect();

    // What the installation's modpack put there: its files came from the catalog by hash,
    // like the locked ones; its overrides only from the pack's archive, so a native
    // library in them is the pack's own and a program is still asked about.
    let of_pack = |entries: fn(&super::pack::PackLock) -> &Vec<super::pack::PackEntry>| {
        lock.pack
            .iter()
            .flat_map(entries)
            .filter(|entry| entry.path.starts_with("mods/"))
            .map(|entry| (entry.path.as_str(), entry.sha256.as_str()))
            .collect::<HashMap<&str, &str>>()
    };
    let pack_files = of_pack(|pack| &pack.files);
    let pack_overrides = of_pack(|pack| &pack.overrides);

    let mut flagged: Vec<SafetyFileReport> = Vec::new();
    {
        for (rel, path) in launch_mod_files(&root.game_dir(instance_id)) {
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            // A plain archive is held to the harmful list only: mods keep data in them.
            let code = !rel.to_ascii_lowercase().ends_with(".zip");
            let Some(Scanned {
                bytes,
                sha1,
                sha256,
                findings,
            }) = gate.cached_scan(&path)
            else {
                continue;
            };
            let same_in = |known: &HashMap<&str, &str>| {
                known
                    .get(rel.as_str())
                    .is_some_and(|expected| expected.eq_ignore_ascii_case(&sha256))
            };
            // A held file is still being checked, wherever else it is named.
            let held = lock
                .items
                .iter()
                .any(|item| item.held_code.is_some() && item.path == rel);
            let locked_same = same_in(&locked_mods) || (!held && same_in(&pack_files));
            if harmful.contains(&sha1) {
                flagged.push(SafetyFileReport {
                    name: crate::file_dialog::clean_name(file_name),
                    bytes,
                    sha1,
                    level: SafetyLevel::Blocked,
                    findings: Vec::new(),
                    in_catalog: locked_same,
                    has_program: false,
                });
                continue;
            }
            if locked_same || findings.is_empty() || !code {
                continue;
            }
            // Only flag strong structural risks before launch (embedded/disguised executables,
            // unreadable nested jars, or native libraries inside untracked manual jars).
            if gate.is_prelaunch_allowed(instance_id, &sha1) {
                continue;
            }
            let has_program = findings.iter().any(SafetyFinding::is_program_risk);
            if !has_program && !held && same_in(&pack_overrides) {
                continue;
            }
            flagged.push(SafetyFileReport {
                name: crate::file_dialog::clean_name(file_name),
                bytes,
                sha1,
                level: SafetyLevel::StructuralRisk,
                findings,
                in_catalog: false,
                has_program,
            });
        }
    }

    // Also inspect legacy jar mods against `harmful` and structural risks.
    for own in jar_mods {
        let sha1_str = own.sha1.as_str();
        if harmful.contains(sha1_str) {
            flagged.push(SafetyFileReport {
                name: own.name.clone(),
                bytes: own.size,
                sha1: sha1_str.to_owned(),
                level: SafetyLevel::Blocked,
                findings: Vec::new(),
                in_catalog: false,
                has_program: false,
            });
            continue;
        }
        let path = crate::jar_mods::file_path(root, instance_id, &own.sha1);
        if let Some(Scanned {
            bytes,
            sha1,
            findings,
            ..
        }) = gate.cached_scan(&path)
            && !findings.is_empty()
            && !gate.is_prelaunch_allowed(instance_id, &sha1)
        {
            let has_program = findings.iter().any(SafetyFinding::is_program_risk);
            flagged.push(SafetyFileReport {
                name: own.name.clone(),
                bytes,
                sha1,
                level: SafetyLevel::StructuralRisk,
                findings,
                in_catalog: false,
                has_program,
            });
        }
    }

    if flagged.is_empty() {
        return None;
    }

    // Sort most severe first (`Blocked` before `StructuralRisk`), then by name.
    flagged.sort_by(|a, b| b.level.cmp(&a.level).then_with(|| a.name.cmp(&b.name)));
    Some(SafetyPrompt::new(String::new(), instance_id, flagged))
}

/// Removes flagged `.jar` files from `game_dir/mods/` and/or legacy `jar_mods` by SHA-1.
/// Never touches paths outside `mods/` and verifies SHA-1 before removing from `mods/`.
/// Whether a file of `sha1s` is still where a loader reads mods, read the way the
/// game reads it, through links too.
pub fn flagged_left(root: &DataRoot, instance_id: InstanceId, sha1s: &HashSet<String>) -> bool {
    launch_mod_files(&root.game_dir(instance_id))
        .iter()
        .any(|(_, path)| {
            super::pack::hashes_of(path).is_ok_and(|(sha1, _, _)| sha1s.contains(&sha1))
        })
}

pub fn remove_flagged_files(
    root: &DataRoot,
    instance_id: InstanceId,
    sha1s: &HashSet<String>,
) -> Vec<String> {
    let mut removed = Vec::new();
    let game_dir = root.game_dir(instance_id);
    for (rel, path) in launch_mod_files(&game_dir) {
        // A folder that is a link leads outside the installation: nothing there is
        // deleted. A link to a flagged file loses the link alone.
        if !crate::sandbox::plain_way(&game_dir, Path::new(&rel)) {
            continue;
        }
        let Ok((sha1, _, _)) = super::pack::hashes_of(&path) else {
            continue;
        };
        if sha1s.contains(&sha1) && std::fs::remove_file(&path).is_ok() {
            removed.push(sha1);
        }
    }
    removed
}

/// Inspects a `.jar`/`.zip` archive on disk for structural red flags.
/// Returns an empty list for non-zip files or clean archives.
pub fn inspect_archive(path: &Path) -> Vec<SafetyFinding> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    let mut seen = HashSet::new();
    let mut file = std::io::BufReader::new(file);
    let mut unpack = mod_meta::archive::UnpackBudget::default();
    let read_one_way = mod_meta::archive::open_checked(&mut file, &mut unpack).is_ok();
    if file.rewind().is_err() {
        return Vec::new();
    }
    let mut first = [0u8; HEADER_PEEK_BYTES];
    let Ok(read) = read_prefix(&mut file, &mut first) else {
        return Vec::new();
    };
    // A zip that reads another way elsewhere, or that only another reader opens: one that
    // goes from the first byte needs no end records, and ones that cannot be followed are
    // some too.
    let hidden = !read_one_way
        && (mod_meta::archive::reads_from_first(&first[..read])
            || !mod_meta::archive::ends(&mut file).is_ok_and(|ends| ends.is_empty()));
    if file.rewind().is_err() {
        return findings;
    }
    let mut budget = NestedBudget {
        bytes: MAX_NESTED_TOTAL,
        archives: MAX_NESTED_ARCHIVES,
        unpack,
    };
    let whole = inspect_zip_reader(file, 0, "", &mut findings, &mut seen, &mut budget);
    if hidden || !whole {
        let entry = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        push_finding(
            &mut findings,
            &mut seen,
            SafetyFinding::HiddenEntries { entry },
        );
    }
    findings.sort_by_key(SafetyFinding::priority);
    findings.truncate(MAX_FINDINGS);
    findings
}

/// What is left for the nested archives of one file: past it, a nested
/// archive is not opened and counts as one that could not be read.
struct NestedBudget {
    bytes: u64,
    archives: u32,
    /// What the checks may still unpack.
    unpack: mod_meta::archive::UnpackBudget,
}

/// Looks through an archive; whether it was all of it (true for what opens as none).
fn inspect_zip_reader<R: Read + Seek>(
    mut reader: R,
    depth: usize,
    prefix: &str,
    findings: &mut Vec<SafetyFinding>,
    seen: &mut HashSet<SafetyFinding>,
    budget: &mut NestedBudget,
) -> bool {
    let Ok(length) = reader.seek(SeekFrom::End(0)) else {
        return false;
    };
    // One whose directory reads several ways is not looked through: whoever opened it for the
    // check was refused, and says so.
    let Ok(mut archive) = mod_meta::archive::open(reader) else {
        return true;
    };
    let listed = mod_meta::nested::listed_jars(&mut archive);
    // Bytes of the archive its entries take.
    let mut taken = 0u64;
    let count = archive.len().min(MAX_ENTRIES);
    let mut whole = archive.len() <= MAX_ENTRIES && !listed.unread;

    for idx in 0..count {
        // One that does not open, read or tell its name may do so elsewhere.
        let Ok(mut entry) = archive.by_index(idx) else {
            whole = false;
            continue;
        };
        // More than there are: entries lie over each other, and each would be read anew.
        taken = taken.saturating_add(entry.compressed_size());
        if taken > length {
            return false;
        }
        if mod_meta::is_folder(&entry) {
            continue;
        }
        let Ok(raw_name) = entry
            .name()
            .map(|name| mod_meta::entry_name(&name).to_owned())
        else {
            whole = false;
            continue;
        };
        let display = display_entry(prefix, &raw_name);
        let ext = extension_lower(&raw_name);
        let named_archive = matches!(ext.as_deref(), Some("jar" | "zip"));
        // A loader opens such a file whatever it is called or begins with.
        let listed_here = !named_archive
            && listed
                .names
                .contains(&mod_meta::nested::jar_path(&raw_name));

        // A program or a library by its name: said so already, whatever it begins with.
        let mut told = false;
        if let Some(ext) = ext.as_deref() {
            if NATIVE_LIB_EXTS.contains(&ext) {
                push_finding(
                    findings,
                    seen,
                    SafetyFinding::NativeLibrary {
                        entry: display.clone(),
                    },
                );
                told = true;
            }
            if PROGRAM_EXTS.contains(&ext) {
                push_finding(
                    findings,
                    seen,
                    SafetyFinding::EmbeddedProgram {
                        entry: display.clone(),
                    },
                );
                told = true;
            }
        }

        // Whatever its name, a class's too: a program is told by its first bytes.
        let mut head = [0u8; HEADER_PEEK_BYTES];
        let Ok(n) = read_prefix(&mut entry, &mut head) else {
            if named_archive || listed_here {
                push_finding(
                    findings,
                    seen,
                    SafetyFinding::UnreadableNested { entry: display },
                );
            } else {
                whole = false;
            }
            continue;
        };
        if !told && is_executable_magic(&head[..n]) {
            push_finding(
                findings,
                seen,
                SafetyFinding::DisguisedExecutable {
                    entry: display.clone(),
                },
            );
        }
        // An archive under another name is one all the same.
        let nested = named_archive || mod_meta::archive::reads_from_first(&head[..n]);
        if !nested && !listed_here {
            continue;
        }
        let size = entry.size();
        let mut data = Cursor::new(&head[..n]).chain(entry);
        let deeper = depth < MAX_DEPTH && budget.archives > 0;
        let bytes = if nested && !deeper {
            None
        } else {
            read_nested(&mut data, size, budget)
        };
        let whole = match bytes {
            // Named in a list but no archive, such as the mod's picture.
            Some(bytes) if !nested && !mod_meta::archive::zip_like(&bytes) => true,
            Some(bytes) => {
                budget.archives = budget.archives.saturating_sub(1);
                deeper
                    && mod_meta::archive::open_checked(Cursor::new(&bytes), &mut budget.unpack)
                        .is_ok()
                    && inspect_zip_reader(
                        Cursor::new(bytes),
                        depth + 1,
                        &display,
                        findings,
                        seen,
                        budget,
                    )
            }
            None => false,
        };
        // Whatever kept it from being read, what it holds is not known.
        if !whole {
            push_finding(
                findings,
                seen,
                SafetyFinding::UnreadableNested { entry: display },
            );
        }
    }
    whole
}

/// A nested file's bytes; `None` when it is too large, costs more than the file has left or
/// does not read to its end. The size it states is not trusted.
fn read_nested<R: Read>(entry: &mut R, size: u64, budget: &mut NestedBudget) -> Option<Vec<u8>> {
    let cap = MAX_NESTED_BYTES.min(budget.bytes);
    if size > cap {
        return None;
    }
    let mut bytes = Vec::new();
    let read = entry.take(cap + 1).read_to_end(&mut bytes).is_ok();
    budget.bytes = budget.bytes.saturating_sub(bytes.len() as u64);
    (read && bytes.len() as u64 <= cap).then_some(bytes)
}

fn read_prefix<R: Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match reader.read(&mut buf[total..])? {
            0 => break,
            n => total += n,
        }
    }
    Ok(total)
}

fn push_finding(
    findings: &mut Vec<SafetyFinding>,
    seen: &mut HashSet<SafetyFinding>,
    finding: SafetyFinding,
) {
    if seen.insert(finding.clone()) {
        findings.push(finding);
    }
}

/// Checks whether a header buffer starts with a valid PE, ELF, or Mach-O executable magic.
fn is_executable_magic(head: &[u8]) -> bool {
    if head.len() < 4 {
        return false;
    }
    // ELF executable / shared object
    if head.starts_with(b"\x7fELF") {
        return true;
    }
    // Mach-O 32/64-bit little/big endian
    let magic = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    if matches!(magic, 0xFEED_FACE | 0xFEED_FACF | 0xCEFA_EDFE | 0xCFFA_EDFE) {
        return true;
    }
    // A universal Mach-O: a class file's magic, then its number of architectures, which no
    // class's version number is this small; in either byte order.
    if let Some(&[a, b, c, d]) = head.get(4..8) {
        let count = match magic {
            0xCAFE_BABE | 0xCAFE_BABF => u32::from_be_bytes([a, b, c, d]),
            0xBEBA_FECA | 0xBFBA_FECA => u32::from_le_bytes([a, b, c, d]),
            _ => 0,
        };
        if (1..=44).contains(&count) {
            return true;
        }
    }
    // Windows PE: `MZ` + valid `e_lfanew` pointing to `PE\0\0`
    if head.starts_with(b"MZ") && head.len() >= 64 {
        let pe_off = u32::from_le_bytes([head[60], head[61], head[62], head[63]]) as usize;
        if pe_off >= 64 && pe_off + 4 <= head.len() && &head[pe_off..pe_off + 4] == b"PE\0\0" {
            return true;
        }
    }
    false
}

fn extension_lower(name: &str) -> Option<String> {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (_, ext) = leaf.rsplit_once('.')?;
    if ext.is_empty() || ext.len() > 16 {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

fn display_entry(prefix: &str, raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).take(120).collect();
    if prefix.is_empty() {
        cleaned
    } else {
        format!("{prefix}!/{cleaned}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn nested_archives_past_the_files_budget_are_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let inner = std::fs::read(write_zip(dir.path(), "inner.jar", &[("a.txt", b"a")])).unwrap();
        let names: Vec<String> = (0..MAX_NESTED_ARCHIVES + 3)
            .map(|i| format!("META-INF/jars/n{i}.jar"))
            .collect();
        let entries: Vec<(&str, &[u8])> = names
            .iter()
            .map(|n| (n.as_str(), inner.as_slice()))
            .collect();
        let jar = write_zip(dir.path(), "many.jar", &entries);
        let findings = inspect_archive(&jar);
        assert!(
            findings
                .iter()
                .any(|f| matches!(f, SafetyFinding::UnreadableNested { .. })),
            "{findings:?}"
        );
        // Within the budget the same nested jars are read and clean.
        let few = write_zip(dir.path(), "few.jar", &entries[..8]);
        assert!(inspect_archive(&few).is_empty());
    }

    #[test]
    fn nested_archives_share_what_a_file_may_unpack_to() {
        let dir = tempfile::tempdir().unwrap();
        let zeros = vec![0u8; 256 << 20];
        let inner = std::fs::read(write_zip(dir.path(), "inner.jar", &[("a", &zeros)])).unwrap();
        let names: Vec<String> = (0..6).map(|i| format!("n{i}.jar")).collect();
        let entries: Vec<(&str, &[u8])> = names
            .iter()
            .map(|n| (n.as_str(), inner.as_slice()))
            .collect();
        // Each is within the bounds, all of them are not.
        assert!(inspect_archive(&write_zip(dir.path(), "few.jar", &entries[..2])).is_empty());
        let findings = inspect_archive(&write_zip(dir.path(), "many.jar", &entries));
        assert!(
            matches!(
                findings.last(),
                Some(SafetyFinding::UnreadableNested { entry }) if entry == "n5.jar"
            ),
            "{findings:?}"
        );
    }

    /// Reads a whole zip made here back, for nesting.
    fn nest(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> Vec<u8> {
        std::fs::read(write_zip(dir, name, entries)).unwrap()
    }

    #[test]
    fn an_archive_under_another_name_is_looked_into() {
        let dir = tempfile::tempdir().unwrap();
        let forge = "META-INF/jarjar/metadata.json";
        let list = |path: &str| format!(r#"{{"jars":[{{"path":"{path}"}}]}}"#);
        let inner = nest(dir.path(), "i.jar", &[("tool.exe", &minimal_pe())]);
        let behind = [&b"\xCA\xFE\xBA\xBE\0\0\0\x34 and more"[..], &inner].concat();
        let found = |entries: &[(&str, &[u8])]| {
            inspect_archive(&write_zip(dir.path(), "outer.jar", entries))
        };
        let program = |entry: &str| SafetyFinding::EmbeddedProgram {
            entry: format!("{entry}!/tool.exe"),
        };
        // By its first bytes, or by a loader's list whatever it begins with.
        assert_eq!(found(&[("a/lib.dat", &inner)]), [program("a/lib.dat")]);
        assert!(found(&[("a/lib.dat", &behind)]).is_empty());
        for name in ["a/lib.dat", "a/Helper.class", "a/lib"] {
            let entries = [(forge, list(name).into_bytes()), (name, behind.clone())];
            let entries = entries.each_ref().map(|(n, b)| (*n, b.as_slice()));
            assert_eq!(found(&entries), [program(name)]);
        }
        let listed = list("a/lib.dat");
        let newer = "META-INF/versions/9/a/lib.dat";
        assert_eq!(
            found(&[(forge, listed.as_bytes()), (newer, &behind)]),
            [program(newer)]
        );
        let named = list("a/x.dll");
        let library = SafetyFinding::NativeLibrary {
            entry: "a/x.dll".to_owned(),
        };
        let both = [program("a/x.dll"), library.clone()];
        assert_eq!(
            found(&[(forge, named.as_bytes()), ("a/x.dll", &behind)]),
            both
        );
        // A library's name hides no archive, and a library is no disguised program.
        assert_eq!(found(&[("a/x.dll", &inner)]), both);
        let real = minimal_pe();
        for entries in [
            &[("a/x.dll", &real[..])][..],
            &[(forge, named.as_bytes()), ("a/x.dll", &real)],
        ] {
            assert_eq!(found(entries), vec![library.clone()]);
        }
        // A list that a loader may read another way.
        let odd = list("b/../a/lib.dat");
        let findings = found(&[(forge, odd.as_bytes()), ("a/lib.dat", &behind)]);
        assert!(findings.contains(&SafetyFinding::HiddenEntries {
            entry: "outer.jar".to_owned()
        }));
        // A mod's picture is one, as deep as mods lie.
        let icon: [(&str, &[u8]); 2] = [
            ("fabric.mod.json", br#"{"icon":"a/icon.png"}"#),
            ("a/icon.png", b"\x89PNG\r\n\x1a\n"),
        ];
        let mut bytes = nest(dir.path(), "n.jar", &icon);
        for _ in 0..MAX_DEPTH {
            bytes = nest(dir.path(), "n.jar", &[("n.jar", &bytes)]);
        }
        let deep = dir.path().join("deep.jar");
        std::fs::write(&deep, bytes).unwrap();
        assert!(inspect_archive(&deep).is_empty());
    }

    #[test]
    fn a_nested_archive_that_is_not_read_is_a_finding() {
        let dir = tempfile::tempdir().unwrap();
        let unreadable = |jar: &Path, entry: &str| {
            assert_eq!(
                inspect_archive(jar),
                vec![SafetyFinding::UnreadableNested {
                    entry: entry.to_owned()
                }]
            );
        };
        // Too large.
        let large = vec![0u8; usize::try_from(MAX_NESTED_BYTES).unwrap() + 1];
        let jar = write_zip(dir.path(), "large.jar", &[("META-INF/jars/a.jar", &large)]);
        unreadable(&jar, "META-INF/jars/a.jar");
        // Larger than it says: the reader stops at the size written in the directory or
        // fails the sum, and either way it is no archive read whole.
        let mut bytes = std::fs::read(&jar).unwrap();
        let central = bytes.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        bytes[central + 24..central + 28].copy_from_slice(&100u32.to_le_bytes());
        std::fs::write(&jar, &bytes).unwrap();
        assert_eq!(
            inspect_archive(&jar),
            vec![
                SafetyFinding::HiddenEntries {
                    entry: "large.jar".to_owned()
                },
                SafetyFinding::UnreadableNested {
                    entry: "META-INF/jars/a.jar".to_owned()
                }
            ]
        );
        // Its sum does not match.
        let inner = nest(dir.path(), "i.jar", &[("a.txt", b"a")]);
        let jar = write_zip(dir.path(), "sum.jar", &[("a.jar", &inner)]);
        let mut bytes = std::fs::read(&jar).unwrap();
        let central = bytes.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        bytes[central + 16] ^= 0xff;
        std::fs::write(&jar, &bytes).unwrap();
        unreadable(&jar, "a.jar");
        // Three levels down is looked into, a fourth is not.
        let mut bytes = nest(dir.path(), "n.jar", &[("tool.exe", &minimal_pe())]);
        for _ in 0..MAX_DEPTH - 1 {
            bytes = nest(dir.path(), "n.jar", &[("n.jar", &bytes)]);
        }
        let jar = write_zip(dir.path(), "deep.jar", &[("n.jar", &bytes)]);
        assert_eq!(
            inspect_archive(&jar),
            vec![SafetyFinding::EmbeddedProgram {
                entry: "n.jar!/n.jar!/n.jar!/tool.exe".to_owned()
            }]
        );
        bytes = nest(dir.path(), "n.jar", &[("n.jar", &bytes)]);
        let jar = write_zip(dir.path(), "deeper.jar", &[("n.jar", &bytes)]);
        unreadable(&jar, "n.jar!/n.jar!/n.jar!/n.jar");
    }

    #[test]
    fn a_universal_mac_program_is_told_from_a_class() {
        assert!(is_executable_magic(
            b"\xca\xfe\xba\xbe\0\0\0\x02\x01\0\0\x07"
        ));
        assert!(is_executable_magic(
            b"\xca\xfe\xba\xbf\0\0\0\x01\x01\0\0\x07"
        ));
        assert!(is_executable_magic(
            b"\xbe\xba\xfe\xca\x02\0\0\0\x07\0\0\x01"
        ));
        assert!(is_executable_magic(
            b"\xbf\xba\xfe\xca\x01\0\0\0\x07\0\0\x01"
        ));
        // Java 1.1, Java 8 and a preview class.
        assert!(!is_executable_magic(b"\xca\xfe\xba\xbe\0\x03\0\x2d\0\x10"));
        assert!(!is_executable_magic(b"\xca\xfe\xba\xbe\0\0\0\x34\0\x10"));
        assert!(!is_executable_magic(
            b"\xca\xfe\xba\xbe\xff\xff\0\x45\0\x10"
        ));
        assert!(!is_executable_magic(b"\xca\xfe\xba\xbe"));
    }

    fn write_zip(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = dir.join(name);
        let mut file = File::create(&path).unwrap();
        let mut writer = zip::ZipWriter::new(&mut file);
        for (entry, bytes) in entries {
            writer
                .start_file(*entry, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
        path
    }

    fn minimal_pe() -> Vec<u8> {
        let mut pe = vec![0u8; 128];
        pe[0] = b'M';
        pe[1] = b'Z';
        // e_lfanew = 0x40 (64)
        pe[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe
    }

    #[test]
    fn clean_mod_evaluation_respects_catalog_harmful_and_sandbox() {
        let dir = tempfile::tempdir().unwrap();
        let jar = write_zip(dir.path(), "clean.jar", &[("fabric.mod.json", b"{}")]);
        let (sha1, _, _) = super::super::pack::hashes_of(&jar).unwrap();
        let empty = HashSet::new();

        // Known in catalog -> Safe even with sandbox off.
        let known = evaluate_file(&jar, "clean.jar", 100, &sha1, true, &empty, true, false);
        assert_eq!(known.level, SafetyLevel::Safe);
        assert!(known.findings.is_empty());

        // External local mod with sandbox off -> Unverified.
        let unverified = evaluate_file(&jar, "clean.jar", 100, &sha1, true, &empty, false, false);
        assert_eq!(unverified.level, SafetyLevel::Unverified);

        // External local mod with sandbox on (desktop) -> Safe.
        let sandboxed = evaluate_file(&jar, "clean.jar", 100, &sha1, true, &empty, false, true);
        if crate::sandbox::OFFERED {
            assert_eq!(sandboxed.level, SafetyLevel::Safe);
        }

        // Known harmful SHA-1 -> always Blocked, even if in_catalog or sandbox_on.
        let harmful: HashSet<String> = [sha1.clone()].into_iter().collect();
        let blocked = evaluate_file(&jar, "clean.jar", 100, &sha1, true, &harmful, true, true);
        assert_eq!(blocked.level, SafetyLevel::Blocked);
    }

    #[test]
    fn structural_inspection_detects_programs_disguised_binaries_natives_and_broken_nested() {
        let dir = tempfile::tempdir().unwrap();
        let jar = write_zip(
            dir.path(),
            "risky.jar",
            &[
                ("fabric.mod.json", b"{}"),
                ("assets/icon.png", &minimal_pe()),
                ("net/example/Tool.class", &minimal_pe()),
                ("META-INF/setup.ps1", b"echo test"),
                ("natives/helper.dll", b"not-even-pe"),
                ("META-INF/jars/broken.jar", b"not a zip at all"),
                // Random binary starting with MZ but no PE signature must not trigger.
                ("assets/raw.bin", b"MZ\x00\x01random-data-only"),
                // Standard Java class magic (0xCAFEBABE) must not trigger.
                (
                    "net/example/Main.class",
                    b"\xca\xfe\xba\xbe\x00\x00\x00\x3d",
                ),
            ],
        );
        let findings = inspect_archive(&jar);
        assert!(findings.contains(&SafetyFinding::DisguisedExecutable {
            entry: "assets/icon.png".to_owned()
        }));
        assert!(findings.contains(&SafetyFinding::DisguisedExecutable {
            entry: "net/example/Tool.class".to_owned()
        }));
        assert!(findings.contains(&SafetyFinding::EmbeddedProgram {
            entry: "META-INF/setup.ps1".to_owned()
        }));
        assert!(findings.contains(&SafetyFinding::NativeLibrary {
            entry: "natives/helper.dll".to_owned()
        }));
        assert!(findings.contains(&SafetyFinding::UnreadableNested {
            entry: "META-INF/jars/broken.jar".to_owned()
        }));
        assert_eq!(findings.len(), 5, "{findings:?}");

        let (sha1, _, _) = super::super::pack::hashes_of(&jar).unwrap();
        let empty = HashSet::new();
        let report = evaluate_file(&jar, "risky.jar", 500, &sha1, true, &empty, false, true);
        assert_eq!(report.level, SafetyLevel::StructuralRisk);
        assert!(report.has_program);
    }

    #[test]
    fn a_jar_read_two_ways_is_a_finding() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_zip(
            dir.path(),
            "two.jar",
            &[("fabric.mod.json", b"{}"), ("a/Hello.class", b"\xca\xfe")],
        );
        assert!(inspect_archive(&path).is_empty());
        let mut bytes = std::fs::read(&path).unwrap();
        let end = bytes.len() - 22;
        bytes[end + 8..end + 12].copy_from_slice(&[1, 0, 1, 0]);
        std::fs::write(&path, &bytes).unwrap();
        let findings = inspect_archive(&path);
        assert_eq!(
            findings,
            vec![SafetyFinding::HiddenEntries {
                entry: "two.jar".to_owned()
            }]
        );
        assert!(findings[0].is_program_risk());
        // One no reader here opens at all; what is no archive is none.
        bytes[end + 12..end + 20].fill(0xf0);
        assert!(zip::ZipArchive::new(Cursor::new(&bytes)).is_err());
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(inspect_archive(&path), findings);
        // Its end record leads nowhere.
        let mut far = bytes[..end].to_vec();
        far.extend(b"PK\x06\x07\0\0\0\0");
        far.extend(u64::MAX.to_le_bytes());
        far.extend(1u32.to_le_bytes());
        far.extend(&bytes[end..]);
        std::fs::write(&path, &far).unwrap();
        assert!(mod_meta::archive::ends(&mut File::open(&path).unwrap()).is_err());
        assert_eq!(inspect_archive(&path), findings);
        // With no end record at all, a reader from the first byte still opens it.
        std::fs::write(&path, &bytes[..end]).unwrap();
        assert_eq!(inspect_archive(&path), findings);
        std::fs::write(&path, &bytes[1..end]).unwrap();
        assert!(inspect_archive(&path).is_empty());
    }

    #[test]
    fn entries_over_the_same_bytes_are_not_all_read() {
        let dir = tempfile::tempdir().unwrap();
        let data = vec![b'a'; 200_000];
        let path = write_zip(dir.path(), "over.jar", &[("a0000", &data)]);
        let bytes = std::fs::read(&path).unwrap();
        let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        let end = bytes.len() - 22;
        let mut out = bytes[..begin].to_vec();
        let count = 5000u16;
        let mut directory = Vec::new();
        for n in 0..count {
            let mut row = bytes[begin..end].to_vec();
            row[46..51].copy_from_slice(format!("a{n:04}").as_bytes());
            directory.extend(row);
        }
        out.extend(&directory);
        let mut record = bytes[end..].to_vec();
        record[8..10].copy_from_slice(&count.to_le_bytes());
        record[10..12].copy_from_slice(&count.to_le_bytes());
        record[12..16].copy_from_slice(&(directory.len() as u32).to_le_bytes());
        out.extend(record);
        std::fs::write(&path, out).unwrap();
        let started = std::time::Instant::now();
        assert_eq!(
            inspect_archive(&path),
            vec![SafetyFinding::HiddenEntries {
                entry: "over.jar".to_owned()
            }]
        );
        assert!(started.elapsed().as_secs() < 20);
    }

    #[test]
    fn an_archive_with_more_entries_than_are_read_is_a_finding() {
        let dir = tempfile::tempdir().unwrap();
        let archive = |name: &str, count: usize| {
            let path = dir.path().join(name);
            let mut zip =
                zip::ZipWriter::new(std::io::BufWriter::new(File::create(&path).unwrap()));
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for n in 0..count {
                zip.start_file(n.to_string(), options).unwrap();
            }
            zip.finish().unwrap();
            path
        };
        assert!(inspect_archive(&archive("all.jar", MAX_ENTRIES)).is_empty());
        assert_eq!(
            inspect_archive(&archive("more.jar", MAX_ENTRIES + 1)),
            vec![SafetyFinding::HiddenEntries {
                entry: "more.jar".to_owned()
            }]
        );
    }

    #[test]
    fn a_nested_jar_read_two_ways_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let inner = write_zip(
            dir.path(),
            "inner.jar",
            &[("fabric.mod.json", b"{}"), ("a/Hello.class", b"\xca\xfe")],
        );
        let mut inner = std::fs::read(inner).unwrap();
        let end = inner.len() - 22;
        inner[end + 8..end + 12].copy_from_slice(&[1, 0, 1, 0]);
        let jar = write_zip(
            dir.path(),
            "outer.jar",
            &[
                ("fabric.mod.json", b"{}"),
                ("META-INF/jars/inner.jar", &inner),
            ],
        );
        assert_eq!(
            inspect_archive(&jar),
            vec![SafetyFinding::UnreadableNested {
                entry: "META-INF/jars/inner.jar".to_owned()
            }]
        );
    }

    #[test]
    fn what_only_a_reader_from_the_start_opens_is_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let whole = write_zip(dir.path(), "whole.jar", &[("a.dll", b"MZ")]);
        let mut bytes = std::fs::read(whole).unwrap();
        bytes.truncate(bytes.len() - 22);
        for (name, bytes) in [
            ("cut.jar", bytes),
            ("quilt.jar", b"quiltmczip and more".to_vec()),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(
                inspect_archive(&path),
                vec![SafetyFinding::HiddenEntries {
                    entry: name.to_owned()
                }]
            );
        }
        let text = dir.path().join("text.jar");
        std::fs::write(&text, b"no archive").unwrap();
        assert!(inspect_archive(&text).is_empty());
    }

    #[test]
    fn an_entry_that_does_not_open_is_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let jar = write_zip(
            dir.path(),
            "odd.jar",
            &[("a.txt", b"one"), ("b.txt", b"two")],
        );
        let mut bytes = std::fs::read(&jar).unwrap();
        // A way of packing no reader here knows, in both headers of the first entry.
        let begin = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        for at in [8, begin + 10] {
            bytes[at..at + 2].copy_from_slice(&99u16.to_le_bytes());
        }
        std::fs::write(&jar, bytes).unwrap();
        assert_eq!(
            inspect_archive(&jar),
            vec![SafetyFinding::HiddenEntries {
                entry: "odd.jar".to_owned()
            }]
        );
    }

    #[test]
    fn entries_with_data_under_a_folder_name_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let jar = write_zip(
            dir.path(),
            "named.jar",
            &[
                ("fabric.mod.json", b"{}"),
                ("assets/", b""),
                ("assets/icon.png/", &minimal_pe()),
                ("natives/helper.dll\\", b"not-even-pe"),
            ],
        );
        let findings = inspect_archive(&jar);
        assert!(findings.contains(&SafetyFinding::DisguisedExecutable {
            entry: "assets/icon.png".to_owned()
        }));
        assert!(findings.contains(&SafetyFinding::NativeLibrary {
            entry: "natives/helper.dll".to_owned()
        }));
        assert_eq!(findings.len(), 2, "{findings:?}");
    }

    #[test]
    fn resourcepack_is_safe_unless_hiding_programs() {
        let dir = tempfile::tempdir().unwrap();
        let clean_rp = write_zip(dir.path(), "faithful.zip", &[("pack.mcmeta", b"{}")]);
        let (sha1, _, _) = super::super::pack::hashes_of(&clean_rp).unwrap();
        let empty = HashSet::new();
        let ok = evaluate_file(
            &clean_rp,
            "faithful.zip",
            100,
            &sha1,
            false,
            &empty,
            false,
            false,
        );
        assert_eq!(ok.level, SafetyLevel::Safe);

        let shady_rp = write_zip(
            dir.path(),
            "bad-pack.zip",
            &[
                ("pack.mcmeta", b"{}"),
                ("textures/block.png", b"\x7fELF\x02\x01\x01\x00"),
            ],
        );
        let (bad_sha1, _, _) = super::super::pack::hashes_of(&shady_rp).unwrap();
        let flagged = evaluate_file(
            &shady_rp,
            "bad-pack.zip",
            200,
            &bad_sha1,
            false,
            &empty,
            false,
            false,
        );
        assert_eq!(flagged.level, SafetyLevel::StructuralRisk);
        assert!(flagged.has_program);
    }

    #[test]
    fn prelaunch_catches_harmful_and_manual_structural_risk_and_uses_cache() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let instance_id = InstanceId::generate();
        let mods_dir = root.game_dir(instance_id).join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();

        let _clean = write_zip(&mods_dir, "clean.jar", &[("fabric.mod.json", b"{}")]);
        let risky = write_zip(
            &mods_dir,
            "manual-risky.jar",
            &[("fabric.mod.json", b"{}"), ("bin/tool.exe", &minimal_pe())],
        );
        let (risky_sha1, _, _) = super::super::pack::hashes_of(&risky).unwrap();

        let gate = SafetyGate::default();
        let empty = HashSet::new();

        // First scan finds only manual-risky.jar (clean manual mod produces zero noise).
        let prompt =
            inspect_installation_before_launch(&gate, &root, instance_id, &[], &empty).unwrap();
        assert_eq!(prompt.level, SafetyLevel::StructuralRisk);
        assert_eq!(prompt.files.len(), 1);
        assert_eq!(prompt.files[0].name, "manual-risky.jar");

        // After player acknowledges it for this session, pre-launch stays quiet.
        gate.allow_prelaunch(instance_id, [risky_sha1.clone()]);
        assert!(
            inspect_installation_before_launch(&gate, &root, instance_id, &[], &empty).is_none()
        );

        // If the same SHA-1 is marked harmful, it is ALWAYS blocked regardless of acknowledgement.
        let harmful: HashSet<String> = [risky_sha1.clone()].into_iter().collect();
        let blocked =
            inspect_installation_before_launch(&gate, &root, instance_id, &[], &harmful).unwrap();
        assert_eq!(blocked.level, SafetyLevel::Blocked);
        assert_eq!(blocked.files[0].sha1, risky_sha1);

        // One-click removal deletes the file by verified SHA-1.
        let removed = remove_flagged_files(&root, instance_id, &harmful);
        assert_eq!(removed, vec![risky_sha1]);
        assert!(!risky.exists());
    }

    /// A modpack's own files are not taken for files put there by hand (Create Ultimate
    /// Selection 2 brings c2me and spark, both with native libraries); other bytes under
    /// their names, and a program in the pack's overrides, are asked about as before.
    #[test]
    fn a_harmful_file_in_a_folder_a_loader_reads_is_caught_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let instance_id = InstanceId::generate();
        let game = root.game_dir(instance_id);
        let mut harmful = HashSet::new();
        let mut paths = Vec::new();
        for (folder, name, body) in [
            ("mods/1.7.10", "old.jar", &b"one"[..]),
            ("coremods", "core.jar", &b"two"[..]),
            ("mods", "lite.litemod", &b"three"[..]),
            ("mods", "packed.zip", &b"four"[..]),
        ] {
            let at = game.join(folder);
            std::fs::create_dir_all(&at).unwrap();
            let path = write_zip(&at, name, &[("a.txt", body)]);
            harmful.insert(super::super::pack::hashes_of(&path).unwrap().0);
            paths.push(path);
        }
        // Deeper than a loader reads, and a structure finding in a data archive: left alone.
        std::fs::create_dir_all(game.join("mods/a/b")).unwrap();
        write_zip(
            &game.join("mods/a/b"),
            "deep.jar",
            &[("bin/tool.exe", &minimal_pe())],
        );
        write_zip(
            &game.join("mods"),
            "data.zip",
            &[("bin/tool.exe", &minimal_pe())],
        );

        let prompt = inspect_installation_before_launch(
            &SafetyGate::default(),
            &root,
            instance_id,
            &[],
            &harmful,
        )
        .unwrap();
        let mut names: Vec<_> = prompt.files.iter().map(|f| f.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["core.jar", "lite.litemod", "old.jar", "packed.zip"]);
        assert!(prompt.files.iter().all(|f| f.level == SafetyLevel::Blocked));
        assert_eq!(remove_flagged_files(&root, instance_id, &harmful).len(), 4);
        assert!(paths.iter().all(|p| !p.exists()));
    }

    #[test]
    fn a_modpacks_own_files_are_not_suspicious() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let instance_id = InstanceId::generate();
        let mods_dir = root.game_dir(instance_id).join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        std::fs::create_dir_all(root.instance_dir(instance_id)).unwrap();
        let native: &[(&str, &[u8])] = &[("natives/lib.dll", b"x"), ("natives/lib.so", b"x")];
        let sha256 = |path: &Path| super::super::pack::hashes_of(path).unwrap().2;
        let spark = write_zip(&mods_dir, "spark.jar", native);
        let c2me = write_zip(&mods_dir, "c2me.jar", native);
        let tool = write_zip(&mods_dir, "tool.jar", &[("bin/tool.exe", &minimal_pe())]);
        let mut lock = super::super::content::load_lock(&root, instance_id);
        lock.pack = Some(
            serde_json::from_value(serde_json::json!({
                "projectId": "p",
                "versionId": "v",
                "title": "t",
                "versionNumber": "1",
                "files": [{ "path": "mods/spark.jar", "sha256": sha256(&spark) }],
                "overrides": [
                    { "path": "mods/c2me.jar", "sha256": sha256(&c2me) },
                    { "path": "mods/tool.jar", "sha256": sha256(&tool) },
                ],
                "installedAt": 0,
            }))
            .unwrap(),
        );
        super::super::content::save_lock(&root, instance_id, &lock).unwrap();
        let asked = || {
            inspect_installation_before_launch(
                &SafetyGate::default(),
                &root,
                instance_id,
                &[],
                &HashSet::new(),
            )
            .map(|prompt| prompt.files.into_iter().map(|f| f.name).collect::<Vec<_>>())
            .unwrap_or_default()
        };
        assert_eq!(asked(), ["tool.jar"]);

        write_zip(&mods_dir, "spark.jar", &[("natives/other.dll", b"y")]);
        write_zip(&mods_dir, "c2me.jar", &[("natives/other.dll", b"y")]);
        assert_eq!(asked(), ["c2me.jar", "spark.jar", "tool.jar"]);
    }

    /// A catalog file of the same name and size but other bytes is scanned like any
    /// other (find-bugs 2026-12-16 H-2), and a `mods` folder that is a link loses
    /// nothing outside the installation (H-1).
    #[test]
    fn a_swapped_catalog_file_is_scanned_and_a_linked_mods_folder_keeps_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let instance_id = InstanceId::generate();
        let mods_dir = root.game_dir(instance_id).join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        std::fs::create_dir_all(root.instance_dir(instance_id)).unwrap();
        let risky = write_zip(
            &mods_dir,
            "catalog.jar",
            &[("fabric.mod.json", b"{}"), ("bin/tool.exe", &minimal_pe())],
        );
        let size = std::fs::metadata(&risky).unwrap().len();
        let item: super::super::content::LockedItem = serde_json::from_value(serde_json::json!({
            "path": "mods/catalog.jar",
            "sha256": "0".repeat(64),
            "size": size,
            "projectId": "p",
            "versionId": "v",
            "kind": "mod",
            "title": "t",
            "versionNumber": "1",
            "published": 0,
            "installedAt": 0,
        }))
        .unwrap();
        let mut lock = super::super::content::load_lock(&root, instance_id);
        lock.items.push(item);
        super::super::content::save_lock(&root, instance_id, &lock).unwrap();
        let gate = SafetyGate::default();
        let prompt =
            inspect_installation_before_launch(&gate, &root, instance_id, &[], &HashSet::new())
                .unwrap();
        assert_eq!(prompt.files[0].name, "catalog.jar");
        assert!(!prompt.files[0].in_catalog);

        #[cfg(unix)]
        {
            let (sha1, _, _) = super::super::pack::hashes_of(&risky).unwrap();
            let outside = dir.path().join("outside");
            std::fs::create_dir_all(&outside).unwrap();
            std::fs::rename(&risky, outside.join("catalog.jar")).unwrap();
            std::fs::remove_dir(&mods_dir).unwrap();
            std::os::unix::fs::symlink(&outside, &mods_dir).unwrap();
            let harmful: HashSet<String> = [sha1].into_iter().collect();
            assert!(remove_flagged_files(&root, instance_id, &harmful).is_empty());
            assert!(outside.join("catalog.jar").is_file());
            // What stayed is still seen, so the start stops.
            assert!(flagged_left(&root, instance_id, &harmful));
            assert!(!flagged_left(&root, instance_id, &HashSet::new()));
        }
    }
}
