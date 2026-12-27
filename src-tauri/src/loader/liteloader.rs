//! LiteLoader: light `.litemod` mods for game versions 1.5.2 to 1.12.2.
//!
//! LiteLoader stopped in 2017. Its version list (`dl.liteloader.com`) is frozen
//! and names its files by MD5 only, so the launcher does not read it: the
//! builds it installs are pinned in `shared/liteloader.json` by their SHA-1,
//! SHA-256 and size, with the libraries each one needs. Nothing newer is looked
//! up, and a build added to the list goes to the security review first.
//!
//! The game starts through LaunchWrapper with LiteLoader's tweaker, the way
//! LiteLoader's own installer set it up. Next to Forge, LiteLoader is not a
//! loader of its own: its jar goes into `mods`, where Forge loads it by the
//! `TweakClass` of its manifest.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde::Deserialize;

use super::coordinate::Coordinate;
use super::manifest::{LoaderLibrary, LoaderManifest, not_for_game};
use super::meta::LoaderVersion;
use super::{LoaderKind, valid_version};
use crate::error::{LauncherError, LauncherResult};
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::paths::{DataRoot, Sha1};

/// The Maven group and artifact the launcher files LiteLoader's jar under.
const LIBRARY: &str = "com.mumfrey:liteloader";
const LIST: &str = include_str!("../../../shared/liteloader.json");
const MAIN_CLASS: &str = "net.minecraft.launchwrapper.Launch";
const TWEAK_CLASS: &str = "com.mumfrey.liteloader.launch.LiteLoaderTweaker";
const SNAPSHOT_BASE: &str =
    "https://repo.mumfrey.com/content/repositories/snapshots/com/mumfrey/liteloader/";
const RELEASE_BASE: &str = "https://dl.liteloader.com/versions/com/mumfrey/liteloader/";
const LIBRARY_REPOS: &[&str] = &[
    "https://libraries.minecraft.net",
    "https://repo.maven.apache.org/maven2",
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct List {
    #[serde(default, rename = "_comment")]
    _comment: Vec<String>,
    main_class: String,
    tweak_class: String,
    builds: Vec<Build>,
    libraries: std::collections::BTreeMap<String, Library>,
}

/// One pinned LiteLoader build.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub game: String,
    /// The id to install: `1.7.10_04`, or `1.12.2-SNAPSHOT` for a build that was
    /// only ever published as a snapshot.
    pub version: String,
    pub snapshot: bool,
    pub url: String,
    pub size: u64,
    pub sha1: String,
    pub sha256: String,
    /// Maven coordinates of the libraries it needs, each in `libraries`.
    pub libraries: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    url: String,
    size: u64,
    sha1: String,
    /// Kept for review and the mirror; downloads are checked by SHA-1 and size.
    #[allow(dead_code)]
    sha256: String,
}

fn sha256_ok(text: &str) -> bool {
    text.len() == 64
        && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && !text.bytes().all(|b| b == b'0')
}

