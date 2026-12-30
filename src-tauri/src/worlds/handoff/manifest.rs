//! Deterministic handoff manifest builder, strict validator, and atomic world
//! assembler.
//!
//! Only safe relative subtrees are included:
//! - `server/world/**` (excluding `session.lock`)
//! - `server/config/**` (mod configs)
//! - `pack/<sha256>` (the generation's mod jars and settings, by content;
//!   checked against the catalog on the target before they are kept)
//!
//! Server secrets and host-bound state (`server.properties`, `whitelist.json`,
//! `ops.json`, `eula.txt`, `logs/`, server JARs) are never transferred.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::wire::sha256_text;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::atomic;
use crate::storage::document::{MAX_DOCUMENT_BYTES, SCHEMA_VERSION};
use crate::storage::paths::{DataRoot, WorldId, is_within};
use crate::worlds::ops::Commands;
use crate::worlds::pack::{self, WorldPack};
use crate::worlds::properties::WorldSettings;
use crate::worlds::safety::{MAX_BYTES, MAX_FILES};
use crate::worlds::tuple;
use crate::worlds::world::{self, WorldFile};

/// Manifest format tag.
pub const FORMAT: &str = "launcher-handoff/1";

/// Allowed top-level path prefixes inside a handoff manifest.
const ALLOWED_PREFIXES: &[&str] = &["server/world/", "server/config/", "pack/"];

/// One file in a handoff manifest, stored content-addressed by SHA-256 on the
/// wire and placed at `path` relative to `worlds/<worldId>/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HandoffFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

/// Complete deterministic manifest for a stopped world handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HandoffManifest {
    pub format: String,
    pub name: String,
    pub minecraft: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub special: bool,
    pub settings: WorldSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<WorldPack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub server_off: Vec<String>,
    /// Who played the world's player files, so they stay with their accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<crate::worlds::players::Players>,
    pub files: Vec<HandoffFile>,
    pub total_bytes: u64,
    pub file_count: u64,
}

impl HandoffManifest {
    /// Canonical SHA-256 hex digest of this manifest.
    pub fn sha256(&self) -> LauncherResult<String> {
        let bytes = serde_json::to_vec(self).map_err(|_| {
            LauncherError::internal("Couldn’t prepare the list of files for handing off the world.")
        })?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }
}

/// Source-side prepared handoff offer: manifest, its canonical SHA-256, and a
/// lookup map from content SHA-256 to a verified local file path and size.
pub struct Offer {
    pub manifest: HandoffManifest,
    pub manifest_sha256: String,
    pub by_sha256: HashMap<String, (PathBuf, u64)>,
}

/// Validates one manifest relative path: clean forward-slash path under one of
/// [`ALLOWED_PREFIXES`], no `..`, no leading slash, no backslashes or colons,
/// no control characters, and never `session.lock`.
pub fn valid_rel_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 512
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
        || path.contains(':')
        || path.chars().any(char::is_control)
    {
        return false;
    }
    if !ALLOWED_PREFIXES.iter().any(|p| path.starts_with(p)) {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return false;
    }
    if parts.last() == Some(&"session.lock") {
        return false;
    }
    // The server's settings hold no code: a mod that loads files from there
    // would run what the last owner put in.
    if path.starts_with("server/config/") && crate::mods::publish::code_name(path) {
        return false;
    }
    true
}

fn sha256_file(path: &Path) -> io::Result<(String, u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((hex::encode(hasher.finalize()), total))
}

/// Walks `dir` without following symlinks and appends sorted relative entries
/// prefixed with `prefix` (e.g., `"server/world"`).
fn collect_tree(
    world_root: &Path,
    dir: &Path,
    prefix: &str,
    files: &mut Vec<HandoffFile>,
    by_sha: &mut HashMap<String, (PathBuf, u64)>,
    total_bytes: &mut u64,
) -> LauncherResult<()> {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return Ok(());
    };
    if !meta.is_dir() {
        return Ok(());
    }
    let mut stack = vec![(dir.to_path_buf(), prefix.to_owned())];
    while let Some((cur, rel_prefix)) = stack.pop() {
        let mut entries: Vec<_> = fs::read_dir(&cur)
            .map_err(|e| LauncherError::from_io(&e, "Reading the world folder"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| LauncherError::from_io(&e, "Reading the world folder"))?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            let full = entry.path();
            let Ok(m) = fs::symlink_metadata(&full) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            let rel = format!("{rel_prefix}/{name}");
            if m.is_dir() {
                if crate::sandbox::plain_way(world_root, Path::new(&rel)) {
                    stack.push((full, rel));
                }
            } else if m.is_file() {
                if !valid_rel_path(&rel) || !crate::sandbox::plain_way(world_root, Path::new(&rel))
                {
                    continue;
                }
                if files.len() >= MAX_FILES {
                    return Err(LauncherError::invalid_input(
                        "This world has too many files.",
                    ));
                }
                let (sha256, size) = sha256_file(&full)
                    .map_err(|e| LauncherError::from_io(&e, "Reading the world folder"))?;
                *total_bytes = total_bytes
                    .checked_add(size)
                    .filter(|b| *b <= MAX_BYTES)
                    .ok_or_else(|| LauncherError::invalid_input("This world is too big."))?;
                by_sha.entry(sha256.clone()).or_insert((full, size));
                files.push(HandoffFile {
                    path: rel,
                    sha256,
                    size,
                });
            }
        }
    }
    Ok(())
}

