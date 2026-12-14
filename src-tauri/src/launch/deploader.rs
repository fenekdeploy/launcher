//! FalsePatternLib's dependency loader, which GTNH Lib carries: before a
//! lwjgl3ify installation starts, the lists it would read in the installation's mods
//! (`META-INF/<name>.json` with `"identifier": "falsepatternlib_dependencies"`) may
//! name only the libraries the launcher pinned and laid out. The game would refuse
//! anything else anyway, since the launcher turns the loader's downloads off; this
//! says so in plain words, before the game starts, instead of a Java error.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read as _};
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use sha1::Digest as _;
use sha2::Sha256;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::Sha1;

/// Jars looked through in each folder.
const MAX_JARS: usize = 2_000;
/// The largest jar opened.
const MAX_JAR: u64 = 1024 * 1024 * 1024;
/// Entries of one jar looked through.
const MAX_ENTRIES: usize = 50_000;
/// The largest list read; GTNH Lib's are under 1 KB.
const MAX_LIST: u64 = 64 * 1024;
/// Lists read in one jar.
const MAX_LISTS: usize = 16;
/// Requests read in one list.
const MAX_REQUESTS: usize = 256;
/// The longest jar name (four times this) and version word a dependency list may give.
const MAX_NAME_WORD: usize = 64;

/// The first request in the installation's mods that names a library the launcher
/// did not pin, as the start's error: the mod's file name and the library.
pub fn check(game_dir: &Path, java_major: u16) -> LauncherResult<()> {
    let libraries = crate::loader::lwjgl3ify::loader_libraries();
    let pinned: Vec<&str> = libraries.iter().map(|l| l.name.as_str()).collect();
    let mods = game_dir.join("mods");
    for folder in [mods.clone(), mods.join("1.7.10")] {
        if !fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten().take(MAX_JARS) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            // A plain file of a jar's size: a giant or odd one is not opened.
            if !name.to_ascii_lowercase().ends_with(".jar")
                || !entry.file_type().is_ok_and(|t| t.is_file())
                || entry.metadata().map_or(true, |m| m.len() > MAX_JAR)
            {
                continue;
            }
            if let Some(library) = requests(&entry.path(), java_major)
                .into_iter()
                .find(|r| !pinned.contains(&r.as_str()))
            {
                return Err(LauncherError::templated(
                    ErrorCode::InvalidInput,
                    "The mod {mod} needs the library {library}, which the launcher doesn’t have for lwjgl3ify. Remove {mod} from the mods folder, or turn off \"New Java 25 (lwjgl3ify)\" in the installation’s settings.",
                    crate::error::params([
                        ("mod", shown(&name).into()),
                        ("library", shown(&library).into()),
                    ]),
                ));
            }
        }
    }
    Ok(())
}

/// What a jar's lists ask the loader for on this Java, outside a development
/// environment: libraries and mods, as `group:artifact:version[:classifier]`. A jar
/// that cannot be read asks for nothing here (the game itself then decides).
fn requests(jar: &Path, java_major: u16) -> Vec<String> {
    let Ok(file) = fs::File::open(jar) else {
        return Vec::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut lists = 0;
    for index in 0..archive.len().min(MAX_ENTRIES) {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        let Ok(name) = entry.name().map(|n| n.into_owned()) else {
            continue;
        };
        let Some(stem) = name
            .strip_prefix("META-INF/")
            .and_then(|rest| rest.strip_suffix(".json"))
        else {
            continue;
        };
        if stem.is_empty()
            || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || entry.size() > MAX_LIST
        {
            continue;
        }
        lists += 1;
        if lists > MAX_LISTS {
            break;
        }
        let mut text = Vec::new();
        if entry
            .by_ref()
            .take(MAX_LIST + 1)
            .read_to_end(&mut text)
            .is_err()
            || text.len() as u64 > MAX_LIST
        {
            continue;
        }
        let Ok(list) = serde_json::from_slice::<Value>(&text) else {
            continue;
        };
        found.extend(list_requests(&list, java_major));
    }
    found
}

/// The requests of one list, as the loader reads it: lists for another Java are
/// skipped; `always` and `obf` scopes, client and common sides, of both
/// `dependencies` and `modDependencies`.
fn list_requests(list: &Value, java_major: u16) -> Vec<String> {
    if list["identifier"].as_str() != Some("falsepatternlib_dependencies") {
        return Vec::new();
    }
    let java = i64::from(java_major);
    if list["minJava"].as_i64().is_some_and(|min| min > java)
        || list["maxJava"].as_i64().is_some_and(|max| max < java)
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for group in ["dependencies", "modDependencies"] {
        for scope in ["always", "obf"] {
            for side in ["common", "client"] {
                for item in list[group][scope][side]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(MAX_REQUESTS)
                {
                    let artifact = item
                        .as_str()
                        .or_else(|| item["artifact"].as_str())
                        .unwrap_or("?");
                    out.push(artifact.to_owned());
                }
            }
        }
    }
    out
}

/// A name from a mod, shown in the error: printable, without direction marks or
/// invisible characters, so that two names cannot look alike, and at most 100
/// characters.
fn shown(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{00ad}'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2060}'..='\u{2069}'
                        | '\u{feff}'
                )
        })
        .take(100)
        .collect()
}

/// Largest legacy DepLoader jar downloaded into `mods/<game_version>/`.
const MAX_CODECHICKEN_JAR: usize = 32 * 1024 * 1024;
/// Largest `.sha1` sidecar read from ChickenBones' Maven.
const MAX_SHA1_BYTES: usize = 256;
/// Maximum transitive `dependencies.info` resolution passes.
const MAX_CODECHICKEN_PASSES: usize = 3;
/// Official ChickenBones Maven base URL hosting legacy `codechicken/` jars.
const CHICKENBONES_MAVEN_BASE: &str = "https://chickenbones.net/maven/";
/// Official ProjectRed Maven base URL hosting legacy `mrtjp/` jars (`MrTJPCore`,
/// `ForgeRelocation`, `ForgeRelocationFMP`).
const PROJECTRED_MAVEN_BASE: &str = "https://files.projectredwiki.com/maven/";
/// Declarative list of pinned legacy Forge dependencies whose original upstream
/// domains are permanently dead (fetched from our content-addressed mods CDN).
const LEGACY_DEPS_JSON: &str = include_str!("../../../shared/legacy-deps.json");

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyDepsFile {
    deps: Vec<PinnedLegacyDep>,
}

