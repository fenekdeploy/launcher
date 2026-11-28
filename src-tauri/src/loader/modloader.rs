//! ModLoader (stage 6): Risugami's loader for Alpha, Beta and releases up to
//! 1.6.2, a jar mod laid over the game's jar ([`super::jarmods`]). Its mods are
//! zips or jars in the game folder's `mods/`. Forge before 1.2.5 is a ModLoader
//! mod itself, so it comes with the build of its game.
//!
//! ModLoader stopped in 2013 and its downloads are gone: the builds the launcher
//! installs are pinned in `shared/modloader.json` by their SHA-1, SHA-256 and size.
//! Nothing newer is looked up, and a build added to the list goes to the security
//! thread first.

use std::sync::{Arc, OnceLock};

use serde::Deserialize;

use super::coordinate::Coordinate;
use super::manifest::{LoaderLibrary, LoaderManifest, not_for_game};
use super::meta::LoaderVersion;
use super::{LoaderKind, valid_version};
use crate::error::{LauncherError, LauncherResult};
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::paths::Sha1;

/// The Maven group and artifact the launcher files ModLoader's archives under.
const LIBRARY: &str = "risugami:modloader";
const LIST: &str = include_str!("../../../shared/modloader.json");

/// Where our mirror keeps the copies of builds published only as RAR; the only
/// path of the mirror a loader file may name ([`crate::net`]).
pub const MIRROR_COPIES: &str = "/archive.org/download/risugamis-mod-loader-all-versions/";
const ARCHIVE_BASE: &str = "https://b2.mcarchive.net/file/mcarchive/";
const MIRROR_BASE: &str =
    "https://mirror.lapi.sh/archive.org/download/risugamis-mod-loader-all-versions/";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct List {
    #[serde(default, rename = "_comment")]
    _comment: Vec<String>,
    builds: Vec<Build>,
}

/// One pinned ModLoader build.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Build {
    /// Mojang's version id of the game it is for.
    pub game: String,
    /// Risugami's name of the build, lowercased: `1.6.2`, `b1.5_01v4`.
    pub version: String,
    pub url: String,
    pub size: u64,
    pub sha1: String,
    pub sha256: String,
    /// For a copy on our mirror, the original it was checked against; kept for
    /// review.
    #[serde(default)]
    #[allow(dead_code)]
    pub copy_of: Option<String>,
}

fn sha256_ok(text: &str) -> bool {
    text.len() == 64
        && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && !text.bytes().all(|b| b == b'0')
}

fn parse_signed(value: &serde_json::Value) -> Option<List> {
    let list: List = serde_json::from_value(value.clone()).ok()?;
    if list.builds.is_empty() || list.builds.len() > 128 {
        return None;
    }
    let file_ok = |file: &str| {
        !file.is_empty()
            && file.len() <= 128
            && !file.contains('/')
            && !file.contains('\\')
            && !file.contains("..")
            && file.bytes().all(|b| b.is_ascii_graphic())
    };
    let mut seen = std::collections::BTreeSet::new();
    for build in &list.builds {
        if !valid_version(&build.game)
            || !valid_version(&build.version)
            || !seen.insert((&build.game, &build.version))
            || !(1..=16 * 1024 * 1024).contains(&build.size)
            || Sha1::parse(&build.sha1).is_err()
            || build.sha1.bytes().all(|b| b == b'0')
            || !sha256_ok(&build.sha256)
            || archive(build).is_err()
        {
            return None;
        }
        let (policy, _) = crate::net::SourcePolicy::for_artifact(&build.url).ok()?;
        if policy != crate::net::SourcePolicy::ModLoaders {
            return None;
        }
        let archive_prefix = format!("{ARCHIVE_BASE}{}/", build.sha256);
        if let Some(file) = build.url.strip_prefix(&archive_prefix) {
            if !file.ends_with(".zip") || !file_ok(file) || build.copy_of.is_some() {
                return None;
            }
        } else {
            let file = build.url.strip_prefix(MIRROR_BASE)?;
            let original = build.copy_of.as_deref()?;
            if !file.ends_with(".jar")
                || !file_ok(file)
                || original.len() > 256
                || !original.starts_with(ARCHIVE_BASE)
                || !original.ends_with(".rar")
                || original.contains('\\')
                || original.contains("..")
                || !original.bytes().all(|b| b.is_ascii_graphic())
            {
                return None;
            }
        }
    }
    Some(list)
}

