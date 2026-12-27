//! The player's own jar mods (stage 6): archives from a file laid over the
//! game's jar after the loader's own parts, in the order the player sets. Old
//! OptiFine, Better Than Wolves, ModLoader from a file, or what MultiMC and Prism
//! list as `jarMods`.
//!
//! - Each file is kept once per installation as `jarmods/<sha1>.jar` in its folder,
//!   checked when it is added (a zip within the bounds of [`crate::loader::jarmods`],
//!   no unsafe entry name) and again by its SHA-1 before each start.
//! - The game's jar and the loader's parts are never changed: before each start the
//!   launcher builds a jar from the one the installation plays and the player's
//!   archives, under the hash of its parts, and the classpath names it instead.
//! - A file whose SHA-1 is a pinned ModLoader build is shown by that name.

use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use sha1::Digest as _;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::plan::GamePlan;
use crate::loader::jarmods;
use crate::storage::models::InstanceFile;
use crate::storage::paths::{DataRoot, InstanceId, Sha1};

/// Own jar mods of one installation.
pub const MAX_OWN: usize = 32;
/// The largest archive taken.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Characters kept of a file's name.
pub const MAX_NAME_CHARS: usize = 120;
/// The folder of an installation that keeps them.
pub const FOLDER: &str = "jarmods";
const INCOMING: &str = ".incoming-";

/// One archive the player added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnJarMod {
    pub sha1: Sha1,
    pub size: u64,
    /// The file's name as it was added, for the list.
    pub name: String,
}

/// `instance.json`'s list, read leniently: an entry that is not whole and sane is
/// left out, as is a second entry of the same file, and at most [`MAX_OWN`] stay.
pub fn read_lenient<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<OwnJarMod>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut out: Vec<OwnJarMod> = Vec::new();
    for item in value.as_array().into_iter().flatten() {
        let Ok(entry) = serde_json::from_value::<OwnJarMod>(item.clone()) else {
            continue;
        };
        if entry.size == 0
            || entry.size > MAX_FILE_BYTES
            || out.iter().any(|o| o.sha1 == entry.sha1)
        {
            continue;
        }
        out.push(OwnJarMod {
            name: clean_name(&entry.name),
            ..entry
        });
        if out.len() == MAX_OWN {
            break;
        }
    }
    Ok(out)
}

/// Characters that change how a name reads without showing: direction marks and
/// overrides, zero-width and soft-hyphen ones, the byte-order mark and line or
/// paragraph breaks.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{061c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
    )
}

/// A file name fit for the list: its last part, without control characters, at
/// most [`MAX_NAME_CHARS`] characters; "jar mod" for nothing.
pub fn clean_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last
        .chars()
        .filter(|c| !c.is_control() && !invisible(*c))
        .take(MAX_NAME_CHARS)
        .collect();
    let name = name.trim();
    if name.is_empty() {
        "jar mod".to_owned()
    } else {
        name.to_owned()
    }
}

fn folder(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join(FOLDER)
}

/// Where an installation keeps one of its archives.
pub fn file_path(root: &DataRoot, id: InstanceId, sha1: &Sha1) -> PathBuf {
    folder(root, id).join(format!("{}.jar", sha1.as_str()))
}

fn storage(e: &io::Error) -> LauncherError {
    LauncherError::from_io(e, "Saving the jar mod")
}

fn not_an_archive() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsafeArchive,
        "This file isn’t a jar mod. Choose a .zip or .jar archive with the mod’s classes.",
    )
}

fn too_large() -> LauncherError {
    LauncherError::invalid_input("This jar mod is larger than 64 MB.")
}

/// Checks that `path` is an archive the builder takes: a zip of at most
/// [`MAX_FILE_BYTES`], every entry name safe, within the builder's bounds, and with
/// at least one entry it keeps.
pub fn check_archive(path: &Path) -> LauncherResult<()> {
    let meta = fs::symlink_metadata(path).map_err(|e| storage(&e))?;
    if !meta.is_file() {
        return Err(not_an_archive());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(too_large());
    }
    let file = fs::File::open(path).map_err(|e| storage(&e))?;
    let mut zip = zip::ZipArchive::new(io::BufReader::new(file)).map_err(|_| not_an_archive())?;
    if zip.len() > jarmods::MAX_ENTRIES {
        return Err(not_an_archive());
    }
    let (mut kept, mut total) = (0usize, 0u64);
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(|_| not_an_archive())?;
        if entry.is_symlink() || entry.size() > jarmods::MAX_ENTRY_BYTES {
            return Err(not_an_archive());
        }
        total = total.saturating_add(entry.size());
        let raw = entry.name().map_err(|_| not_an_archive())?;
        if jarmods::kept_name(&raw)
            .map_err(|_| not_an_archive())?
            .is_some_and(|name| !name.ends_with('/'))
        {
            kept += 1;
        }
    }
    if kept == 0 || total > jarmods::MAX_TOTAL_BYTES {
        return Err(not_an_archive());
    }
    // Every entry is read as the builder reads it: one it could not unpack later
    // (a password, a compression it does not know, a wrong CRC) is refused now, not
    // on every install after.
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|_| not_an_archive())?;
        let read = io::copy(
            &mut io::Read::take(entry, jarmods::MAX_ENTRY_BYTES + 1),
            &mut io::sink(),
        )
        .map_err(|_| not_an_archive())?;
        if read > jarmods::MAX_ENTRY_BYTES {
            return Err(not_an_archive());
        }
    }
    Ok(())
}