/// A pinned legacy Forge dependency declared in `shared/legacy-deps.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PinnedLegacyDep {
    game_version: String,
    artifact: String,
    version: String,
    file: String,
    url: String,
    size: u64,
    sha1: String,
    sha256: String,
    #[serde(default)]
    trigger_dep_artifact: Option<String>,
    #[serde(default)]
    trigger_classes: Vec<String>,
}

fn pinned_legacy_deps() -> &'static [PinnedLegacyDep] {
    static DEPS: OnceLock<Vec<PinnedLegacyDep>> = OnceLock::new();
    DEPS.get_or_init(|| {
        let parsed: LegacyDepsFile =
            serde_json::from_str(LEGACY_DEPS_JSON).expect("valid shared/legacy-deps.json");
        parsed.deps
    })
}

/// A dependency requested by a legacy Forge mod's `dependencies.info` that is
/// hosted on ChickenBones' Maven (including legacy `files.minecraftforge.net/maven`
/// URLs that now return HTTP 301/404 and corrupt the jar when Java 8's
/// `HttpURLConnection` writes the 17-byte redirect body to disk).
#[derive(Debug, Clone, PartialEq, Eq)]
struct CodeChickenDep {
    artifact: String,
    version: String,
    file: String,
    jar_url: String,
    sha1_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingLegacyDep {
    CodeChicken(CodeChickenDep),
    Pinned(PinnedLegacyDep),
}

impl PendingLegacyDep {
    fn artifact(&self) -> &str {
        match self {
            Self::CodeChicken(d) => &d.artifact,
            Self::Pinned(d) => &d.artifact,
        }
    }

    fn version(&self) -> &str {
        match self {
            Self::CodeChicken(d) => &d.version,
            Self::Pinned(d) => &d.version,
        }
    }

    fn file(&self) -> &str {
        match self {
            Self::CodeChicken(d) => &d.file,
            Self::Pinned(d) => &d.file,
        }
    }

