//! What came over when bringing in an installation: how many of its
//! mods, resource packs and shaders the catalog knows, and for each it does
//! not, what the catalog found: the same file on Modrinth or CurseForge
//! being added, the same mod by its ID to replace it with, a known case, or
//! the player's own file. Asked before the copy (the source's files, read in
//! place), after it and in the installation's Installed tab (its files).
//!
//! - Only hashes and CurseForge numbers leave the computer, never names or
//!   paths. The window shows paths only relative to the game folder.
//! - Titles come from the jars' own metadata, cut and cleaned; they are text
//!   for the window and do nothing.
//! - A file the catalog holds back as harmful is turned off when it is
//!   copied, and listed first.
//! - The installation remembers where it came from (`bring-in.json`) until
//!   the player closes its band.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{MAX_JAR, MAX_META, Origin, Picked};
use crate::error::{LauncherError, LauncherResult};
use crate::mods::content::{self, Replacement, Target};
use crate::mods::{Catalog, FindState};
use crate::storage::paths::{DataRoot, InstanceId};

/// Files of a source read for the report.
const MAX_SCANNED: usize = 2000;
/// A file larger than this is counted but not looked up.
const MAX_SCANNED_FILE: u64 = 512 * 1024 * 1024;
/// Shown titles, in characters.
const MAX_TITLE: usize = 64;
/// Missing files looked for by their mod's ID, at most.
const MAX_REPLACEMENTS: usize = 20;
/// Missing files listed, at most.
const MAX_MISSING: usize = 500;
/// The bring-in record of an installation.
const RECORD: &str = "bring-in.json";
const MAX_RECORD: u64 = 1024 * 1024;
/// CurseForge numbers kept with the record.
pub(super) const MAX_NUMBERS: usize = 2000;

/// The known cases (`shared/import-cases.json`).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cases {
    left_behind: Vec<LeftCase>,
    not_in_catalog: Vec<IdCase>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LeftCase {
    #[allow(dead_code)]
    case: String,
    file_prefixes: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdCase {
    #[allow(dead_code)]
    case: String,
    mod_ids: Vec<String>,
}

fn cases() -> &'static Cases {
    static CASES: std::sync::OnceLock<Cases> = std::sync::OnceLock::new();
    CASES.get_or_init(|| {
        serde_json::from_str(include_str!("../../../../shared/import-cases.json"))
            .expect("shared/import-cases.json")
    })
}

/// A launcher's own mod that stays behind: TLauncher's skins and capes
/// (`tl_skin_cape_forge_1.12.2-1.4.jar`), which talks to its servers.
pub(super) fn left_behind(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file).to_ascii_lowercase();
    cases()
        .left_behind
        .iter()
        .flat_map(|c| &c.file_prefixes)
        .any(|p| name.starts_with(p.as_str()))
}

/// A mod ID that is never in the catalog (cheat clients).
fn never_in_catalog(id: &str) -> bool {
    cases()
        .not_in_catalog
        .iter()
        .flat_map(|c| &c.mod_ids)
        .any(|i| i == id)
}

/// What stayed in the other launcher, by kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    /// The launcher's own skins mod (TLauncher's).
    pub skins: u64,
    /// Accounts and the launcher's settings.
    pub launcher: u64,
    /// Programs and libraries.
    pub programs: u64,
    /// Logs and crash reports.
    pub logs: u64,
    pub other: u64,
    /// A PvP client's built-in mods (and LabyMod's addons), which work only
    /// inside it: 1 when they stay, as they are not counted.
    pub client: u64,
}

impl LeftOut {
    /// Counts an entry of the source that is not brought in.
    pub(super) fn add(&mut self, name: &str) {
        let lower = name.to_ascii_lowercase();
        let parts: Vec<&str> = lower.split('/').collect();
        let file = parts.last().copied().unwrap_or_default();
        let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
        let under = |folder: &str| parts.iter().rev().skip(1).any(|p| *p == folder);
        let count = if under("mods") && left_behind(file) {
            &mut self.skins
        } else if under("logs")
            || under("crash-reports")
            || ext == "log"
            || file.ends_with(".log.gz")
        {
            &mut self.logs
        } else if matches!(
            ext,
            "exe"
                | "dll"
                | "so"
                | "dylib"
                | "bat"
                | "cmd"
                | "sh"
                | "ps1"
                | "msi"
                | "jar"
                | "jnilib"
        ) || ["libraries", "natives", "runtime", "versions", "bin"]
            .iter()
            .any(|f| under(f))
        {
            &mut self.programs
        } else if [
            "account",
            "profile",
            "launcher",
            "auth",
            "tlauncher",
            "usercache",
        ]
        .iter()
        .any(|w| file.contains(w))
        {
            &mut self.launcher
        } else {
            &mut self.other
        };
        *count = count.saturating_add(1);
    }
}