/// Copies `source` into the installation's folder under its SHA-1 after checking
/// it, and returns its record. The file is there whole or not at all.
pub fn keep(
    root: &DataRoot,
    id: InstanceId,
    source: &Path,
    name: &str,
) -> LauncherResult<OwnJarMod> {
    let meta = fs::metadata(source).map_err(|e| storage(&e))?;
    if !meta.is_file() {
        return Err(not_an_archive());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(too_large());
    }
    let dir = folder(root, id);
    fs::create_dir_all(&dir).map_err(|e| storage(&e))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let temp = dir.join(format!("{INCOMING}{}-{nanos}", std::process::id()));
    let kept = copy_checked(source, &temp).and_then(|(sha1, size)| {
        check_archive(&temp)?;
        let dest = file_path(root, id, &sha1);
        fs::rename(&temp, &dest).map_err(|e| storage(&e))?;
        Ok(OwnJarMod {
            sha1,
            size,
            name: clean_name(name),
        })
    });
    if kept.is_err() {
        let _ = fs::remove_file(&temp);
    }
    kept
}

/// Copies at most [`MAX_FILE_BYTES`] and returns the copy's SHA-1 and size.
fn copy_checked(source: &Path, dest: &Path) -> LauncherResult<(Sha1, u64)> {
    let input = fs::File::open(source).map_err(|e| storage(&e))?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| storage(&e))?;
    let mut hasher = sha1::Sha1::new();
    let mut reader = input.take(MAX_FILE_BYTES + 1);
    let mut buffer = vec![0u8; 1 << 16];
    let mut size = 0u64;
    loop {
        let read = reader.read(&mut buffer).map_err(|e| storage(&e))?;
        if read == 0 {
            break;
        }
        size += read as u64;
        if size > MAX_FILE_BYTES {
            return Err(too_large());
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read]).map_err(|e| storage(&e))?;
    }
    output.sync_all().map_err(|e| storage(&e))?;
    let sha1 = Sha1::parse(&hex::encode(hasher.finalize()))?;
    Ok((sha1, size))
}

/// Adds a kept archive to the end of the list.
pub fn add(list: &mut Vec<OwnJarMod>, added: OwnJarMod) -> LauncherResult<()> {
    if list.iter().any(|o| o.sha1 == added.sha1) {
        return Err(LauncherError::invalid_input(
            "This jar mod is already in the list.",
        ));
    }
    if list.len() >= MAX_OWN {
        return Err(LauncherError::invalid_input(
            "An installation can have at most 32 jar mods.",
        ));
    }
    list.push(added);
    Ok(())
}

fn not_listed() -> LauncherError {
    LauncherError::invalid_input("This jar mod is no longer in the list.")
}

/// Moves an archive one place up (earlier) or down (later).
pub fn shift(list: &mut [OwnJarMod], sha1: &Sha1, up: bool) -> LauncherResult<()> {
    let at = list
        .iter()
        .position(|o| o.sha1 == *sha1)
        .ok_or_else(not_listed)?;
    let other = if up { at.checked_sub(1) } else { Some(at + 1) };
    if let Some(other) = other.filter(|o| *o < list.len()) {
        list.swap(at, other);
    }
    Ok(())
}

/// Takes an archive out of the list.
pub fn remove(list: &mut Vec<OwnJarMod>, sha1: &Sha1) -> LauncherResult<()> {
    let at = list
        .iter()
        .position(|o| o.sha1 == *sha1)
        .ok_or_else(not_listed)?;
    list.remove(at);
    Ok(())
}

/// How long [`sweep`] leaves an unlisted file alone after it was written.
const SWEEP_SPARES: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Removes the installation's kept files no longer listed, and leftovers of
/// interrupted copies.
pub fn sweep(root: &DataRoot, id: InstanceId, list: &[OwnJarMod]) {
    let Ok(entries) = fs::read_dir(folder(root, id)) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let listed = name
            .strip_suffix(".jar")
            .is_some_and(|sha| list.iter().any(|o| o.sha1.as_str() == sha));
        // A file written in the last minutes may be an add still on its way into
        // the list (another command at the same time): it stays for a later sweep.
        let fresh = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_none_or(|age| age < SWEEP_SPARES);
        if !listed && !fresh && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The pinned ModLoader build a file is, by its SHA-1: its name for the list.
pub fn known(sha1: &Sha1) -> Option<String> {
    crate::loader::modloader::builds()
        .iter()
        .find(|b| b.sha1.eq_ignore_ascii_case(sha1.as_str()))
        .map(|b| format!("ModLoader {}", b.version))
}

/// One part of the list the window shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedPart {
    pub kind: crate::loader::LoaderKind,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnView {
    pub sha1: Sha1,
    pub name: String,
    pub size: u64,
    /// The pinned build it is ("ModLoader b1.7.3").
    pub known: Option<String>,
}

/// The installation's jar mods in their order: the loader's first, which come and
/// go with it, then the player's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JarModsView {
    pub fixed: Vec<FixedPart>,
    pub own: Vec<OwnView>,
    /// The window offers the block: a game from the time of jar mods (up to 1.6),
    /// or one that has some.
    pub offered: bool,
    /// Pending safety confirmation prompt when a picked jar mod is unverified,
    /// structurally risky, or blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_safety: Option<crate::mods::safety::SafetyPrompt>,
}