fn parse_signed(value: &serde_json::Value) -> Option<List> {
    let list: List = serde_json::from_value(value.clone()).ok()?;
    if list.main_class != MAIN_CLASS
        || list.tweak_class != TWEAK_CLASS
        || list.builds.is_empty()
        || list.builds.len() > 64
        || list.libraries.is_empty()
        || list.libraries.len() > 64
    {
        return None;
    }
    for (name, library) in &list.libraries {
        let path = Coordinate::parse(name).ok()?.path();
        if !LIBRARY_REPOS
            .iter()
            .any(|repo| library.url == format!("{repo}/{path}"))
            || !(1..=64 * 1024 * 1024).contains(&library.size)
            || Sha1::parse(&library.sha1).is_err()
            || library.sha1.bytes().all(|b| b == b'0')
            || !sha256_ok(&library.sha256)
        {
            return None;
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for build in &list.builds {
        if !valid_version(&build.game)
            || !valid_version(&build.version)
            || !build.version.starts_with(&build.game)
            || build.snapshot != build.version.ends_with("-SNAPSHOT")
            || !seen.insert((&build.game, &build.version))
            || !(1..=64 * 1024 * 1024).contains(&build.size)
            || Sha1::parse(&build.sha1).is_err()
            || build.sha1.bytes().all(|b| b == b'0')
            || !sha256_ok(&build.sha256)
            || build.libraries.is_empty()
            || build.libraries.len() > 16
            || !build
                .libraries
                .iter()
                .all(|lib| list.libraries.contains_key(lib))
        {
            return None;
        }
        let base = if build.snapshot {
            SNAPSHOT_BASE
        } else {
            RELEASE_BASE
        };
        let rest = build.url.strip_prefix(base)?;
        if rest.is_empty()
            || rest.len() > 256
            || !rest.ends_with(".jar")
            || !rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/'))
            || rest
                .split('/')
                .any(|s| s.is_empty() || s == "." || s == "..")
        {
            return None;
        }
        if crate::net::SourcePolicy::for_artifact(&build.url).is_err() {
            return None;
        }
    }
    Some(list)
}

fn built_in_list() -> Arc<List> {
    static LIST_CELL: OnceLock<Arc<List>> = OnceLock::new();
    Arc::clone(
        LIST_CELL
            .get_or_init(|| Arc::new(serde_json::from_str(LIST).expect("shared/liteloader.json"))),
    )
}

fn list() -> Arc<List> {
    crate::signed_data::current(crate::signed_data::LITELOADER)
        .and_then(|v| parse_signed(&v))
        .map(Arc::new)
        .unwrap_or_else(built_in_list)
}

/// The pinned builds, newest game version first.
pub fn builds() -> Vec<Build> {
    list().builds.clone()
}

/// Whether a LiteLoader build is pinned for this game version.
pub fn has_game(game: &str) -> bool {
    list().builds.iter().any(|b| b.game == game)
}

/// Game versions LiteLoader can be installed on.
pub fn game_versions() -> Vec<String> {
    let list = list();
    let mut games: Vec<String> = list.builds.iter().map(|b| b.game.clone()).collect();
    games.dedup();
    games
}

/// The builds for one game version: a release first, as stable and
/// recommended; a snapshot is stable and recommended only where no release
/// exists for that game version.
pub fn loader_versions(game: &str) -> LauncherResult<Vec<LoaderVersion>> {
    if !valid_version(game) {
        return Err(LauncherError::invalid_input("Choose a Minecraft version."));
    }
    let list = list();
    let builds: Vec<&Build> = list.builds.iter().filter(|b| b.game == game).collect();
    let has_release = builds.iter().any(|b| !b.snapshot);
    let mut versions: Vec<LoaderVersion> = builds
        .iter()
        .map(|b| {
            let stable = !b.snapshot || !has_release;
            LoaderVersion {
                id: b.version.clone(),
                label: b.version.clone(),
                stable,
                recommended: stable,
            }
        })
        .collect();
    versions.sort_by_key(|v| !v.recommended);
    Ok(versions)
}

/// The pinned build `version` for `game`.
pub fn build(game: &str, version: &str) -> LauncherResult<Build> {
    list()
        .builds
        .iter()
        .find(|b| b.game == game && b.version == version)
        .cloned()
        .ok_or_else(|| not_for_game(LoaderKind::LiteLoader))
}

fn pinned(name: &str, url: &str, sha1: &str, size: u64) -> LauncherResult<LoaderLibrary> {
    Ok(LoaderLibrary {
        name: name.to_owned(),
        path: Coordinate::parse(name)?.path(),
        url: url.to_owned(),
        sha1: Some(Sha1::parse(sha1)?),
        size: Some(size),
        rules: None,
        natives: None,
    })
}

/// LiteLoader's own jar as a pinned library (for `mods` next to Forge too).
pub fn jar(build: &Build) -> LauncherResult<LoaderLibrary> {
    pinned(
        &format!("{LIBRARY}:{}", build.version),
        &build.url,
        &build.sha1,
        build.size,
    )
}

/// The manifest of a pinned build: no network, the list is the source.
pub fn resolve(game: &str, version: &str) -> LauncherResult<LoaderManifest> {
    let list = list();
    let build = list
        .builds
        .iter()
        .find(|b| b.game == game && b.version == version)
        .ok_or_else(|| not_for_game(LoaderKind::LiteLoader))?;
    let mut libraries = vec![jar(build)?];
    for name in &build.libraries {
        let library = list.libraries.get(name).ok_or_else(|| {
            LauncherError::internal("A LiteLoader library isn’t pinned in the launcher.")
        })?;
        libraries.push(pinned(name, &library.url, &library.sha1, library.size)?);
    }
    Ok(LoaderManifest {
        schema_version: SCHEMA_VERSION,
        kind: LoaderKind::LiteLoader,
        version: build.version.clone(),
        game_version: game.to_owned(),
        source: build.url.clone(),
        profile_id: format!("{game}-LiteLoader{game}"),
        main_class: list.main_class.clone(),
        libraries,
        jvm_arguments: Vec::new(),
        game_arguments: vec!["--tweakClass".into(), list.tweak_class.clone().into()],
        minecraft_arguments: None,
        installer: None,
        server_arguments: None,
        whole_profile: false,
        java: None,
        jar_mods: Vec::new(),
        game_files: Vec::new(),
    })
}

/// The build that runs next to Forge on this game version, from `mods/`:
/// Forge loads a jar's `TweakClass` from there from 1.7.10 on, so older games
/// take LiteLoader only on its own.
pub fn with_forge(game: &str) -> Option<Build> {
    let minor = game
        .strip_prefix("1.")?
        .split('.')
        .next()?
        .parse::<u32>()
        .ok()?;
    if minor < 7 || game == "1.7.2" {
        return None;
    }
    let recommended = loader_versions(game)
        .ok()?
        .into_iter()
        .find(|v| v.recommended)?;
    build(game, &recommended.id).ok()
}

/// The jar's name in `mods/`; only files named so are the launcher's own. Never a name
/// LiteLoader's own files have: a player's or a pack's copy is theirs.
pub fn mods_name(build: &Build) -> String {
    format!("liteloader-{}-fenek.jar", build.version)
}

/// The official file's name, which the launcher's copy had before `mods_name`.
fn official_name(build: &Build) -> String {
    format!("liteloader-{}.jar", build.version)
}

/// Where the launcher keeps a build's jar, relative to the data folder.
fn kept_path(build: &Build) -> LauncherResult<String> {
    Ok(format!("shared/maven/{}", jar(build)?.path))
}

fn matches(build: &Build, bytes: &[u8]) -> bool {
    use sha2::Digest as _;
    bytes.len() as u64 == build.size
        && hex::encode(sha1::Sha1::digest(bytes)) == build.sha1
        && hex::encode(sha2::Sha256::digest(bytes)) == build.sha256
}

/// The build's verified jar: the kept copy, or downloaded (the mirror as the
/// fallback) and kept.
async fn bytes_of(
    root: &DataRoot,
    build: &Build,
    client: &crate::net::PublicClient,
) -> LauncherResult<Vec<u8>> {
    let kept = crate::download::resolve_managed_path(root, &kept_path(build)?)?;
    let read = kept.clone();
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(read).ok())
        .await
        .ok()
        .flatten();
    if let Some(bytes) = bytes.filter(|b| matches(build, b)) {
        return Ok(bytes);
    }
    let url = url::Url::parse(&build.url).map_err(|_| crate::net::untrusted_url())?;
    let max = usize::try_from(build.size)
        .unwrap_or(usize::MAX)
        .saturating_add(1);
    let (status, _, body) = client.fetch_bounded(&url, |r| r, max).await?;
    if !status.is_success() || !matches(build, &body) {
        return Err(LauncherError::new(
            crate::error::ErrorCode::HashMismatch,
            "The LiteLoader file did not match its pinned hash; it was not used.",
        ));
    }
    let write = body.clone();
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = kept.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::storage::atomic::write(&kept, &write)
    })
    .await
    .map_err(|_| LauncherError::internal("Saving the LiteLoader file stopped unexpectedly."))?
    .map_err(|_| LauncherError::internal("Couldn’t save the LiteLoader file."))?;
    Ok(body)
}