/// A mod, resource pack or shader of a source or installation, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanned {
    /// Relative to the game folder.
    pub path: String,
    /// None when too large to look up.
    pub sha1: Option<String>,
    pub title: String,
    /// The mod IDs its jar gives itself.
    pub ids: Vec<String>,
    /// The CurseForge project the CurseForge app names for it.
    pub curseforge: Option<u64>,
}

/// Whether a path of the game folder is counted: a file right in `mods`,
/// `resourcepacks` or `shaderpacks`.
pub(super) fn counted(path: &str) -> bool {
    let Some((folder, name)) = path.split_once('/') else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    let lower = lower.strip_suffix(".disabled").unwrap_or(&lower);
    matches!(folder, "mods" | "resourcepacks" | "shaderpacks")
        && !name.contains('/')
        && !name.starts_with('.')
        && (lower.ends_with(".jar") || lower.ends_with(".zip"))
}

/// Text from another's file fit to show: no control or direction marks,
/// spaces joined, at most [`MAX_TITLE`] characters.
fn clean_title(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TITLE)
        .collect()
}

/// The name a mod gives itself in its metadata.
pub(crate) fn jar_title<R: Read + Seek>(jar: R) -> Option<String> {
    let mut zip = zip::ZipArchive::new(jar).ok()?;
    let mut text = |name: &str| -> Option<String> {
        let entry = zip.by_name(name).ok()?;
        if entry.size() > MAX_META {
            return None;
        }
        let mut out = String::new();
        entry.take(MAX_META).read_to_string(&mut out).ok()?;
        Some(out)
    };
    let found = if let Some(json) = text("quilt.mod.json") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        value["quilt_loader"]["metadata"]["name"]
            .as_str()
            .map(str::to_owned)
    } else if let Some(json) = text("fabric.mod.json") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        value["name"].as_str().map(str::to_owned)
    } else if let Some(toml) =
        text("META-INF/neoforge.mods.toml").or_else(|| text("META-INF/mods.toml"))
    {
        toml.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "displayName").then(|| {
                value
                    .trim()
                    .trim_matches(|c| c == '"' || c == '\'')
                    .to_owned()
            })
        })
    } else if let Some(json) = text("mcmod.info") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        let list = value.as_array().or_else(|| value["modList"].as_array());
        list.and_then(|l| l.first())
            .and_then(|m| m["name"].as_str())
            .map(str::to_owned)
    } else {
        None
    };
    found.map(|t| clean_title(&t)).filter(|t| !t.is_empty())
}

/// A file's name without its folder, `.disabled` and extension.
fn plain_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.strip_suffix(".disabled").unwrap_or(name);
    let name = name
        .rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .to_owned();
    clean_title(&name)
}

/// The mod IDs a jar gives itself (not those of jars inside it).
fn own_ids(manifests: &[mod_meta::Manifest]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for provided in manifests.iter().flat_map(|m| &m.mods).filter(|p| !p.nested) {
        if !ids.contains(&provided.id) && ids.len() < 4 {
            ids.push(provided.id.clone());
        }
    }
    ids
}

fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::Digest as _;
    hex::encode(sha1::Sha1::digest(bytes))
}

fn sha1_stream(mut reader: impl Read) -> Option<String> {
    use sha1::Digest as _;
    let mut hasher = sha1::Sha1::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hex::encode(hasher.finalize()))
}

/// One file's bytes read whole: its hash, title and IDs.
fn scanned_of(path: &str, bytes: &[u8], curseforge: Option<u64>) -> Scanned {
    let jar = path.starts_with("mods/");
    let manifests = if jar {
        mod_meta::read_bytes(bytes)
    } else {
        Vec::new()
    };
    let title = jar
        .then(|| jar_title(std::io::Cursor::new(bytes)))
        .flatten()
        .unwrap_or_else(|| plain_name(path));
    Scanned {
        path: path.to_owned(),
        sha1: Some(sha1_hex(bytes)),
        title,
        ids: own_ids(&manifests),
        curseforge,
    }
}

/// The CurseForge numbers a source names, by file name.
fn numbers(picked: &Picked) -> HashMap<String, u64> {
    picked
        .profile
        .as_ref()
        .map(|k| k.curseforge.iter().cloned().collect())
        .unwrap_or_default()
}