/// A game from before loaders took over (up to 1.6.4): Alpha, Beta, Classic,
/// Indev, Infdev and the releases 1.0 to 1.6.
pub fn jar_mod_era(game: &str) -> bool {
    let early = ["rd-", "c0.", "in-", "inf-", "a", "b"].iter().any(|p| {
        game.strip_prefix(p)
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    });
    let release = game
        .strip_prefix("1.")
        .map(|rest| rest.split('.').next().unwrap_or_default())
        .and_then(|minor| minor.parse::<u32>().ok())
        .is_some_and(|minor| minor <= 6)
        && game.split('.').count() <= 3
        && game.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    early || release
}

pub fn view(instance: &InstanceFile) -> JarModsView {
    use crate::loader::{LoaderKind, legacy_forge, modloader};
    let game = instance.version_id.as_str();
    let mut fixed = Vec::new();
    if let Some(loader) = &instance.loader {
        match loader.kind {
            LoaderKind::ModLoader => fixed.push(FixedPart {
                kind: LoaderKind::ModLoader,
                version: loader.version.clone(),
            }),
            LoaderKind::Forge if legacy_forge::jar_mod_game(game) => {
                if legacy_forge::needs_modloader(game)
                    && let Some(build) = modloader::recommended(game)
                {
                    fixed.push(FixedPart {
                        kind: LoaderKind::ModLoader,
                        version: build.version.clone(),
                    });
                }
                fixed.push(FixedPart {
                    kind: LoaderKind::Forge,
                    version: loader.version.clone(),
                });
            }
            _ => {}
        }
    }
    JarModsView {
        offered: jar_mod_era(game) || !fixed.is_empty() || !instance.jar_mods.is_empty(),
        fixed,
        own: instance
            .jar_mods
            .iter()
            .map(|o| OwnView {
                sha1: o.sha1.clone(),
                name: o.name.clone(),
                size: o.size,
                known: known(&o.sha1),
            })
            .collect(),
        pending_safety: None,
    }
}

fn changed(name: &str) -> LauncherError {
    LauncherError::new(
        ErrorCode::HashMismatch,
        "A jar mod in this installation is missing or has changed on disk. Remove it in the installation's settings and add it again.",
    )
    .with_detail("file", clean_name(name))
}

/// Before a start: builds the jar the installation plays with the player's
/// archives laid over it, and names it on the classpath instead. Nothing to do
/// without them.
pub fn apply(
    root: &DataRoot,
    id: InstanceId,
    own: &[OwnJarMod],
    plan: &mut GamePlan,
) -> LauncherResult<()> {
    if own.is_empty() {
        return Ok(());
    }
    if own.len() > MAX_OWN {
        return Err(LauncherError::invalid_input(
            "An installation can have at most 32 jar mods.",
        ));
    }
    let base = plan
        .jar_mods
        .as_ref()
        .map_or_else(|| plan.client.path.clone(), |j| j.path.clone());
    let mut parts = vec![crate::download::resolve_managed_path(root, &base)?];
    let mut hasher = sha1::Sha1::new();
    hasher.update(b"own\n");
    hasher.update(base.as_bytes());
    hasher.update(b"\n");
    for item in own {
        let path = file_path(root, id, &item.sha1);
        let regular =
            fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == item.size);
        if !regular
            || !jarmods::file_sha1(&path)
                .is_ok_and(|(sha1, size)| sha1 == item.sha1 && size == item.size)
        {
            return Err(changed(&item.name));
        }
        hasher.update(item.sha1.as_str().as_bytes());
        hasher.update(b"\n");
        parts.push(path);
    }
    let file = base.rsplit('/').next().unwrap_or("client.jar");
    let built = format!(
        "shared/clients/jarmods/own/{}/{file}",
        hex::encode(hasher.finalize())
    );
    let dest = crate::download::resolve_managed_path(root, &built)?;
    jarmods::build(&parts, &dest)?;
    let mut named = false;
    for entry in &mut plan.classpath {
        if *entry == base {
            entry.clone_from(&built);
            named = true;
        }
    }
    if !named {
        return Err(LauncherError::internal(
            "The game jar was not found on the classpath.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