/// Builds a deterministic handoff [`Offer`] from a stopped local world.
pub fn build_offer(root: &DataRoot, world_id: WorldId) -> LauncherResult<Offer> {
    let world = world::load(root, world_id)?;
    let world_root = root.world_dir(world_id);
    let server_dir = root.world_server_dir(world_id);
    let mut files = Vec::new();
    let mut by_sha256 = HashMap::new();
    let mut total_bytes = 0u64;

    collect_tree(
        &world_root,
        &server_dir.join("world"),
        "server/world",
        &mut files,
        &mut by_sha256,
        &mut total_bytes,
    )?;
    collect_tree(
        &world_root,
        &server_dir.join("config"),
        "server/config",
        &mut files,
        &mut by_sha256,
        &mut total_bytes,
    )?;
    if let Some(pack) = &world.pack {
        // Only the generation's own files, by content; never the archives
        // or anything else left in the folder. The target writes its own.
        let pack_dir = root.world_pack_dir(world_id);
        let mut sent = HashSet::new();
        for file in &pack.files {
            let sha = file.sha256.as_str();
            if !sent.insert(sha) {
                continue;
            }
            let full = pack_dir.join(sha);
            let damaged = || {
                LauncherError::new(
                    ErrorCode::RepairRequired,
                    "This world’s mods are damaged. Recreate the world from its installation.",
                )
            };
            if !fs::symlink_metadata(&full).is_ok_and(|m| m.is_file()) {
                return Err(damaged());
            }
            let (sha256, size) = sha256_file(&full)
                .map_err(|e| LauncherError::from_io(&e, "Reading the world folder"))?;
            if sha256 != sha || size != file.size {
                return Err(damaged());
            }
            if files.len() >= MAX_FILES {
                return Err(LauncherError::invalid_input(
                    "This world has too many files.",
                ));
            }
            total_bytes = total_bytes
                .checked_add(size)
                .filter(|b| *b <= MAX_BYTES)
                .ok_or_else(|| LauncherError::invalid_input("This world is too big."))?;
            by_sha256.entry(sha256.clone()).or_insert((full, size));
            files.push(HandoffFile {
                path: format!("pack/{sha256}"),
                sha256,
                size,
            });
        }
    }

    // Deterministic order so manifest_sha256 is reproducible.
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let file_count = files.len() as u64;

    // Sanitize pack metadata before sending: target installs its own server
    // loader and has no local source installation reference.
    let pack = world.pack.map(|mut p| {
        p.server_manifest = None;
        p.source = None;
        p.archive_sha256 = None;
        p
    });
    // Sanitize settings: new owner decides keep_open and commands explicitly.
    let mut settings = world.settings;
    settings.keep_open = false;
    settings.commands = Commands::default();

    let manifest = HandoffManifest {
        format: FORMAT.to_owned(),
        name: world.name,
        minecraft: world.minecraft,
        special: world.special,
        settings,
        pack,
        server_off: world.server_off,
        players: crate::worlds::players::record(root, world_id),
        files,
        total_bytes,
        file_count,
    };
    fits_answer(&manifest)?;
    let manifest_sha256 = manifest.sha256()?;
    Ok(Offer {
        manifest,
        manifest_sha256,
        by_sha256,
    })
}

/// The list of files goes to the new host in one answer, which has a bound of its own:
/// a world with a longer list is refused before anyone is asked to take it.
pub(super) fn fits_answer(manifest: &HandoffManifest) -> LauncherResult<()> {
    /// The answer's own words around the list.
    const AROUND: usize = 1024;
    let bytes = serde_json::to_vec(manifest)
        .map_err(|_| LauncherError::invalid_input("This world has too many files."))?;
    if bytes.len() + AROUND > crate::transfer::wire::MAX_ANSWER {
        return Err(LauncherError::invalid_input(
            "This world has too many files.",
        ));
    }
    Ok(())
}