    fn dedup_key(&self) -> &str {
        match self {
            Self::CodeChicken(d) => &d.jar_url,
            Self::Pinned(d) => &d.url,
        }
    }
}

/// Whether `game_version` is a legacy Minecraft release (`1.7.x` or `1.8.x`) whose
/// Forge mods use CodeChickenCore's `DepLoader` with Maven repositories hosted on
/// `chickenbones.net` or pinned dead-domain dependencies in `shared/legacy-deps.json`.
pub fn is_legacy_deploader_version(game_version: &str) -> bool {
    is_safe_segment(game_version)
        && (game_version == "1.8"
            || game_version.starts_with("1.7.")
            || game_version.starts_with("1.8.")
            || pinned_legacy_deps()
                .iter()
                .any(|d| d.game_version == game_version))
}

/// Pre-fetches missing, outdated, or corrupted legacy Forge dependency jars into
/// `mods/<game_version>/` before Forge 1.7/1.8 starts:
///
/// 1. `CodeChickenCore` / `ForgeMultipart` / `MrTJPCore` `DepLoader` jars from
///    `https://chickenbones.net/maven/` (verified by `.sha1` + valid ZIP), replacing
///    dead `files.minecraftforge.net/maven` redirects that corrupt jars under Java 8.
/// 2. Pinned dead-domain dependencies declared in `shared/legacy-deps.json`
///    (e.g. `bspkrsCore`, `Baubles` for Thaumcraft 4/5) fetched from our
///    content-addressed mods CDN (`cdn-mods.lapi.sh`) and verified by exact
///    size, SHA-1, SHA-256, and valid ZIP.
///
/// Placing the verified jar in `mods/<game_version>/` ahead of launch satisfies
/// legacy mods' startup checks cleanly without touching the JVM or failing
/// offline launches.
pub async fn prepare_legacy_deps(
    game_dir: &Path,
    game_version: &str,
    launcher_version: &str,
) -> usize {
    if !is_legacy_deploader_version(game_version) {
        return 0;
    }
    let mut placed = 0usize;
    let mut attempted = HashSet::new();
    let mut loader_client: Option<crate::net::PublicClient> = None;
    let mut mods_client: Option<crate::net::PublicClient> = None;

    for _ in 0..MAX_CODECHICKEN_PASSES {
        let dir = game_dir.to_path_buf();
        let ver = game_version.to_owned();
        let missing = tokio::task::spawn_blocking(move || find_missing_legacy_deps(&dir, &ver))
            .await
            .unwrap_or_default();

        let pending: Vec<PendingLegacyDep> = missing
            .into_iter()
            .filter(|d| attempted.insert(d.dedup_key().to_owned()))
            .collect();
        if pending.is_empty() {
            break;
        }

        let mut placed_this_pass = 0usize;
        for dep in pending {
            let bytes = match &dep {
                PendingLegacyDep::CodeChicken(cc) => {
                    let http = match loader_client.as_ref() {
                        Some(c) => c,
                        None => {
                            let Ok(built) = crate::net::PublicClient::new(
                                crate::net::SourcePolicy::ModLoaders,
                                launcher_version,
                            ) else {
                                continue;
                            };
                            loader_client.insert(built)
                        }
                    };
                    download_verified_codechicken(http, cc).await
                }
                PendingLegacyDep::Pinned(pin) => {
                    let http = match mods_client.as_ref() {
                        Some(c) => c,
                        None => {
                            let Ok(built) = crate::net::PublicClient::new(
                                crate::net::SourcePolicy::ModsCatalog,
                                launcher_version,
                            ) else {
                                continue;
                            };
                            mods_client.insert(built)
                        }
                    };
                    download_verified_pinned(http, pin).await
                }
            };
            let Some(bytes) = bytes else {
                continue;
            };
            let dir = game_dir.to_path_buf();
            let ver = game_version.to_owned();
            let dep_for_write = dep.clone();
            let wrote = tokio::task::spawn_blocking(move || {
                place_legacy_jar(
                    &dir,
                    &ver,
                    dep_for_write.artifact(),
                    dep_for_write.version(),
                    dep_for_write.file(),
                    &bytes,
                )
            })
            .await
            .unwrap_or(false);
            if wrote {
                placed += 1;
                placed_this_pass += 1;
            }
        }
        if placed_this_pass == 0 {
            break;
        }
    }

    placed
}

async fn download_verified_codechicken(
    client: &crate::net::PublicClient,
    dep: &CodeChickenDep,
) -> Option<Vec<u8>> {
    let sha1_url = url::Url::parse(&dep.sha1_url).ok()?;
    let (sha1_status, _, sha1_body) = client
        .fetch_bounded(&sha1_url, |r| r, MAX_SHA1_BYTES)
        .await
        .ok()?;
    if !sha1_status.is_success() {
        return None;
    }
    let expected = parse_sha1_sidecar(&sha1_body)?;

    let jar_url = url::Url::parse(&dep.jar_url).ok()?;
    let (jar_status, _, jar_body) = client
        .fetch_bounded(&jar_url, |r| r, MAX_CODECHICKEN_JAR)
        .await
        .ok()?;
    if !jar_status.is_success() {
        return None;
    }

    let actual = hex::encode(sha1::Sha1::digest(&jar_body));
    if !actual.eq_ignore_ascii_case(expected.as_str()) {
        return None;
    }
    if !is_valid_zip_bytes(&jar_body) {
        return None;
    }
    Some(jar_body)
}

async fn download_verified_pinned(
    client: &crate::net::PublicClient,
    dep: &PinnedLegacyDep,
) -> Option<Vec<u8>> {
    if dep.size == 0 || dep.size > MAX_CODECHICKEN_JAR as u64 {
        return None;
    }
    let url = url::Url::parse(&dep.url).ok()?;
    let (status, _, body) = client
        .fetch_bounded(&url, |r| r, MAX_CODECHICKEN_JAR)
        .await
        .ok()?;
    if !status.is_success() || body.len() as u64 != dep.size {
        return None;
    }
    let actual_sha1 = hex::encode(sha1::Sha1::digest(&body));
    if !actual_sha1.eq_ignore_ascii_case(&dep.sha1) {
        return None;
    }
    let actual_sha256 = hex::encode(Sha256::digest(&body));
    if !actual_sha256.eq_ignore_ascii_case(&dep.sha256) {
        return None;
    }
    if !is_valid_zip_bytes(&body) {
        return None;
    }
    Some(body)
}

fn parse_sha1_sidecar(body: &[u8]) -> Option<Sha1> {
    let text = std::str::from_utf8(body).ok()?;
    let token = text.split_whitespace().next()?;
    Sha1::parse(token).ok()
}

fn is_valid_zip_bytes(bytes: &[u8]) -> bool {
    if bytes.len() <= 22 || bytes.len() > MAX_CODECHICKEN_JAR {
        return false;
    }
    zip::ZipArchive::new(Cursor::new(bytes))
        .map(|a| !a.is_empty())
        .unwrap_or(false)
}

fn is_valid_zip_file(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() <= 22 || meta.len() > MAX_CODECHICKEN_JAR as u64 {
        return false;
    }
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    zip::ZipArchive::new(std::io::BufReader::new(file))
        .map(|a| !a.is_empty())
        .unwrap_or(false)
}

fn place_legacy_jar(
    game_dir: &Path,
    game_version: &str,
    dep_artifact: &str,
    dep_version: &str,
    dep_file: &str,
    bytes: &[u8],
) -> bool {
    if !is_safe_pinned_jar_name(dep_file) {
        return false;
    }
    let mods_dir = game_dir.join("mods");
    if !fs::symlink_metadata(&mods_dir).is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let version_dir = mods_dir.join(game_version);
    match fs::symlink_metadata(&version_dir) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return false,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if fs::create_dir(&version_dir).is_err() {
                return false;
            }
        }
        Err(_) => return false,
    }

    let dest = version_dir.join(dep_file);
    if let Ok(meta) = fs::symlink_metadata(&dest)
        && !meta.is_file()
    {
        return false;
    }
    if crate::storage::atomic::write(&dest, bytes).is_err() {
        return false;
    }

    // Remove superseded or corrupt jars of the same artifact in both `mods/<game_version>/`
    // and `mods/` so Forge does not see a stale copy alongside the newly placed jar.
    for folder in [&version_dir, &mods_dir] {
        if let Ok(entries) = fs::read_dir(folder) {
            for entry in entries.flatten().take(MAX_JARS) {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !entry.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                let path = entry.path();
                if path == dest {
                    continue;
                }
                let Some((artifact, version)) = parse_versioned_jar(&name) else {
                    continue;
                };
                if !artifact.eq_ignore_ascii_case(dep_artifact) {
                    continue;
                }
                if compare_version(&version, dep_version) == Ordering::Less
                    || !is_valid_zip_file(&path)
                {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }
    true
}

#[derive(Default)]
struct JarScan {
    codechicken: Vec<CodeChickenDep>,
    /// Any artifact requested in `dependencies.info` / `dependancies.info` (including
    /// dead upstream hosts), as `(artifact, optional_version)`.
    dep_artifacts: Vec<(String, Option<String>)>,
    /// Indices into `pinned_for_version` whose `trigger_classes` matched this jar.
    triggered_pinned: Vec<usize>,
}

fn find_missing_legacy_deps(game_dir: &Path, game_version: &str) -> Vec<PendingLegacyDep> {
    let mods = game_dir.join("mods");
    let version_dir = mods.join(game_version);
    let folders = [mods, version_dir];

    let pinned_for_version: Vec<&PinnedLegacyDep> = pinned_legacy_deps()
        .iter()
        .filter(|d| d.game_version == game_version && is_safe_pinned_jar_name(&d.file))
        .collect();

    let mut wanted_cc: HashMap<String, CodeChickenDep> = HashMap::new();
    let mut dep_requests: HashMap<String, Option<String>> = HashMap::new();
    let mut triggered_by_class: HashSet<usize> = HashSet::new();
    let mut existing_valid: HashMap<String, Vec<String>> = HashMap::new();

    for folder in &folders {
        if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten().take(MAX_JARS) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !name.to_ascii_lowercase().ends_with(".jar")
                || !entry.file_type().is_ok_and(|t| t.is_file())
                || entry.metadata().map_or(true, |m| m.len() > MAX_JAR)
            {
                continue;
            }
            let path = entry.path();
            if let Some((artifact, version)) = parse_versioned_jar(&name)
                && is_valid_zip_file(&path)
            {
                existing_valid
                    .entry(artifact.to_ascii_lowercase())
                    .or_default()
                    .push(version);
            }
            let scan = scan_legacy_mod_jar(&path, game_version, &pinned_for_version);
            for dep in scan.codechicken {
                let key = dep.artifact.to_ascii_lowercase();
                let replace = wanted_cc.get(&key).is_none_or(|cur| {
                    compare_version(&dep.version, &cur.version) == Ordering::Greater
                });
                if replace {
                    wanted_cc.insert(key, dep);
                }
            }
            for (artifact, version) in scan.dep_artifacts {
                let key = artifact.to_ascii_lowercase();
                match (dep_requests.get(&key), version) {
                    (None, v) => {
                        dep_requests.insert(key, v);
                    }
                    (Some(None), Some(v)) => {
                        dep_requests.insert(key, Some(v));
                    }
                    (Some(Some(cur)), Some(v)) if compare_version(&v, cur) == Ordering::Greater => {
                        dep_requests.insert(key, Some(v));
                    }
                    _ => {}
                }
            }
            triggered_by_class.extend(scan.triggered_pinned);
        }
    }

    let is_satisfied = |artifact: &str, min_version: &str| -> bool {
        existing_valid
            .get(&artifact.to_ascii_lowercase())
            .is_some_and(|versions| {
                versions
                    .iter()
                    .any(|v| compare_version(v, min_version) != Ordering::Less)
            })
    };

    let mut missing: Vec<PendingLegacyDep> = Vec::new();
    let mut handled_artifacts: HashSet<String> = HashSet::new();

    for (key, dep) in wanted_cc {
        handled_artifacts.insert(key);
        if !is_satisfied(&dep.artifact, &dep.version) {
            missing.push(PendingLegacyDep::CodeChicken(dep));
        }
    }

    for (idx, pinned) in pinned_for_version.iter().enumerate() {
        let key = pinned.artifact.to_ascii_lowercase();
        if handled_artifacts.contains(&key) {
            continue;
        }
        let class_matched = triggered_by_class.contains(&idx);
        let dep_req = pinned
            .trigger_dep_artifact
            .as_deref()
            .and_then(|trigger| dep_requests.get(&trigger.to_ascii_lowercase()));

        let min_required = if class_matched {
            pinned.version.as_str()
        } else if let Some(req_ver) = dep_req {
            if let Some(rv) = req_ver.as_deref() {
                if compare_version(rv, &pinned.version) == Ordering::Greater {
                    // The mod asks for a newer version than our pinned copy.
                    continue;
                }
                rv
            } else {
                pinned.version.as_str()
            }
        } else {
            continue;
        };

        if !is_satisfied(&pinned.artifact, min_required) {
            handled_artifacts.insert(key);
            missing.push(PendingLegacyDep::Pinned((*pinned).clone()));
        }
    }

    missing.sort_by(|a, b| {
        a.artifact()
            .to_ascii_lowercase()
            .cmp(&b.artifact().to_ascii_lowercase())
            .then_with(|| a.file().cmp(b.file()))
    });
    missing
}

fn scan_legacy_mod_jar(
    jar: &Path,
    game_version: &str,
    pinned_for_version: &[&PinnedLegacyDep],
) -> JarScan {
    let mut out = JarScan::default();
    let Ok(file) = fs::File::open(jar) else {
        return out;
    };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return out;
    };
    for entry_name in ["dependencies.info", "dependancies.info"] {
        let Ok(mut entry) = archive.by_name(entry_name) else {
            continue;
        };
        if entry.size() > MAX_LIST {
            continue;
        }
        let mut text = Vec::new();
        if entry
            .by_ref()
            .take(MAX_LIST + 1)
            .read_to_end(&mut text)
            .is_err()
            || text.len() as u64 > MAX_LIST
        {
            continue;
        }
        let Ok(json) = serde_json::from_slice::<Value>(&text) else {
            continue;
        };
        parse_dep_info_json(&json, game_version, &mut out);
    }
    for (idx, pinned) in pinned_for_version.iter().enumerate() {
        if pinned
            .trigger_classes
            .iter()
            .any(|class_path| archive.by_name(class_path).is_ok())
        {
            out.triggered_pinned.push(idx);
        }
    }
    out
}