fn number_of(numbers: &HashMap<String, u64>, path: &str) -> Option<u64> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.strip_suffix(".disabled").unwrap_or(name);
    numbers.get(name).copied()
}

/// Reads the mods, resource packs and shaders of a source where they are,
/// before anything is copied. Never fails: what cannot be read is counted
/// without a hash.
pub fn scan_source(picked: &Picked) -> Vec<Scanned> {
    let numbers = numbers(picked);
    let mut archive = if picked.zip {
        fs::File::open(&picked.path)
            .ok()
            .and_then(|f| zip::ZipArchive::new(std::io::BufReader::new(f)).ok())
    } else {
        None
    };
    let mut out = Vec::new();
    for item in picked
        .items
        .iter()
        .filter(|i| counted(&i.to))
        .take(MAX_SCANNED)
    {
        let number = number_of(&numbers, &item.to);
        let unread = || Scanned {
            path: item.to.clone(),
            sha1: None,
            title: plain_name(&item.to),
            ids: Vec::new(),
            curseforge: number,
        };
        if item.size > MAX_SCANNED_FILE {
            out.push(unread());
            continue;
        }
        let one = match (&item.from, archive.as_mut()) {
            (Origin::Zip(index), Some(archive)) => {
                archive.by_index(*index).ok().and_then(|entry| {
                    if item.size <= MAX_JAR {
                        let mut bytes = Vec::new();
                        entry.take(MAX_JAR).read_to_end(&mut bytes).ok()?;
                        Some(scanned_of(&item.to, &bytes, number))
                    } else {
                        Some(Scanned {
                            sha1: sha1_stream(entry.take(MAX_SCANNED_FILE)),
                            ..unread()
                        })
                    }
                })
            }
            (Origin::Path(p), _) => {
                // Not through a link that appeared since it was read.
                fs::symlink_metadata(p)
                    .ok()
                    .filter(fs::Metadata::is_file)
                    .and_then(|_| fs::File::open(p).ok())
                    .and_then(|file| {
                        if item.size <= MAX_JAR {
                            let mut bytes = Vec::new();
                            file.take(MAX_JAR).read_to_end(&mut bytes).ok()?;
                            Some(scanned_of(&item.to, &bytes, number))
                        } else {
                            Some(Scanned {
                                sha1: sha1_stream(file.take(MAX_SCANNED_FILE)),
                                ..unread()
                            })
                        }
                    })
            }
            _ => None,
        };
        out.push(one.unwrap_or_else(unread));
    }
    let remaining = MAX_SCANNED.saturating_sub(out.len());
    for file in picked
        .mrpack_files
        .iter()
        .filter(|f| counted(&f.path))
        .take(remaining)
    {
        out.push(Scanned {
            path: file.path.clone(),
            sha1: file.sha1.clone(),
            title: plain_name(&file.path),
            ids: Vec::new(),
            curseforge: None,
        });
    }
    out
}

/// What an installation remembers of being brought in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub schema_version: u64,
    /// `Found::format` of the source.
    pub from: String,
    pub at: i64,
    /// The player closed the band.
    #[serde(default)]
    pub closed: bool,
    /// What stayed in the other launcher.
    #[serde(default)]
    pub left: LeftCounts,
    /// The CurseForge numbers the CurseForge app named, by file name.
    #[serde(default)]
    pub curseforge: Vec<(String, u64)>,
}

/// [`LeftOut`] as the record keeps it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftCounts {
    pub skins: u64,
    pub launcher: u64,
    pub programs: u64,
    pub logs: u64,
    pub other: u64,
    #[serde(default)]
    pub client: u64,
}

impl From<LeftOut> for LeftCounts {
    fn from(l: LeftOut) -> Self {
        Self {
            skins: l.skins,
            launcher: l.launcher,
            programs: l.programs,
            logs: l.logs,
            other: l.other,
            client: l.client,
        }
    }
}

impl From<LeftCounts> for LeftOut {
    fn from(l: LeftCounts) -> Self {
        Self {
            skins: l.skins,
            launcher: l.launcher,
            programs: l.programs,
            logs: l.logs,
            other: l.other,
            client: l.client,
        }
    }
}

/// The formats a record may name.
const FORMATS: [&str; 17] = [
    "prism",
    "minecraft",
    "tlauncher",
    "atlauncher",
    "gdlauncher",
    "curseforge",
    "modrinth",
    "mrpack",
    "hmcl",
    "pcl",
    "lunar",
    "feather",
    "labymod",
    "badlion",
    "zalith",
    "fcl",
    "folder",
];