/// Validates a received [`HandoffManifest`] against the expected digest from
/// `worlds.lapi.sh` and enforces all path, hash, count, and size invariants.
pub fn validate_manifest(manifest: &HandoffManifest, expected_sha256: &str) -> LauncherResult<()> {
    if manifest.format != FORMAT {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "This world can’t be handed over because its format isn’t supported.",
        ));
    }
    if !sha256_text(expected_sha256) || manifest.sha256()? != expected_sha256 {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "The list of transferred world files doesn’t match the one the room sent earlier.",
        ));
    }
    world::validate_name(&manifest.name)?;
    manifest.settings.validate()?;
    if tuple::world_version(&manifest.minecraft, manifest.special).is_none() {
        return Err(LauncherError::invalid_input(
            "Worlds aren’t available for this Minecraft version yet.",
        ));
    }
    if manifest.files.len() > MAX_FILES || manifest.file_count != manifest.files.len() as u64 {
        return Err(LauncherError::invalid_input(
            "This world has too many files.",
        ));
    }
    let mut seen = HashSet::with_capacity(manifest.files.len());
    let mut sum = 0u64;
    for entry in &manifest.files {
        if !valid_rel_path(&entry.path)
            || !sha256_text(&entry.sha256)
            || !seen.insert(entry.path.as_str())
        {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedVersionMetadata,
                "The world handoff contains an invalid file entry.",
            ));
        }
        sum = sum
            .checked_add(entry.size)
            .filter(|b| *b <= MAX_BYTES)
            .ok_or_else(|| LauncherError::invalid_input("This world is too big."))?;
    }
    if sum != manifest.total_bytes {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "The world handoff size does not match its files.",
        ));
    }
    if !pack_matches(manifest) {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "The world handoff contains an invalid file entry.",
        ));
    }
    if !pack::server_off_fits(manifest.pack.as_ref(), &manifest.server_off) {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "The world handoff contains an invalid file entry.",
        ));
    }
    if manifest.players.as_ref().is_some_and(|p| !p.sound()) {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "The world handoff contains an invalid file entry.",
        ));
    }
    if let Some(pack) = &manifest.pack {
        pack::check_supported(&pack.loader, &manifest.minecraft)?;
    }
    Ok(())
}

/// The `pack/` entries are exactly the generation's files, each as
/// `pack/<sha256>` with its size; a world without mods sends none.
fn pack_matches(manifest: &HandoffManifest) -> bool {
    let mut sent: HashMap<&str, u64> = HashMap::new();
    for entry in &manifest.files {
        if let Some(name) = entry.path.strip_prefix("pack/")
            && (name != entry.sha256 || sent.insert(name, entry.size).is_some())
        {
            return false;
        }
    }
    let Some(pack) = &manifest.pack else {
        return sent.is_empty();
    };
    if pack.files.len() > MAX_FILES {
        return false;
    }
    let mut wanted: HashMap<&str, u64> = HashMap::with_capacity(pack.files.len());
    for file in &pack.files {
        if *wanted.entry(file.sha256.as_str()).or_insert(file.size) != file.size {
            return false;
        }
    }
    wanted == sent
}

/// Checks a received generation before it is kept (blocking): what
/// [`pack::received`] asks of its files, read from `blobs`. The catalog check
/// is [`pack::check_catalog`], before this world is assembled.
pub fn check_pack(manifest: &HandoffManifest, blobs: &Path) -> LauncherResult<()> {
    match &manifest.pack {
        Some(p) if !pack::received(p, blobs) => Err(LauncherError::new(
            ErrorCode::UnsupportedVersionMetadata,
            "The world handoff contains an invalid file entry.",
        )),
        _ => Ok(()),
    }
}

/// Staging directory where received files are assembled before atomic rename.
pub fn stage_dir(root: &DataRoot, handoff_id: &str) -> PathBuf {
    root.worlds_dir().join(format!(".handoff-{handoff_id}"))
}

/// Content-addressed blob cache for resumable handoff downloads.
/// Removes the `.handoff-*` folders (received files, a world half put together)
/// left untouched for longer than `kept`: a handoff that ended without a world.
pub fn remove_stale(root: &DataRoot, kept: std::time::Duration) {
    let Ok(entries) = fs::read_dir(root.worlds_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(".handoff-"))
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > kept);
        if stale && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub fn blobs_dir(root: &DataRoot, handoff_id: &str) -> PathBuf {
    root.worlds_dir()
        .join(format!(".handoff-{handoff_id}-blobs"))
}