fn parse_dep_info_json(value: &Value, game_version: &str, out: &mut JarScan) {
    match value {
        Value::Array(items) => {
            for item in items.iter().take(MAX_REQUESTS) {
                parse_dep_info_object(item, game_version, out);
            }
        }
        Value::Object(_) => {
            parse_dep_info_object(value, game_version, out);
        }
        _ => {}
    }
}

fn parse_dep_info_object(value: &Value, game_version: &str, out: &mut JarScan) {
    let Some(obj) = value.as_object() else {
        return;
    };
    if let Some(mc) = obj.get("mcversion").and_then(Value::as_str)
        && mc != game_version
    {
        return;
    }
    let Some(raw_file) = obj.get("file").and_then(Value::as_str) else {
        return;
    };
    // A jar's name and the words put into it stay short, so a long `version` cannot grow
    // the name many times over.
    if raw_file.trim().len() > MAX_NAME_WORD * 4
        || ["mcversion", "version"].iter().any(|k| {
            obj.get(*k)
                .and_then(Value::as_str)
                .is_some_and(|w| w.len() > MAX_NAME_WORD)
        })
    {
        return;
    }
    let mut file = raw_file.trim().to_owned();
    if file.contains("@MCVERSION@") {
        let mc = obj
            .get("mcversion")
            .and_then(Value::as_str)
            .unwrap_or(game_version);
        file = file.replace("@MCVERSION@", mc);
    }
    if file.contains("@VERSION@")
        && let Some(ver) = obj.get("version").and_then(Value::as_str)
    {
        file = file.replace("@VERSION@", ver);
    }

    if let Some((artifact, version)) = parse_versioned_jar(&file) {
        out.dep_artifacts.push((artifact, Some(version)));
    } else if let Some(artifact) = parse_artifact_prefix(&file) {
        out.dep_artifacts.push((artifact, None));
    }

    let Some(repo_raw) = obj.get("repo").and_then(Value::as_str) else {
        return;
    };
    if !is_safe_jar_name(&file) {
        return;
    }
    let Some(repo_base) = rewrite_codechicken_repo(repo_raw) else {
        return;
    };
    let Some((artifact, version)) = parse_versioned_jar(&file) else {
        return;
    };
    let jar_url = format!("{repo_base}/{file}");
    let sha1_url = format!("{jar_url}.sha1");
    out.codechicken.push(CodeChickenDep {
        artifact,
        version,
        file,
        jar_url,
        sha1_url,
    });
}