fn format_of(word: &str) -> Option<&'static str> {
    FORMATS.iter().copied().find(|f| *f == word)
}

/// Notes in the installation where it came from.
pub fn save_record(root: &DataRoot, id: InstanceId, picked: &Picked) -> LauncherResult<()> {
    let record = Record {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        from: picked.found.format.to_owned(),
        at: chrono::Utc::now().timestamp(),
        closed: false,
        left: picked.found.left.into(),
        curseforge: picked
            .profile
            .as_ref()
            .map(|k| k.curseforge.clone())
            .unwrap_or_default(),
    };
    crate::storage::document::save(&root.instance_dir(id).join(RECORD), &record, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving where the installation came from"))
}

/// The record of an installation brought in, unless it has none, it is
/// junk, or larger than it can be.
pub fn load_record(root: &DataRoot, id: InstanceId) -> Option<Record> {
    use crate::storage::document::{Loaded, load};
    let path = root.instance_dir(id).join(RECORD);
    if fs::symlink_metadata(&path).ok()?.len() > MAX_RECORD {
        return None;
    }
    match load::<Record>(&path, None) {
        Ok(Loaded::Valid(r) | Loaded::RecoveredFromBackup { value: r, .. })
            if format_of(&r.from).is_some() =>
        {
            Some(Record {
                curseforge: r
                    .curseforge
                    .into_iter()
                    .filter(|(name, n)| name.len() <= 255 && (1..=100_000_000).contains(n))
                    .take(MAX_NUMBERS)
                    .collect(),
                ..r
            })
        }
        _ => None,
    }
}

/// Closes the band: the record stays, closed.
pub fn close_record(root: &DataRoot, id: InstanceId) -> LauncherResult<()> {
    let Some(record) = load_record(root, id) else {
        return Ok(());
    };
    let record = Record {
        closed: true,
        ..record
    };
    crate::storage::document::save(&root.instance_dir(id).join(RECORD), &record, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving where the installation came from"))
}

/// The installation's mods, resource packs and shaders the launcher did not
/// install from the catalog, read; and how many there are in all.
pub fn scan_instance(
    installer: &content::Installer,
    root: &DataRoot,
    id: InstanceId,
    record: &Record,
) -> (u32, Vec<Scanned>) {
    let view = content::list(root, id);
    let items: Vec<&content::ContentItem> = view
        .items
        .iter()
        .filter(|i| !i.directory && counted(&i.path))
        .take(MAX_SCANNED)
        .collect();
    let total = u32::try_from(items.len()).unwrap_or(u32::MAX);
    let hashes: HashMap<String, String> = installer.unknown_files(root, id).into_iter().collect();
    let jars: HashMap<String, Vec<mod_meta::Manifest>> = installer
        .local_jars(root, id)
        .into_iter()
        .map(|j| (j.path, j.manifests))
        .collect();
    let numbers: HashMap<String, u64> = record.curseforge.iter().cloned().collect();
    let game = root.game_dir(id);
    let out = items
        .iter()
        .filter(|i| i.project_id.is_none())
        .map(|i| {
            let title = i
                .path
                .starts_with("mods/")
                .then(|| content::content_path(&game, &i.path).ok())
                .flatten()
                .filter(|p| {
                    fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.len() <= MAX_JAR)
                })
                .and_then(|p| fs::File::open(p).ok())
                .and_then(|f| jar_title(std::io::BufReader::new(f)))
                .unwrap_or_else(|| plain_name(&i.path));
            Scanned {
                path: i.path.clone(),
                sha1: hashes.get(&i.path).cloned(),
                title,
                ids: jars.get(&i.path).map(|m| own_ids(m)).unwrap_or_default(),
                curseforge: number_of(&numbers, &i.path),
            }
        })
        .collect();
    (total, out)
}

/// What became of a file the catalog did not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    /// Relative to the game folder.
    pub path: String,
    pub title: String,
    /// `harmful` (turned off), `other` (the catalog has the mod in another
    /// file: `offer`), `found` (being added and checked), `searching`,
    /// `not_catalog` (a known case) or `own`.
    pub state: &'static str,
    pub offer: Option<Replacement>,
}

/// The report: how many of the files the catalog knows, and the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    /// The launcher it came from (`Found::format`); the band names it.
    pub from: Option<&'static str>,
    pub known: u32,
    pub total: u32,
    pub missing: Vec<Missing>,
    /// More missing than are listed.
    pub more: u32,
    pub left: LeftOut,
    /// Whether the catalog was asked to look for what it lacks.
    pub looked: bool,
}