/// Keeps `mods/` holding LiteLoader's jar next to Forge: the wanted
/// build's jar under [`mods_name`], and none of the launcher's other LiteLoader
/// jars. Only files named as ours are removed, and while a build is wanted also a
/// pinned jar under its official name, which would load LiteLoader twice; a directory
/// or a link is never followed.
pub async fn sync_mods(
    root: &DataRoot,
    mods: &Path,
    wanted: Option<(&Build, &crate::net::PublicClient)>,
) -> LauncherResult<()> {
    let keep = match wanted {
        Some((build, client)) => Some((build.clone(), bytes_of(root, build, client).await?)),
        None => None,
    };
    let mods = mods.to_path_buf();
    tokio::task::spawn_blocking(move || {
        place(&mods, keep.as_ref().map(|(b, bytes)| (b, bytes.as_slice())))
    })
    .await
    .map_err(|_| {
        LauncherError::internal("Adding LiteLoader to the mods folder stopped unexpectedly.")
    })?
    .map_err(|_| {
        LauncherError::new(
            crate::error::ErrorCode::StorageUnavailable,
            "LiteLoader could not be put into the mods folder.",
        )
    })
}

fn place(mods: &Path, keep: Option<(&Build, &[u8])>) -> std::io::Result<()> {
    let ours: std::collections::HashSet<String> = builds().iter().map(mods_name).collect();
    let keep_name = keep.map(|(build, _)| mods_name(build));
    // A link or junction the game left as its mods folder is never followed.
    if !crate::sandbox::plain_way(mods, Path::new("x")) {
        // With no LiteLoader to put there, a mods folder the player linked is theirs.
        if keep.is_none() {
            return Ok(());
        }
        return Err(std::io::Error::other("the mods folder is a link"));
    }
    match std::fs::read_dir(mods) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let off = name.strip_suffix(".disabled").unwrap_or(&name);
                let twice = keep.is_some()
                    && builds().iter().any(|b| {
                        official_name(b) == name
                            && crate::storage::plain::read_bytes(mods, Path::new(&name), b.size)
                                .is_ok_and(|bytes| bytes.is_some_and(|bytes| matches(b, &bytes)))
                    });
                if !(ours.contains(off) || twice) || Some(&name) == keep_name.as_ref() {
                    continue;
                }
                if std::fs::symlink_metadata(entry.path())?.is_dir() {
                    continue;
                }
                std::fs::remove_file(entry.path())?;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let Some((build, bytes)) = keep else {
        return Ok(());
    };
    std::fs::create_dir_all(mods)?;
    let name = mods_name(build);
    // Read only when it is a plain file of the build's size: a pipe or a huge file the
    // game left under the name is replaced, never read.
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if crate::storage::plain::read_bytes(mods, Path::new(&name), size)
        .is_ok_and(|b| b.is_some_and(|b| matches(build, &b)))
    {
        return Ok(());
    }
    // Into the mods folder as opened, over a link left under the name, never through it
    // or through a link swapped in for the folder since the check above.
    crate::storage::plain::replace(mods, &name, bytes, false)
}

#[cfg(test)]
mod tests;