fn rewrite_codechicken_repo(repo: &str) -> Option<String> {
    let trimmed = repo.trim().trim_end_matches('/');
    let rest = [
        "http://files.minecraftforge.net/maven/",
        "https://files.minecraftforge.net/maven/",
        "http://chickenbones.net/maven/",
        "https://chickenbones.net/maven/",
        "http://files.projectredwiki.com/maven/",
        "https://files.projectredwiki.com/maven/",
    ]
    .iter()
    .find_map(|prefix| trimmed.strip_prefix(prefix))?;

    let base = if rest.starts_with("codechicken/") {
        CHICKENBONES_MAVEN_BASE
    } else if rest.starts_with("mrtjp/") {
        PROJECTRED_MAVEN_BASE
    } else {
        return None;
    };
    let segments: Vec<&str> = rest.split('/').collect();
    if !(2..=4).contains(&segments.len()) || !segments.iter().all(|s| is_safe_segment(s)) {
        return None;
    }
    Some(format!("{base}{rest}"))
}

fn is_safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

fn is_safe_jar_name(name: &str) -> bool {
    is_safe_segment(name)
        && !name.starts_with('.')
        && !name.contains("..")
        && name.to_ascii_lowercase().ends_with(".jar")
}

/// Validates a local jar filename placed into `mods/<game_version>/`. Allows
/// `[` and `]` for legacy Forge names like `[1.7.10]bspkrsCore-universal-6.16.jar`
/// while still forbidding path separators, traversal, spaces, and control bytes.
fn is_safe_pinned_jar_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && !name.contains("..")
        && name.to_ascii_lowercase().ends_with(".jar")
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+' | b'[' | b']')
        })
}

fn strip_leading_bracket_tag(filename: &str) -> &str {
    if let Some(rest) = filename.strip_prefix('[')
        && let Some((_, tail)) = rest.split_once(']')
        && !tail.is_empty()
    {
        return tail.trim_start_matches(['-', '_', ' ']);
    }
    filename
}

fn parse_artifact_prefix(filename: &str) -> Option<String> {
    let clean = strip_leading_bracket_tag(filename);
    let prefix: String = clean
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!prefix.is_empty()).then_some(prefix)
}

/// Matches CodeChickenCore `DepLoader.VersionedFile`'s default filename pattern
/// `(\w+).*?([\d\.]+)[-\w]*\.[^\d]+` (after stripping an optional leading `[mcversion]`
/// bracket tag like `[1.7.10]bspkrsCore-universal-6.16.jar`) to extract
/// `(artifact_name, version)`.
fn parse_versioned_jar(filename: &str) -> Option<(String, String)> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let re = PATTERN.get_or_init(|| {
        Regex::new(r"^([A-Za-z0-9_]+).*?([\d.]+)[-A-Za-z0-9_]*\.[^\d]+$").expect("valid regex")
    });
    let clean = strip_leading_bracket_tag(filename);
    let caps = re.captures(clean)?;
    Some((caps[1].to_owned(), caps[2].to_owned()))
}