fn rank(state: &str) -> u8 {
    match state {
        "harmful" => 0,
        "other" => 1,
        "found" => 2,
        "searching" => 3,
        "not_catalog" => 4,
        _ => 5,
    }
}

/// Makes the report for files read. `deep`: also ask the catalog to look
/// for what it lacks and for each mod's ID (`target` says the game and the
/// loader); without, only what it knows is counted.
pub async fn build<C: Catalog>(
    catalog: &C,
    total: u32,
    files: &[Scanned],
    harmful: &HashSet<String>,
    target: Option<&Target>,
    deep: bool,
) -> LauncherResult<ImportReport> {
    let hashes: Vec<String> = files.iter().filter_map(|f| f.sha1.clone()).collect();
    let mut known: HashSet<String> = HashSet::new();
    for chunk in hashes.chunks(200) {
        known.extend(catalog.lookup(chunk).await?.into_iter().map(|f| f.hash));
    }
    let unknown: Vec<&Scanned> = files
        .iter()
        .filter(|f| f.sha1.as_ref().is_none_or(|h| !known.contains(h)))
        .collect();
    let mut states: HashMap<&str, FindState> = HashMap::new();
    let looked = deep && !unknown.is_empty();
    if looked {
        let ask: Vec<(String, Option<u64>)> = unknown
            .iter()
            .filter(|f| !harmful_of(f, harmful) && !f.ids.iter().any(|i| never_in_catalog(i)))
            .filter_map(|f| f.sha1.clone().map(|h| (h, f.curseforge)))
            .take(200)
            .collect();
        // Not answered (too many looks, offline): each is left as it is.
        for (hash, state) in catalog.find(&ask).await.unwrap_or_default() {
            if let Some(f) = unknown
                .iter()
                .find(|f| f.sha1.as_deref() == Some(hash.as_str()))
            {
                states.insert(f.path.as_str(), state);
            }
        }
    }
    let mut missing = Vec::new();
    let mut found_known = 0u32;
    let mut tried = 0usize;
    for file in &unknown {
        let state = if harmful_of(file, harmful) {
            "harmful"
        } else if file.ids.iter().any(|i| never_in_catalog(i)) {
            "not_catalog"
        } else {
            match states.get(file.path.as_str()) {
                Some(FindState::Known) => {
                    found_known += 1;
                    continue;
                }
                Some(FindState::Found) => "found",
                Some(FindState::Searching) => "searching",
                _ => "own",
            }
        };
        let mut offer = None;
        if deep
            && state == "own"
            && tried < MAX_REPLACEMENTS
            && let Some(target) = target
            && let Some(id) = file.ids.first()
        {
            tried += 1;
            offer = content::replacement(catalog, target, id).await;
        }
        missing.push(Missing {
            path: file.path.clone(),
            title: file.title.clone(),
            state: if offer.is_some() { "other" } else { state },
            offer,
        });
    }
    missing.sort_by(|a, b| {
        rank(a.state)
            .cmp(&rank(b.state))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    let more = missing.len().saturating_sub(MAX_MISSING);
    missing.truncate(MAX_MISSING);
    let unknown_count = u32::try_from(unknown.len()).unwrap_or(u32::MAX);
    Ok(ImportReport {
        from: None,
        known: total
            .saturating_sub(unknown_count)
            .saturating_add(found_known)
            .min(total),
        total,
        missing,
        more: u32::try_from(more).unwrap_or(u32::MAX),
        left: LeftOut::default(),
        looked,
    })
}

fn harmful_of(file: &Scanned, harmful: &HashSet<String>) -> bool {
    file.sha1.as_ref().is_some_and(|h| harmful.contains(h))
}

/// Whether a source's file is turned off when copied: the catalog holds it
/// back as harmful.
pub fn harmful_paths(files: &[Scanned], harmful: &HashSet<String>) -> Vec<String> {
    files
        .iter()
        .filter(|f| harmful_of(f, harmful) && f.path.starts_with("mods/"))
        .filter(|f| !f.path.ends_with(".disabled"))
        .map(|f| f.path.clone())
        .collect()
}

/// The record's launcher, as the report names it.
pub fn from_of(record: &Record) -> Option<&'static str> {
    format_of(&record.from)
}

#[cfg(test)]
pub(in crate::mods) fn title_for_test(raw: &str) -> String {
    clean_title(raw)
}

#[cfg(test)]
pub(in crate::mods) fn path_counted(path: &str) -> bool {
    counted(path)
}