fn built_in_list() -> Arc<List> {
    static LIST_CELL: OnceLock<Arc<List>> = OnceLock::new();
    Arc::clone(
        LIST_CELL
            .get_or_init(|| Arc::new(serde_json::from_str(LIST).expect("shared/modloader.json"))),
    )
}

fn list() -> Arc<List> {
    crate::signed_data::current(crate::signed_data::MODLOADER)
        .and_then(|v| parse_signed(&v))
        .map(Arc::new)
        .unwrap_or_else(built_in_list)
}

/// The pinned builds, newest game version first.
pub fn builds() -> Vec<Build> {
    list().builds.clone()
}

/// Whether a ModLoader build is pinned for this game version.
pub fn has_game(game: &str) -> bool {
    list().builds.iter().any(|b| b.game == game)
}

/// Game versions ModLoader can be installed on.
pub fn game_versions() -> Vec<String> {
    let list = list();
    let mut games: Vec<String> = list.builds.iter().map(|b| b.game.clone()).collect();
    games.dedup();
    games
}

/// The builds for one game version, the newest first and recommended.
pub fn loader_versions(game: &str) -> LauncherResult<Vec<LoaderVersion>> {
    if !valid_version(game) {
        return Err(LauncherError::invalid_input("Choose a Minecraft version."));
    }
    Ok(list()
        .builds
        .iter()
        .filter(|b| b.game == game)
        .enumerate()
        .map(|(i, b)| LoaderVersion {
            id: b.version.clone(),
            label: b.version.clone(),
            stable: true,
            recommended: i == 0,
        })
        .collect())
}

/// The pinned build `version` for `game`.
pub fn build(game: &str, version: &str) -> LauncherResult<Build> {
    list()
        .builds
        .iter()
        .find(|b| b.game == game && b.version == version)
        .cloned()
        .ok_or_else(|| not_for_game(LoaderKind::ModLoader))
}

/// The recommended build for `game`, which Forge before 1.2.5 runs on.
pub fn recommended(game: &str) -> Option<Build> {
    list().builds.iter().find(|b| b.game == game).cloned()
}

/// A build's archive, as the jar mod laid over the game's jar.
pub fn archive(build: &Build) -> LauncherResult<LoaderLibrary> {
    let extension = if build.url.ends_with(".zip") {
        "zip"
    } else {
        "jar"
    };
    let name = format!("{LIBRARY}:{}@{extension}", build.version);
    Ok(LoaderLibrary {
        path: Coordinate::parse(&name)?.path(),
        name,
        url: build.url.clone(),
        sha1: Some(Sha1::parse(&build.sha1)?),
        size: Some(build.size),
        rules: None,
        natives: None,
    })
}