fn compare_version(a: &str, b: &str) -> Ordering {
    let mut parts_a = a.split('.');
    let mut parts_b = b.split('.');
    loop {
        match (parts_a.next(), parts_b.next()) {
            (None, None) => return Ordering::Equal,
            (Some(pa), Some(pb)) => {
                let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    _ => pa.cmp(pb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(pa), None) => {
                if pa.parse::<u64>().ok() != Some(0) {
                    return Ordering::Greater;
                }
            }
            (None, Some(pb)) => {
                if pb.parse::<u64>().ok() != Some(0) {
                    return Ordering::Less;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use serde_json::json;

    use super::*;

    fn jar(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    fn list(deps: Value) -> Vec<u8> {
        let mut list = json!({ "identifier": "falsepatternlib_dependencies" });
        for (key, value) in deps.as_object().unwrap() {
            list[key] = value.clone();
        }
        list.to_string().into_bytes()
    }

    #[test]
    fn gtnh_lib_s_own_lists_name_only_pinned_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        let pinned = |n: &str| json!({ "always": { "common": [n] } });
        jar(
            &mods.join("GTNHLib-0.12.4.jar"),
            &[
                (
                    "META-INF/gtnhlib_deps.json",
                    list(json!({ "dependencies": {
                        "always": { "common": [
                            "it.unimi.dsi:fastutil:8.5.18",
                            "org.joml:joml:1.10.8",
                            "com.mojang:brigadier:1.0.18",
                        ], "client": [], "server": [] }
                    }})),
                ),
                (
                    "META-INF/gtnhlib_deps17.json",
                    list(json!({ "minJava": 17, "dependencies": pinned(
                        "xyz.wagyourtail.jvmdowngrader:jvmdowngrader-java-api:1.3.5:downgraded-17"
                    )})),
                ),
                (
                    "META-INF/gtnhlib_deps8.json",
                    list(json!({ "maxJava": 16, "dependencies": pinned(
                        "xyz.wagyourtail.jvmdowngrader:jvmdowngrader-java-api:1.3.5:downgraded-8"
                    )})),
                ),
                ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec()),
            ],
        );
        check(dir.path(), 25).unwrap();
        // On Java 8 its other list asks for a build the launcher does not keep.
        assert!(check(dir.path(), 8).is_err());
    }

    #[test]
    fn a_mod_asking_for_another_library_is_named_before_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mods/1.7.10");
        fs::create_dir_all(&folder).unwrap();
        jar(
            &folder.join("Other\u{202e}\u{200b}\u{feff}\u{ad}Mod.jar"),
            &[(
                "META-INF/other.json",
                list(json!({ "modDependencies": { "obf": { "client": [
                    { "modid": "x", "artifact": "com.example:payload:1.0" }
                ] } } })),
            )],
        );
        let error = check(dir.path(), 25).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert!(error.message.contains("OtherMod.jar"), "{}", error.message);
        assert!(error.message.contains("com.example:payload:1.0"));
        for hidden in ['\u{202e}', '\u{200b}', '\u{feff}', '\u{ad}'] {
            assert!(!error.message.contains(hidden));
        }
    }

    #[test]
    fn a_dependency_list_cannot_grow_a_jar_name() {
        let mut out = JarScan::default();
        let long = "1".repeat(MAX_NAME_WORD + 1);
        let many = "@VERSION@".repeat(30);
        for item in [
            json!({ "file": format!("a-{many}.jar"), "version": "1.0", "repo": "https://chickenbones.net/maven/" }),
            json!({ "file": "a-@VERSION@.jar", "version": long, "repo": "https://chickenbones.net/maven/" }),
            json!({ "file": "a-@MCVERSION@.jar", "mcversion": long, "repo": "https://chickenbones.net/maven/" }),
        ] {
            parse_dep_info_object(&item, "1.7.10", &mut out);
        }
        assert!(out.dep_artifacts.is_empty(), "{:?}", out.dep_artifacts);
    }

    #[test]
    fn other_files_and_junk_ask_for_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        let other = list(json!({ "dependencies": { "always": { "common": ["a:b:1"] } } }));
        // Not the loader's list, a dev-only scope, a server side, a list in a
        // subfolder or outside META-INF, an oversized list, junk and a non-jar.
        jar(
            &mods.join("a.jar"),
            &[
                (
                    "META-INF/mods.json",
                    json!({ "identifier": "other", "dependencies": {} })
                        .to_string()
                        .into_bytes(),
                ),
                (
                    "META-INF/dev.json",
                    list(json!({ "dependencies": { "dev": { "common": ["a:b:1"] } } })),
                ),
                (
                    "META-INF/server.json",
                    list(json!({ "dependencies": { "always": { "server": ["a:b:1"] } } })),
                ),
                ("META-INF/sub/x.json", other.clone()),
                ("x.json", other.clone()),
                ("META-INF/big.json", [b' '; 70 * 1024].to_vec()),
                ("META-INF/junk.json", b"{ not json".to_vec()),
            ],
        );
        fs::write(mods.join("broken.jar"), b"not a zip").unwrap();
        fs::write(mods.join("list.json"), &other).unwrap();
        check(dir.path(), 25).unwrap();
        // A jar that is a link is not read.
        #[cfg(unix)]
        {
            let elsewhere = dir.path().join("elsewhere.jar");
            jar(&elsewhere, &[("META-INF/x.json", other)]);
            std::os::unix::fs::symlink(&elsewhere, mods.join("linked.jar")).unwrap();
            check(dir.path(), 25).unwrap();
        }
        // No mods folder at all.
        check(&dir.path().join("none"), 25).unwrap();
    }

    #[test]
    fn codechicken_repo_rewrite_allows_only_known_maven_groups() {
        assert_eq!(
            rewrite_codechicken_repo(
                "http://files.minecraftforge.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.138/"
            )
            .as_deref(),
            Some("https://chickenbones.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.138")
        );
        assert_eq!(
            rewrite_codechicken_repo(
                "https://files.minecraftforge.net/maven/mrtjp/MrTJPCore/1.7.10-1.1.0.33"
            )
            .as_deref(),
            Some("https://files.projectredwiki.com/maven/mrtjp/MrTJPCore/1.7.10-1.1.0.33")
        );
        assert_eq!(
            rewrite_codechicken_repo(
                "http://files.projectredwiki.com/maven/mrtjp/MrTJPCore/1.7.10-1.1.0.33/"
            )
            .as_deref(),
            Some("https://files.projectredwiki.com/maven/mrtjp/MrTJPCore/1.7.10-1.1.0.33")
        );
        assert_eq!(
            rewrite_codechicken_repo(
                "http://files.projectredwiki.com/maven/mrtjp/ForgeRelocation/1.7.10-0.0.1.4/"
            )
            .as_deref(),
            Some("https://files.projectredwiki.com/maven/mrtjp/ForgeRelocation/1.7.10-0.0.1.4")
        );
        assert_eq!(
            rewrite_codechicken_repo(
                "http://chickenbones.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.141/"
            )
            .as_deref(),
            Some("https://chickenbones.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.141")
        );
        // Reject other hosts, other Maven groups, traversal, and query strings.
        assert!(
            rewrite_codechicken_repo("http://files.minecraftforge.net/maven/net/minecraftforge/x")
                .is_none()
        );
        assert!(
            rewrite_codechicken_repo("http://files.minecraftforge.net/CodeChickenLib/").is_none()
        );
        assert!(
            rewrite_codechicken_repo("http://files.minecraftforge.net/maven/codechicken/../evil")
                .is_none()
        );
        assert!(
            rewrite_codechicken_repo(
                "http://chickenbones.net/maven/codechicken/CodeChickenLib/1.7.10?x=1"
            )
            .is_none()
        );
        assert!(rewrite_codechicken_repo("https://example.com/maven/codechicken/x/1").is_none());
    }

    #[test]
    fn codechicken_picks_highest_version_and_repairs_corrupt_jar() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        let v_mods = mods.join("1.7.10");
        fs::create_dir_all(&v_mods).unwrap();

        // CodeChickenCore asks for 1.1.1.99, ForgeMultipart asks for 1.1.3.127.
        jar(
            &mods.join("CodeChickenCore-1.7.10-1.0.4.35-universal.jar"),
            &[(
                "dependencies.info",
                json!({
                    "repo": "http://files.minecraftforge.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.1.99/",
                    "file": "CodeChickenLib-1.7.10-1.1.1.99-universal.jar",
                    "coreLib": true
                })
                .to_string()
                .into_bytes(),
            )],
        );
        jar(
            &mods.join("ForgeMultipart-1.7.10-1.1.2.331-universal.jar"),
            &[(
                "dependencies.info",
                json!([
                    {
                        "repo": "http://files.minecraftforge.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.127/",
                        "file": "CodeChickenLib-1.7.10-1.1.3.127-universal.jar"
                    },
                    {
                        "repo": "http://files.minecraftforge.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.127/",
                        "file": "../../evil.jar"
                    }
                ])
                .to_string()
                .into_bytes(),
            )],
        );
        // Bundled older valid jar does not satisfy 1.1.3.127.
        jar(
            &v_mods.join("CodeChickenLib-1.7.10-1.1.1.99-universal.jar"),
            &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec())],
        );
        // A previously truncated 17-byte redirect body for 1.1.3.127 must not satisfy it either.
        fs::write(
            v_mods.join("CodeChickenLib-1.7.10-1.1.3.127-universal.jar"),
            b"Moved Permanently",
        )
        .unwrap();

        let missing = find_missing_legacy_deps(dir.path(), "1.7.10");
        assert_eq!(missing.len(), 1);
        let PendingLegacyDep::CodeChicken(cc) = &missing[0] else {
            panic!("expected CodeChickenDep, got {:?}", missing[0]);
        };
        assert_eq!(cc.artifact, "CodeChickenLib");
        assert_eq!(cc.version, "1.1.3.127");
        assert_eq!(
            cc.jar_url,
            "https://chickenbones.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.127/CodeChickenLib-1.7.10-1.1.3.127-universal.jar"
        );
        assert_eq!(
            cc.sha1_url,
            "https://chickenbones.net/maven/codechicken/CodeChickenLib/1.7.10-1.1.3.127/CodeChickenLib-1.7.10-1.1.3.127-universal.jar.sha1"
        );

        // Place a valid replacement jar; older 1.1.1.99 is removed, unrelated jars stay,
        // and the dependency is now satisfied.
        jar(
            &v_mods.join("Baubles-1.7.10-1.0.1.10.jar"),
            &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec())],
        );
        let tmp_valid = dir.path().join("valid.jar");
        jar(
            &tmp_valid,
            &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec())],
        );
        let valid_bytes = fs::read(&tmp_valid).unwrap();
        assert!(place_legacy_jar(
            dir.path(),
            "1.7.10",
            cc.artifact.as_str(),
            cc.version.as_str(),
            cc.file.as_str(),
            &valid_bytes
        ));
        assert!(
            v_mods
                .join("CodeChickenLib-1.7.10-1.1.3.127-universal.jar")
                .is_file()
        );
        assert!(
            !v_mods
                .join("CodeChickenLib-1.7.10-1.1.1.99-universal.jar")
                .exists()
        );
        assert!(v_mods.join("Baubles-1.7.10-1.0.1.10.jar").is_file());
        assert!(find_missing_legacy_deps(dir.path(), "1.7.10").is_empty());
    }

    #[test]
    fn codechicken_helpers_validate_versions_and_sha1() {
        assert!(is_legacy_deploader_version("1.7.10"));
        assert!(is_legacy_deploader_version("1.7.2"));
        assert!(is_legacy_deploader_version("1.8"));
        assert!(is_legacy_deploader_version("1.8.9"));
        assert!(!is_legacy_deploader_version("1.12.2"));
        assert!(!is_legacy_deploader_version("1.6.4"));
        assert!(!is_legacy_deploader_version("../1.7.10"));

        assert_eq!(compare_version("1.1.3.138", "1.1.3.136"), Ordering::Greater);
        assert_eq!(compare_version("1.1.3.127", "1.1.1.99"), Ordering::Greater);
        assert_eq!(compare_version("1.2.0.345", "1.1.2.331"), Ordering::Greater);
        assert_eq!(compare_version("1.1.3.138", "1.1.3.138"), Ordering::Equal);
        assert_eq!(compare_version("6.16", "6.15"), Ordering::Greater);

        assert_eq!(
            parse_versioned_jar("[1.7.10]bspkrsCore-universal-6.16.jar"),
            Some(("bspkrsCore".to_owned(), "6.16".to_owned()))
        );
        assert_eq!(
            parse_versioned_jar("Baubles-1.7.10-1.0.1.10.jar"),
            Some(("Baubles".to_owned(), "1.0.1.10".to_owned()))
        );
        assert_eq!(
            parse_versioned_jar("Baubles-1.8.9-1.1.3.0.jar"),
            Some(("Baubles".to_owned(), "1.1.3.0".to_owned()))
        );

        assert!(
            parse_sha1_sidecar(b"e7375c9cd5c39dae10cda636e2fd39bab797d017  file.jar\n").is_some()
        );
        assert!(parse_sha1_sidecar(b"not-a-sha1").is_none());
    }

    #[test]
    fn shared_legacy_deps_manifest_entries_are_strictly_pinned() {
        let deps = pinned_legacy_deps();
        assert!(deps.len() >= 3);
        for dep in deps {
            assert!(is_safe_segment(&dep.game_version), "{}", dep.game_version);
            assert!(is_safe_pinned_jar_name(&dep.file), "{}", dep.file);
            assert!(dep.size > 22 && dep.size <= MAX_CODECHICKEN_JAR as u64);
            assert_eq!(dep.sha1.len(), 40, "{}", dep.file);
            assert!(dep.sha1.bytes().all(|b| b.is_ascii_hexdigit()));
            assert_eq!(dep.sha256.len(), 64, "{}", dep.file);
            assert!(dep.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            let url = url::Url::parse(&dep.url).expect("valid pinned url");
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.host_str(), Some(crate::mods::CDN_HOST));
            assert!(
                url.path().ends_with(&dep.sha256),
                "content-addressed URL should match sha256: {}",
                dep.url
            );
            assert!(
                dep.trigger_dep_artifact.is_some() || !dep.trigger_classes.is_empty(),
                "pinned dep must declare at least one trigger: {}",
                dep.file
            );
            let parsed = parse_versioned_jar(&dep.file).expect("versioned filename");
            assert!(parsed.0.eq_ignore_ascii_case(&dep.artifact));
            assert_eq!(parsed.1, dep.version);
        }
    }

    #[test]
    fn pinned_legacy_deps_resolve_bspkrscore_and_thaumcraft_baubles() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        let v17 = mods.join("1.7.10");
        fs::create_dir_all(&v17).unwrap();

        // 1.7.10: StartingInventory asks for bspkrsCore from dead bspk.rs +
        // Thaumcraft 4 embeds its custom DepLoader class for Baubles.
        jar(
            &mods.join("[1.7.10]StartingInventory-universal-1.7.10.r03.jar"),
            &[(
                "dependancies.info",
                json!({
                    "repo": "http://bspk.rs/MC/bspkrsCore",
                    "file": "[1.7.10]bspkrsCore-universal-6.15.jar",
                    "class": "bspkrs.util.CommonUtils"
                })
                .to_string()
                .into_bytes(),
            )],
        );
        jar(
            &mods.join("Thaumcraft-1.7.10-4.2.3.5.jar"),
            &[(
                "thaumcraft/codechicken/core/launch/DepLoader.class",
                b"bytecode".to_vec(),
            )],
        );
        // A corrupt/truncated bspkrsCore jar must not satisfy the dependency.
        fs::write(v17.join("[1.7.10]bspkrsCore-universal-6.15.jar"), b"404").unwrap();

        let missing = find_missing_legacy_deps(dir.path(), "1.7.10");
        assert_eq!(missing.len(), 2);
        assert!(matches!(
            &missing[0],
            PendingLegacyDep::Pinned(p) if p.artifact == "Baubles" && p.version == "1.0.1.10"
        ));
        assert!(matches!(
            &missing[1],
            PendingLegacyDep::Pinned(p) if p.artifact == "bspkrsCore" && p.version == "6.16"
        ));

        // Placing valid jars satisfies both and cleans up the corrupt 6.15 file.
        let tmp_valid = dir.path().join("valid.jar");
        jar(
            &tmp_valid,
            &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec())],
        );
        let valid_bytes = fs::read(&tmp_valid).unwrap();
        for dep in &missing {
            assert!(place_legacy_jar(
                dir.path(),
                "1.7.10",
                dep.artifact(),
                dep.version(),
                dep.file(),
                &valid_bytes
            ));
        }
        assert!(
            !v17.join("[1.7.10]bspkrsCore-universal-6.15.jar").exists(),
            "corrupt older jar should be removed"
        );
        assert!(v17.join("[1.7.10]bspkrsCore-universal-6.16.jar").is_file());
        assert!(v17.join("Baubles-1.7.10-1.0.1.10.jar").is_file());
        assert!(find_missing_legacy_deps(dir.path(), "1.7.10").is_empty());

        // 1.8.9: Thaumcraft 5 triggers Baubles 1.1.3.0 via ThaumcraftLoader.class.
        let dir18 = tempfile::tempdir().unwrap();
        let mods18 = dir18.path().join("mods");
        fs::create_dir_all(&mods18).unwrap();
        jar(
            &mods18.join("Thaumcraft-1.8.9-5.2.4.jar"),
            &[(
                "thaumcraft/loader/ThaumcraftLoader.class",
                b"bytecode".to_vec(),
            )],
        );
        let missing18 = find_missing_legacy_deps(dir18.path(), "1.8.9");
        assert_eq!(missing18.len(), 1);
        assert!(matches!(
            &missing18[0],
            PendingLegacyDep::Pinned(p)
                if p.artifact == "Baubles" && p.file == "Baubles-1.8.9-1.1.3.0.jar"
        ));
    }

    #[test]
    fn projectred_dep_resolves_to_projectredwiki_and_cleans_stale_mods_jar() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();

        jar(
            &mods.join("ProjectRed-1.7.10-4.7.0pre12.95-Base.jar"),
            &[(
                "dependancies.info",
                json!([{
                    "repo": "http://files.projectredwiki.com/maven/mrtjp/MrTJPCore/1.7.10-1.1.0.33/",
                    "file": "MrTJPCore-1.7.10-1.1.0.33-universal.jar",
                    "class": "mrtjp.core.handler.MrTJPCoreMod"
                }])
                .to_string()
                .into_bytes(),
            )],
        );
        jar(
            &mods.join("MrTJPCore-1.7.10-1.1.0.32-universal.jar"),
            &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec())],
        );

        let missing = find_missing_legacy_deps(dir.path(), "1.7.10");
        assert_eq!(missing.len(), 1);
        let PendingLegacyDep::CodeChicken(dep) = &missing[0] else {
            panic!("expected CodeChickenDep, got {:?}", missing[0]);
        };
        assert_eq!(dep.artifact, "MrTJPCore");
        assert_eq!(dep.version, "1.1.0.33");
        assert_eq!(
            dep.jar_url,
            "https://files.projectredwiki.com/maven/mrtjp/MrTJPCore/1.7.10-1.1.0.33/MrTJPCore-1.7.10-1.1.0.33-universal.jar"
        );
        assert_eq!(
            dep.sha1_url,
            "https://files.projectredwiki.com/maven/mrtjp/MrTJPCore/1.7.10-1.1.0.33/MrTJPCore-1.7.10-1.1.0.33-universal.jar.sha1"
        );

        let tmp_valid = dir.path().join("valid.jar");
        jar(
            &tmp_valid,
            &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec())],
        );
        let valid_bytes = fs::read(&tmp_valid).unwrap();
        assert!(place_legacy_jar(
            dir.path(),
            "1.7.10",
            &dep.artifact,
            &dep.version,
            &dep.file,
            &valid_bytes
        ));
        assert!(
            !mods
                .join("MrTJPCore-1.7.10-1.1.0.32-universal.jar")
                .exists(),
            "older jar in top-level mods/ should be removed"
        );
        assert!(
            mods.join("1.7.10")
                .join("MrTJPCore-1.7.10-1.1.0.33-universal.jar")
                .is_file()
        );
        assert!(find_missing_legacy_deps(dir.path(), "1.7.10").is_empty());
    }
}