/// Assembles a verified handoff into a fresh `worlds/<newWorldId>/` directory
/// via staging + atomic rename. Legal and host-bound fields (`eula_accepted_at`,
/// `server`, `room_pack`, `pack.server_manifest`, `keep_open`, `commands`) are
/// reset for the new owner.
pub fn assemble_world(
    root: &DataRoot,
    manifest: &HandoffManifest,
    blobs: &Path,
    handoff_id: &str,
) -> LauncherResult<WorldFile> {
    if world::list(root).len() >= world::MAX_WORLDS {
        return Err(LauncherError::invalid_input(
            "The launcher already has the most worlds it can keep.",
        ));
    }
    let new_id = WorldId::generate();
    let stage = stage_dir(root, handoff_id);
    if stage.exists() {
        let _ = fs::remove_dir_all(&stage);
    }
    let stage_server = stage.join("server");
    fs::create_dir_all(&stage_server)
        .map_err(|e| LauncherError::from_io(&e, "Saving the world"))?;

    let assemble_res = (|| -> LauncherResult<WorldFile> {
        check_pack(manifest, blobs)?;
        for entry in &manifest.files {
            if !valid_rel_path(&entry.path) {
                return Err(LauncherError::new(
                    ErrorCode::UnsupportedVersionMetadata,
                    "The world handoff contains an invalid file entry.",
                ));
            }
            let blob = blobs.join(&entry.sha256);
            let meta = fs::symlink_metadata(&blob).map_err(|_| {
                LauncherError::new(
                    ErrorCode::StorageError,
                    "A downloaded world file is missing.",
                )
            })?;
            if !meta.is_file() || meta.len() != entry.size {
                return Err(LauncherError::new(
                    ErrorCode::StorageError,
                    "A downloaded world file is incomplete.",
                ));
            }
            let dest = stage.join(&entry.path);
            if !is_within(&stage, &dest) {
                return Err(LauncherError::new(
                    ErrorCode::UnsupportedVersionMetadata,
                    "The world handoff contains an invalid file entry.",
                ));
            }
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| LauncherError::from_io(&e, "Saving the world"))?;
            }
            // A copy, never a hard link: two entries with the same bytes (a pack's
            // config override and the server's copy of it) would share one file, and
            // the server, which may write in `server/`, would change the pack's.
            fs::copy(&blob, &dest).map_err(|e| LauncherError::from_io(&e, "Saving the world"))?;
        }

        let mut settings = manifest.settings.clone();
        settings.keep_open = false;
        settings.commands = Commands::default();
        let pack = manifest.pack.clone().map(|mut p| {
            p.server_manifest = None;
            p.source = None;
            p.archive_sha256 = None;
            // The giver's room pack is theirs: the new host publishes its own.
            p.room = None;
            p
        });
        let mut world_file = WorldFile {
            schema_version: SCHEMA_VERSION,
            id: new_id,
            name: world::validate_name(&manifest.name)?,
            minecraft: manifest.minecraft.clone(),
            special: manifest.special,
            settings,
            created_at: Utc::now(),
            server: None,
            eula_accepted_at: None,
            mutation: None,
            last_run: None,
            pack,
            room_pack: None,
            generations: Vec::new(),
            backup_generations: BTreeMap::new(),
            update: None,
            trial_of: None,
            server_off: manifest.server_off.clone(),
            handed_off_at: None,
        };
        let mut json = serde_json::to_vec_pretty(&world_file)
            .map_err(|_| LauncherError::internal("Couldn’t save the world."))?;
        json.push(b'\n');
        // The world's file must load again on the next start.
        if json.len() as u64 > MAX_DOCUMENT_BYTES {
            return Err(LauncherError::invalid_input(
                "Handoff failed: the world’s settings are too big.",
            ));
        }
        atomic::write(&stage.join("world.json"), &json)
            .map_err(|e| LauncherError::from_io(&e, "Saving the world"))?;
        if let Some(players) = &manifest.players {
            crate::worlds::players::write_record(&stage, players)?;
        }

        let final_dir = root.world_dir(new_id);
        atomic::rename(&stage, &final_dir)
            .map_err(|e| LauncherError::from_io(&e, "Saving the world"))?;
        // The generation's archive is written here from the checked files.
        let archived = (|| -> LauncherResult<()> {
            if let Some(p) = world_file.pack.clone() {
                let sha = pack::rewrite_archive(root, &world_file, &p)?;
                if let Some(kept) = world_file.pack.as_mut() {
                    kept.archive_sha256 = Some(sha);
                }
                world::save(root, &world_file)?;
            }
            Ok(())
        })();
        if let Err(err) = archived {
            let _ = fs::remove_dir_all(&final_dir);
            return Err(err);
        }
        Ok(world_file)
    })();

    if assemble_res.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    assemble_res
}