/// The manifest of a pinned build: no network, the list is the source. The
/// game's own main class and arguments start it.
pub fn resolve(game: &str, version: &str) -> LauncherResult<LoaderManifest> {
    let build = build(game, version)?;
    Ok(LoaderManifest {
        schema_version: SCHEMA_VERSION,
        kind: LoaderKind::ModLoader,
        version: build.version.clone(),
        game_version: game.to_owned(),
        source: build.url.clone(),
        profile_id: format!("{game}-ModLoader{}", build.version),
        main_class: String::new(),
        libraries: Vec::new(),
        jvm_arguments: Vec::new(),
        game_arguments: Vec::new(),
        minecraft_arguments: None,
        installer: None,
        server_arguments: None,
        whole_profile: false,
        java: None,
        jar_mods: vec![archive(&build)?],
        game_files: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::SourcePolicy;

    #[test]
    fn every_build_is_pinned_whole_and_from_a_trusted_place() {
        let all = builds();
        assert!(all.len() >= 50);
        let mut seen = std::collections::HashSet::new();
        for build in &all {
            assert!(valid_version(&build.game), "{}", build.game);
            assert!(valid_version(&build.version), "{}", build.version);
            assert!(
                seen.insert((&build.game, &build.version)),
                "{}",
                build.version
            );
            Sha1::parse(&build.sha1).unwrap();
            assert_eq!(build.sha256.len(), 64);
            assert!(build.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(build.size > 10_000 && build.size < 1_000_000);
            let (policy, url) = SourcePolicy::for_artifact(&build.url).unwrap();
            assert_eq!(policy, SourcePolicy::ModLoaders);
            match url.host_str() {
                // The original archive, named by its SHA-256.
                Some("b2.mcarchive.net") => {
                    assert!(build.copy_of.is_none());
                    assert!(build.url.ends_with(".zip"));
                    assert_eq!(
                        url.path(),
                        format!(
                            "/file/mcarchive/{}/{}",
                            build.sha256,
                            url.path().rsplit('/').next().unwrap()
                        )
                    );
                }
                // A copy of a RAR original, from our mirror only.
                Some("mirror.lapi.sh") => {
                    assert!(url.path().starts_with(MIRROR_COPIES));
                    assert!(build.url.ends_with(".jar"));
                    let original = build.copy_of.as_deref().unwrap();
                    assert!(original.starts_with("https://b2.mcarchive.net/file/mcarchive/"));
                    assert!(original.ends_with(".rar"));
                }
                other => panic!("{other:?}"),
            }
            let library = archive(build).unwrap();
            assert!(library.path.starts_with("risugami/modloader/"));
            assert!(!library.path.contains(".."));
        }
    }

    #[test]
    fn a_game_lists_its_builds_newest_first() {
        let versions = loader_versions("b1.5_01").unwrap();
        let ids: Vec<&str> = versions.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["b1.5_01v4", "b1.5_01v3", "b1.5_01v2", "b1.5_01"]);
        assert!(versions[0].recommended);
        assert!(versions[1..].iter().all(|v| !v.recommended));
        assert!(loader_versions("1.7.10").unwrap().is_empty());
        assert!(loader_versions("../x").is_err());
        for game in [
            "1.6.2",
            "1.2.5",
            "1.0",
            "b1.7.3",
            "b1.3b",
            "a1.2.2b",
            "a1.1.2_01",
        ] {
            assert!(has_game(game), "{game}");
        }
        assert!(!has_game("b1.9p5"));
        assert!(!has_game("1.0.0"));
        assert_eq!(recommended("1.2.4").unwrap().version, "1.2.4");
        assert!(recommended("1.6.4").is_none());
    }

    #[test]
    fn a_build_is_a_jar_mod_that_keeps_the_game_s_start() {
        let manifest = resolve("1.6.2", "1.6.2").unwrap();
        assert_eq!(manifest.kind, LoaderKind::ModLoader);
        assert!(manifest.main_class.is_empty());
        assert!(manifest.libraries.is_empty());
        assert_eq!(manifest.jar_mods.len(), 1);
        assert_eq!(
            manifest.jar_mods[0].path,
            "risugami/modloader/1.6.2/modloader-1.6.2.zip"
        );
        assert_eq!(manifest.profile_id, "1.6.2-ModLoader1.6.2");
        let copy = resolve("a1.2.6", "a1.2.6v2").unwrap();
        assert_eq!(
            copy.jar_mods[0].path,
            "risugami/modloader/a1.2.6v2/modloader-a1.2.6v2.jar"
        );
        assert!(resolve("1.6.2", "1.6.1").is_err());
        assert!(resolve("1.6.4", "1.6.2").is_err());
    }

    #[test]
    fn signed_modloader_validates_strictly() {
        let good: serde_json::Value = serde_json::from_str(LIST).unwrap();
        assert!(parse_signed(&good).is_some());
        let mut bad = good.clone();
        bad["builds"][0]["url"] = "https://evil.example/ModLoader.zip".into();
        assert!(parse_signed(&bad).is_none());
        let mut bad = good.clone();
        bad["builds"][0]["sha256"] = "a".repeat(64).into();
        assert!(parse_signed(&bad).is_none());
        let mut bad = good;
        bad["extra"] = 1.into();
        assert!(parse_signed(&bad).is_none());
    }
}
