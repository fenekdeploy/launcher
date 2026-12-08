//! Which game versions each loader supports and which loader versions exist for a
//! game version.
//!
//! The lists come from each project's own service: Fabric and Quilt meta, the
//! Forge Maven metadata and promotions, the NeoForge Maven API. They only fill the
//! version pickers; installing re-checks everything against pinned hashes.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

use super::{LoaderKind, compare_versions, valid_version};
use crate::catalog::source::Fetch;
use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// Bound for the version lists (the NeoForge list is the largest, ~100 KB).
pub const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;

pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
pub const QUILT_META: &str = "https://meta.quiltmc.org/v3";
/// Legacy Fabric serves Fabric's meta API for game versions before 1.14.
pub const LEGACY_FABRIC_META: &str = "https://meta.legacyfabric.net/v2";
/// Ornithe's meta: Fabric's API with the loader in the path
/// (`versions/fabric-loader/…`, `versions/quilt-loader/…`).
pub const ORNITHE_META: &str = "https://meta.ornithemc.net/v3";
/// Babric's meta: Fabric's API, for Beta 1.7.3 only.
pub const BABRIC_META: &str = "https://meta.babric.glass-launcher.net/v2";
pub const FORGE_MAVEN: &str = "https://maven.minecraftforge.net";
/// Game version → builds; the files site serves it, the Maven repository does not.
const FORGE_METADATA: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json";
pub const FORGE_PROMOTIONS: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
pub const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases";
const NEOFORGE_VERSIONS: &str =
    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge";
/// NeoForge's first release, for Minecraft 1.20.1, kept Forge's artifact name.
const NEOFORGE_LEGACY_VERSIONS: &str =
    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/forge";
/// The only game version NeoForge published under the `forge` artifact.
pub const NEOFORGE_LEGACY_GAME: &str = "1.20.1";
/// Cleanroom publishes its installers here, with `.sha1` and `.sha256`.
pub const CLEANROOM_MAVEN: &str = "https://repo.cleanroommc.com/releases";
const CLEANROOM_VERSIONS: &str =
    "https://repo.cleanroommc.com/api/maven/versions/releases/com/cleanroommc/cleanroom";
/// The one game version Cleanroom runs.
pub const CLEANROOM_GAME: &str = "1.12.2";

/// One loader version for the picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersion {
    /// The id to install (see [`super::LoaderChoice::version`]).
    pub id: String,
    /// What people call it: Forge's `52.1.0` for the id `1.21.1-52.1.0`.
    pub label: String,
    /// False for betas and other builds the project marks unstable.
    pub stable: bool,
    /// The project's recommended build for this game version.
    pub recommended: bool,
}

fn bad_list(kind: LoaderKind) -> LauncherError {
    LauncherError::templated(
        ErrorCode::ServiceUnavailable,
        "Couldn’t read the {loader} version list. Try again later.",
        crate::error::params([("loader", kind.name().to_owned().into())]),
    )
}

/// How long fetched loader metadata documents stay cached in memory.
const META_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// Maximum cached loader metadata URLs held in memory.
const META_CACHE_CAP: usize = 64;

/// Bounded in-memory TTL cache around a [`Fetch`] implementation for loader
/// version lists, avoiding repeated Forge/NeoForge/Fabric/Quilt fetches when
/// switching tabs or pickers.
pub struct CachedFetch<F> {
    inner: F,
    cache: std::sync::Mutex<
        std::collections::HashMap<String, (std::time::Instant, crate::catalog::source::Fetched)>,
    >,
}

impl<F> CachedFetch<F> {
    pub fn new(inner: F) -> Self {
        Self {
            inner,
            cache: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    pub fn inner(&self) -> &F {
        &self.inner
    }
}

impl<F: Fetch> Fetch for CachedFetch<F> {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        etag: Option<&'a str>,
        last_modified: Option<&'a str>,
        max_bytes: usize,
    ) -> crate::catalog::source::FetchFuture<'a> {
        Box::pin(async move {
            if etag.is_none()
                && last_modified.is_none()
                && let Some((at, fetched)) = self
                    .cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(url)
                && at.elapsed() < META_CACHE_TTL
                && fetched.body.len() <= max_bytes
            {
                return Ok(fetched.clone());
            }
            let fetched = self
                .inner
                .fetch(url, etag, last_modified, max_bytes)
                .await?;
            if !fetched.not_modified && etag.is_none() && last_modified.is_none() {
                let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                cache.retain(|_, (at, _)| at.elapsed() < META_CACHE_TTL);
                if cache.len() >= META_CACHE_CAP
                    && !cache.contains_key(url)
                    && let Some(oldest) = cache
                        .iter()
                        .min_by_key(|(_, (at, _))| *at)
                        .map(|(k, _)| k.clone())
                {
                    cache.remove(&oldest);
                }
                cache.insert(url.to_owned(), (std::time::Instant::now(), fetched.clone()));
            }
            Ok(fetched)
        })
    }
}

async fn json(fetcher: &dyn Fetch, url: &str, kind: LoaderKind) -> LauncherResult<Value> {
    let fetched = fetcher.fetch(url, None, None, MAX_LIST_BYTES).await?;
    serde_json::from_slice(&fetched.body).map_err(|_| bad_list(kind))
}

/// Game versions LabyMod can be installed on right now: from the
/// active signed list (or built-in copy), filtered by parental control.
pub fn labymod_game_versions() -> Vec<String> {
    let parental = crate::parental::shared().view(None).on;
    super::labymod::game_versions()
        .into_iter()
        .filter(|g| !parental || crate::skins_mod::labymod_under_parental(g))
        .collect()
}

/// Game versions the loader can be installed on, in no particular order. The
/// picker keeps Mojang's order and only hides what is not listed here.
pub async fn game_versions(fetcher: &dyn Fetch, kind: LoaderKind) -> LauncherResult<Vec<String>> {
    let versions: BTreeSet<String> = match kind {
        // From the mods catalog (`super::optifine`).
        LoaderKind::OptiFine => return Err(bad_list(kind)),
        // Pinned in the launcher (`super::liteloader`).
        LoaderKind::LiteLoader => super::liteloader::game_versions().into_iter().collect(),
        LoaderKind::ModLoader => super::modloader::game_versions().into_iter().collect(),
        // Under the parental control only where our mod was seen working in it.
        LoaderKind::LabyMod => labymod_game_versions().into_iter().collect(),
        LoaderKind::Cleanroom => BTreeSet::from([CLEANROOM_GAME.to_owned()]),
        LoaderKind::Lwjgl3ify => BTreeSet::from([super::lwjgl3ify::GAME.to_owned()]),
        LoaderKind::Fabric | LoaderKind::Quilt | LoaderKind::LegacyFabric | LoaderKind::Babric => {
            let base = fabric_meta(kind);
            json(fetcher, &format!("{base}/versions/game"), kind)
                .await?
                .as_array()
                .ok_or_else(|| bad_list(kind))?
                .iter()
                .filter_map(|v| v.get("version").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        }
        // Ornithe also lists server-only versions, and versions Mojang does not
        // serve (the picker only shows Mojang's).
        LoaderKind::Ornithe | LoaderKind::OrnitheQuilt => {
            let base = ornithe_meta();
            json(fetcher, &format!("{base}/versions/game"), kind)
                .await?
                .as_array()
                .ok_or_else(|| bad_list(kind))?
                .iter()
                .filter(|v| v.get("environment").and_then(Value::as_str) != Some("server"))
                .filter_map(|v| v.get("version").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        }
        LoaderKind::Forge => forge_metadata(fetcher)
            .await?
            .iter()
            .filter(|(game, builds)| builds.iter().any(|b| forge_supported(game, b)))
            .map(|(game, _)| game.clone())
            .collect(),
        LoaderKind::NeoForge => {
            let mut games: BTreeSet<String> = neoforge_versions(fetcher, &neoforge_versions_url())
                .await?
                .iter()
                .filter_map(|v| neoforge_game(v))
                .collect();
            if !neoforge_versions(fetcher, &neoforge_legacy_versions_url())
                .await?
                .is_empty()
            {
                games.insert(NEOFORGE_LEGACY_GAME.to_owned());
            }
            games
        }
    };
    Ok(versions.into_iter().filter(|v| valid_version(v)).collect())
}

/// Loader versions for one game version, newest first.
pub async fn loader_versions(
    fetcher: &dyn Fetch,
    kind: LoaderKind,
    game: &str,
) -> LauncherResult<Vec<LoaderVersion>> {
    if !valid_version(game) {
        return Err(LauncherError::invalid_input("Choose a Minecraft version."));
    }
    let mut list = match kind {
        LoaderKind::OptiFine => return Err(bad_list(kind)),
        LoaderKind::LiteLoader => return super::liteloader::loader_versions(game),
        LoaderKind::ModLoader => return super::modloader::loader_versions(game),
        LoaderKind::LabyMod => return super::labymod::loader_versions(game),
        LoaderKind::Cleanroom if game != CLEANROOM_GAME => Vec::new(),
        // Every Cleanroom build is called alpha: the newest is the suggestion.
        LoaderKind::Cleanroom => neoforge_versions(fetcher, &cleanroom_versions_url())
            .await
            .map_err(|_| bad_list(kind))?
            .into_iter()
            .filter(|v| {
                cleanroom_supported(v) && (!cfg!(target_os = "android") || cleanroom_on_phone(v))
            })
            .map(|id| LoaderVersion {
                label: id.clone(),
                id,
                stable: true,
                recommended: false,
            })
            .collect(),
        LoaderKind::Lwjgl3ify if game != super::lwjgl3ify::GAME => Vec::new(),
        LoaderKind::Lwjgl3ify => {
            let list = fetcher
                .fetch(
                    &super::lwjgl3ify::versions_url(),
                    None,
                    None,
                    MAX_LIST_BYTES,
                )
                .await
                .map_err(|_| bad_list(kind))?;
            super::lwjgl3ify::versions(&list.body)
                .into_iter()
                .map(|id| LoaderVersion {
                    label: id.clone(),
                    id,
                    stable: true,
                    recommended: false,
                })
                .collect()
        }
        LoaderKind::Fabric
        | LoaderKind::Quilt
        | LoaderKind::LegacyFabric
        | LoaderKind::Ornithe
        | LoaderKind::OrnitheQuilt
        | LoaderKind::Babric => {
            let base = fabric_loader_meta(kind);
            json(fetcher, &format!("{base}/{game}"), kind)
                .await?
                .as_array()
                .ok_or_else(|| bad_list(kind))?
                .iter()
                .filter_map(|entry| {
                    let loader = entry.get("loader")?;
                    let id = loader.get("version")?.as_str()?.to_owned();
                    // Quilt marks no stability; its pre-releases carry a suffix.
                    let stable = loader
                        .get("stable")
                        .and_then(Value::as_bool)
                        .unwrap_or(!id.contains('-'));
                    Some(LoaderVersion {
                        label: id.clone(),
                        id,
                        stable,
                        recommended: false,
                    })
                })
                .collect::<Vec<_>>()
        }
        LoaderKind::Forge => {
            let metadata = forge_metadata(fetcher).await?;
            let builds = metadata
                .iter()
                .find(|(g, _)| g == game)
                .map(|(_, builds)| builds.clone())
                .unwrap_or_default();
            let promotions = json(fetcher, &forge_promotions_url(), kind).await.ok();
            let promoted = |suffix: &str| {
                promotions
                    .as_ref()
                    .and_then(|p| p.pointer(&format!("/promos/{game}-{suffix}")))
                    .and_then(Value::as_str)
                    .map(|v| format!("{game}-{v}"))
                    .map(|base| pick_forge_build(&builds, game, &base).unwrap_or(base))
            };
            let first_recommended = promoted("recommended");
            let recommended = first_recommended.clone().or_else(|| promoted("latest"));
            builds
                .into_iter()
                .filter(|b| forge_supported(game, b))
                .map(|id| LoaderVersion {
                    label: id
                        .strip_prefix(&format!("{game}-"))
                        .unwrap_or(&id)
                        .to_owned(),
                    recommended: recommended.as_deref() == Some(id.as_str()),
                    stable: forge_stable(&id, first_recommended.as_deref()),
                    id,
                })
                .collect()
        }
        LoaderKind::NeoForge => {
            let legacy = game == NEOFORGE_LEGACY_GAME;
            let url = if legacy {
                neoforge_legacy_versions_url()
            } else {
                neoforge_versions_url()
            };
            neoforge_versions(fetcher, &url)
                .await?
                .into_iter()
                .filter(|v| {
                    if legacy {
                        v.starts_with("1.20.1-")
                    } else {
                        neoforge_game(v).as_deref() == Some(game)
                    }
                })
                .map(|id| LoaderVersion {
                    label: id
                        .strip_prefix(&format!("{NEOFORGE_LEGACY_GAME}-"))
                        .unwrap_or(&id)
                        .to_owned(),
                    stable: !id.contains("-beta") && !id.contains("-alpha"),
                    recommended: false,
                    id,
                })
                .collect()
        }
    };
    list.retain(|v| valid_version(&v.id));
    list.sort_by(|a, b| compare_versions(&b.id, &a.id));
    list.dedup_by(|a, b| a.id == b.id);
    // Without a promotion the newest stable build is the suggestion.
    if !list.iter().any(|v| v.recommended)
        && let Some(first) = list.iter_mut().find(|v| v.stable)
    {
        first.recommended = true;
    }
    Ok(list)
}

fn endpoint(key: &str, built_in: &str) -> String {
    crate::signed_data::upstream_endpoints::resolve(
        key,
        built_in,
        crate::net::SourcePolicy::ModLoaders,
    )
}

fn ornithe_meta() -> String {
    endpoint("ornithe_meta", ORNITHE_META)
}

pub fn forge_maven() -> String {
    endpoint("forge_maven", FORGE_MAVEN)
}

fn forge_metadata_url() -> String {
    endpoint("forge_metadata", FORGE_METADATA)
}

fn forge_promotions_url() -> String {
    endpoint("forge_promotions", FORGE_PROMOTIONS)
}

pub fn neoforge_maven() -> String {
    endpoint("neoforge_maven", NEOFORGE_MAVEN)
}

fn neoforge_versions_url() -> String {
    endpoint("neoforge_versions", NEOFORGE_VERSIONS)
}

fn neoforge_legacy_versions_url() -> String {
    endpoint("neoforge_legacy_versions", NEOFORGE_LEGACY_VERSIONS)
}

pub fn cleanroom_maven() -> String {
    endpoint("cleanroom_maven", CLEANROOM_MAVEN)
}

fn cleanroom_versions_url() -> String {
    endpoint("cleanroom_versions", CLEANROOM_VERSIONS)
}

/// The meta service of a loader that serves Fabric's meta API: Fabric, Quilt or
/// Legacy Fabric.
pub fn fabric_meta(kind: LoaderKind) -> String {
    let (key, built_in) = match kind {
        LoaderKind::Quilt => ("quilt_meta", QUILT_META),
        LoaderKind::LegacyFabric => ("legacy_fabric_meta", LEGACY_FABRIC_META),
        LoaderKind::Ornithe | LoaderKind::OrnitheQuilt => ("ornithe_meta", ORNITHE_META),
        LoaderKind::Babric => ("babric_meta", BABRIC_META),
        _ => ("fabric_meta", FABRIC_META),
    };
    endpoint(key, built_in)
}

/// Where a Fabric-family meta lists a loader's versions for a game
/// (`{this}/{game}`) and serves its profiles (`{this}/{game}/{loader}/profile/json`).
pub fn fabric_loader_meta(kind: LoaderKind) -> String {
    match kind {
        LoaderKind::Ornithe => format!("{}/versions/fabric-loader", ornithe_meta()),
        LoaderKind::OrnitheQuilt => format!("{}/versions/quilt-loader", ornithe_meta()),
        _ => format!("{}/versions/loader", fabric_meta(kind)),
    }
}

/// Forge's Maven metadata: game version → builds, oldest first.
async fn forge_metadata(fetcher: &dyn Fetch) -> LauncherResult<Vec<(String, Vec<String>)>> {
    let value = json(fetcher, &forge_metadata_url(), LoaderKind::Forge).await?;
    let map = value
        .as_object()
        .ok_or_else(|| bad_list(LoaderKind::Forge))?;
    Ok(map
        .iter()
        .map(|(game, builds)| {
            let builds = builds
                .as_array()
                .map(|b| {
                    b.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            (game.clone(), builds)
        })
        .collect())
}

/// Whether a Forge Maven build id (`1.7.10-10.13.4.1614-1.7.10`) matches a
/// base `{game}-{ver}` id (`1.7.10-10.13.4.1614`), either exactly or with a
/// Forge branch suffix (`-1.7.10`, `-1.10.0`, `-mc172`, `-new`, etc.).
pub(super) fn forge_matches(build: &str, base: &str) -> bool {
    build == base
        || build
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('-'))
}

/// Picks the exact Forge Maven build id from a game's metadata list for a
/// requested `{game}-{ver}` id that may omit Forge's branch suffix.
/// Prefers an exact match, then `{requested}-{game}`, then the latest matching
/// suffixed build in metadata order.
pub(super) fn pick_forge_build(builds: &[String], game: &str, requested: &str) -> Option<String> {
    if let Some(exact) = builds.iter().find(|b| b.as_str() == requested) {
        return Some(exact.clone());
    }
    let game_suffixed = format!("{requested}-{game}");
    if let Some(same_game) = builds.iter().find(|b| b.as_str() == game_suffixed) {
        return Some(same_game.clone());
    }
    builds
        .iter()
        .rev()
        .find(|b| forge_matches(b, requested))
        .cloned()
}

/// Resolves a Forge `{game}-{ver}` id that lacks its Maven branch suffix
/// against Forge's `maven-metadata.json`.
pub(super) async fn resolve_forge_build(
    fetcher: &dyn Fetch,
    game: &str,
    requested: &str,
) -> Option<String> {
    let metadata = forge_metadata(fetcher).await.ok()?;
    let (_, builds) = metadata.iter().find(|(g, _)| g == game)?;
    pick_forge_build(builds, game, requested)
}

/// Forge calls every build before a game version's recommended build a beta
/// (its title screen says "Forge Beta"); without a recommended build, all are.
pub fn forge_stable(build: &str, recommended: Option<&str>) -> bool {
    recommended.is_some_and(|r| compare_versions(build, r) != std::cmp::Ordering::Less)
}

/// The two Forge builds of 1.6 and newer that Forge's Maven lists without an
/// installer (checked 15 November 2026).
const FORGE_WITHOUT_INSTALLER: &[&str] = &["1.6.1-8.9.0.749", "1.6.1-8.9.0.751"];

/// Forge builds the launcher installs: every build with an installer for Minecraft
/// 1.6.1 and newer, and before that the jar-mod builds of
/// [`super::legacy_forge`]. From 1.13, and 1.12.2 from build 14.23.5.2851, the
/// installer holds a version profile and its processors; before that it is the older
/// format (`install` + `versionInfo`, [`super::manifest::InstallerContents`]), whose
/// earliest builds (1.6.x, 1.7.2, 1.7.10 before 10.13.4) repeat the whole game
/// profile. Builds for a pre-release (`1.7.10_pre4`) are not offered: their game
/// version is not a release.
pub fn forge_supported(game: &str, build: &str) -> bool {
    let Some(version) = build.strip_prefix(&format!("{game}-")) else {
        return false;
    };
    if !valid_version(version) || FORGE_WITHOUT_INSTALLER.contains(&build) {
        return false;
    }
    let mut parts = game.split('.').map(str::parse::<u32>);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(1)), Some(Ok(6)), Some(Ok(_))) => true,
        // Before 1.6 Forge is a jar mod (stage 5).
        (Some(Ok(1)), Some(Ok(minor)), _) if minor <= 5 => {
            super::legacy_forge::supported(game, build)
        }
        (Some(Ok(1)), Some(Ok(minor)), None | Some(Ok(_))) => minor >= 7,
        // Year-numbered releases (26.1 and later).
        (Some(Ok(major)), _, _) => major >= 25,
        _ => false,
    }
}

/// Cleanroom builds the launcher installs: all of them, from 0.3.16. From
/// 0.5.16 the installer holds a whole version profile with its Java; before, the
/// profile names the game's and brings LWJGL 3 ([`crate::install::plan::apply_loader`]).
/// Its numbers stay far below Forge's for 1.12.2 (`14.23.5.2860`), which tells the two
/// apart where an import names both `net.minecraftforge`.
pub fn cleanroom_supported(version: &str) -> bool {
    valid_version(version)
        && compare_versions(version, "0.3.0-alpha") != std::cmp::Ordering::Less
        && version
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            .is_some_and(|major| major < 10)
}

/// Cleanroom builds a phone runs (stage 6): those with a whole profile, from
/// 0.5.16 on, whose LWJGL (3.4.1, and 3.4.3 with SDL3 from 0.7) the engine's 3.4.3
/// stands in for. Before 0.5.16 the profile names the game's and brings LWJGL 3.3.6.
pub fn cleanroom_on_phone(version: &str) -> bool {
    compare_versions(version, "0.5.16-alpha") != std::cmp::Ordering::Less
}

async fn neoforge_versions(fetcher: &dyn Fetch, url: &str) -> LauncherResult<Vec<String>> {
    Ok(json(fetcher, url, LoaderKind::NeoForge)
        .await?
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| bad_list(LoaderKind::NeoForge))?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect())
}

/// The game version a NeoForge version is for. NeoForge numbers its builds after
/// the game: `21.1.262` is for 1.21.1 and `21.0.167` for 1.21; from the
/// year-numbered releases on, `26.1.2.122` is for 26.1.2 and `26.3.0.88` for 26.3.
/// Snapshot builds (`+snapshot`) and April Fools builds (`0.…`) have none.
pub fn neoforge_game(version: &str) -> Option<String> {
    if version.contains('+') {
        return None;
    }
    let base = version.split('-').next()?;
    let parts: Vec<u32> = base
        .split('.')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match parts.as_slice() {
        [major @ 20..=24, minor, _build] => Some(if *minor == 0 {
            format!("1.{major}")
        } else {
            format!("1.{major}.{minor}")
        }),
        [year @ 25..=99, drop, patch, _build] => Some(if *patch == 0 {
            format!("{year}.{drop}")
        } else {
            format!("{year}.{drop}.{patch}")
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neoforge_versions_name_their_game() {
        assert_eq!(neoforge_game("21.1.262").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_game("21.0.167").as_deref(), Some("1.21"));
        assert_eq!(neoforge_game("20.2.3-beta").as_deref(), Some("1.20.2"));
        assert_eq!(neoforge_game("26.1.2.122").as_deref(), Some("26.1.2"));
        assert_eq!(neoforge_game("26.3.0.88").as_deref(), Some("26.3"));
        assert_eq!(neoforge_game("26.1.0.0-alpha.1+snapshot-1"), None);
        assert_eq!(neoforge_game("0.25w14craftmine.3-beta"), None);
        assert_eq!(neoforge_game("1.20.1-47.1.5"), None);
    }

    #[test]
    fn a_phone_takes_cleanroom_from_0_5_16() {
        for good in [
            "0.5.16-alpha",
            "0.5.17-alpha",
            "0.6.0-alpha",
            "0.6.13-alpha",
            "0.6.9-alpha",
            "0.7.0-alpha",
            "0.7.14-alpha",
            "0.7.0",
            "0.10.1-alpha",
        ] {
            assert!(cleanroom_on_phone(good), "{good}");
        }
        // Before 0.5.16 it brings LWJGL 3.3.6 and names the game's profile.
        for older in ["0.5.15-alpha", "0.5.0-alpha", "0.4.0", "0.3.16-alpha"] {
            assert!(!cleanroom_on_phone(older), "{older}");
        }
    }

    #[test]
    fn every_cleanroom_build_is_offered() {
        for good in [
            "0.3.16-alpha",
            "0.4.0",
            "0.5.17-alpha",
            "0.6.0-alpha",
            "0.6.13-alpha",
            "0.7.14-alpha",
            "0.10.0-alpha",
            "1.0.0",
        ] {
            assert!(cleanroom_supported(good), "{good}");
        }
        for bad in ["0.2.9", "x.7.0", "../0.7.0", "", "14.23.5.2860", "47.2.0"] {
            assert!(!cleanroom_supported(bad), "{bad}");
        }
    }

    #[test]
    fn forge_betas_come_before_the_recommended_build() {
        let recommended = Some("1.21.1-52.1.0");
        assert!(forge_stable("1.21.1-52.1.0", recommended));
        assert!(forge_stable("1.21.1-52.1.20", recommended));
        assert!(!forge_stable("1.21.1-52.0.57", recommended));
        assert!(!forge_stable("26.3-64.0.1", None));
    }

    #[tokio::test]
    async fn cached_fetch_reuses_fresh_responses() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Counting(AtomicUsize);
        impl Fetch for Counting {
            fn fetch<'a>(
                &'a self,
                _url: &'a str,
                _etag: Option<&'a str>,
                _last_modified: Option<&'a str>,
                _max_bytes: usize,
            ) -> crate::catalog::source::FetchFuture<'a> {
                Box::pin(async move {
                    self.0.fetch_add(1, Ordering::SeqCst);
                    Ok(crate::catalog::source::Fetched {
                        not_modified: false,
                        etag: None,
                        last_modified: None,
                        body: br#"[{"version":"1.21.4"}]"#.to_vec(),
                    })
                })
            }
        }
        let cached = CachedFetch::new(Counting(AtomicUsize::new(0)));
        let first = cached
            .fetch(
                "https://meta.fabricmc.net/v2/versions/game",
                None,
                None,
                1024,
            )
            .await
            .unwrap();
        let second = cached
            .fetch(
                "https://meta.fabricmc.net/v2/versions/game",
                None,
                None,
                1024,
            )
            .await
            .unwrap();
        assert_eq!(first.body, second.body);
        assert_eq!(cached.inner().0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn every_forge_build_from_1_6_1_is_offered() {
        assert!(forge_supported("1.21.1", "1.21.1-52.1.0"));
        assert!(forge_supported("1.13.2", "1.13.2-25.0.223"));
        assert!(forge_supported("26.3", "26.3-64.0.1"));
        assert!(forge_supported("1.12.2", "1.12.2-14.23.5.2851"));
        assert!(forge_supported("1.12.2", "1.12.2-14.23.0.2486"));
        assert!(forge_supported("1.7.10", "1.7.10-10.13.4.1614-1.7.10"));
        assert!(forge_supported("1.7.10", "1.7.10-10.13.0.1150"));
        assert!(forge_supported("1.7.2", "1.7.2-10.12.0.967"));
        assert!(forge_supported("1.7.2", "1.7.2-10.12.2.1161-mc172"));
        assert!(forge_supported("1.10.2", "1.10.2-12.18.0.2001-1.10.0"));
        assert!(forge_supported("1.11", "1.11-13.19.1.2199"));
        assert!(forge_supported("1.8.8", "1.8.8-11.15.0.1655"));
        assert!(forge_supported("1.6.4", "1.6.4-9.11.1.1345"));
        assert!(forge_supported("1.6.2", "1.6.2-9.10.0.776"));
        assert!(forge_supported("1.6.1", "1.6.1-8.9.0.775"));
        // Two builds without an installer.
        assert!(!forge_supported("1.6.1", "1.6.1-8.9.0.749"));
        assert!(!forge_supported("1.6.1", "1.6.1-8.9.0.751"));
        // Before 1.6, as jar mods (stage 5).
        assert!(forge_supported("1.5.2", "1.5.2-7.8.1.738"));
        assert!(forge_supported("1.4.7", "1.4.7-6.6.2.534"));
        assert!(forge_supported("1.2.5", "1.2.5-3.4.9.171"));
        // Forge before 1.2.5 on ModLoader (stage 6).
        assert!(forge_supported("1.1", "1.1-1.3.4.29"));
        assert!(!forge_supported("1.3.2", "1.3.2-4.0.0.182"));
        assert!(!forge_supported("1.0", "1.0-1.0.0.1"));
        // A pre-release is not a release.
        assert!(!forge_supported(
            "1.7.10_pre4",
            "1.7.10_pre4-10.12.2.1149-prerelease"
        ));
        // The build must be for this game version, and a version at all.
        assert!(!forge_supported("1.7.10", "1.8.9-11.15.1.2318-1.8.9"));
        assert!(!forge_supported("1.21.1", "1.20.1-47.4.10"));
        assert!(!forge_supported("1.12.2", "1.12.2-"));
        assert!(!forge_supported("1.12.2", "1.12.2-../../x"));
        assert!(!forge_supported("1.12.2", "1.12.2-14 23"));
    }

    #[test]
    fn forge_build_matching_handles_branch_suffixes() {
        let builds_1710: Vec<String> = [
            "1.7.10-10.13.4.1558-1.7.10",
            "1.7.10-10.13.4.1614-1.7.10",
            "1.7.10-10.13.4.1614-new",
            "1.7.10-10.13.4.1492-1.7.10",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        // Prefers -{game} when both -{game} and another branch exist.
        assert_eq!(
            pick_forge_build(&builds_1710, "1.7.10", "1.7.10-10.13.4.1614").as_deref(),
            Some("1.7.10-10.13.4.1614-1.7.10")
        );
        // Exact match wins when caller already gave a branch suffix.
        assert_eq!(
            pick_forge_build(&builds_1710, "1.7.10", "1.7.10-10.13.4.1614-new").as_deref(),
            Some("1.7.10-10.13.4.1614-new")
        );
        // Does not falsely match a longer build number prefix (10.13.4.161 vs 10.13.4.1614).
        assert_eq!(
            pick_forge_build(&builds_1710, "1.7.10", "1.7.10-10.13.4.161"),
            None
        );

        let builds_110: Vec<String> = ["1.10-12.18.0.2000-1.10.0"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            pick_forge_build(&builds_110, "1.10", "1.10-12.18.0.2000").as_deref(),
            Some("1.10-12.18.0.2000-1.10.0")
        );

        let builds_172: Vec<String> = ["1.7.2-10.12.2.1161-mc172"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            pick_forge_build(&builds_172, "1.7.2", "1.7.2-10.12.2.1161").as_deref(),
            Some("1.7.2-10.12.2.1161-mc172")
        );
    }

    #[tokio::test]
    async fn forge_versions_mark_suffixed_promoted_builds_recommended_and_stable() {
        struct Stub;
        impl Fetch for Stub {
            fn fetch<'a>(
                &'a self,
                url: &'a str,
                _etag: Option<&'a str>,
                _last_modified: Option<&'a str>,
                _max_bytes: usize,
            ) -> crate::catalog::source::FetchFuture<'a> {
                Box::pin(async move {
                    let body = if url.ends_with("maven-metadata.json") {
                        br#"{
                            "1.7.10": [
                                "1.7.10-10.13.4.1558-1.7.10",
                                "1.7.10-10.13.4.1614-1.7.10"
                            ],
                            "1.10": [
                                "1.10-12.18.0.1999-1.10.0",
                                "1.10-12.18.0.2000-1.10.0"
                            ]
                        }"#
                        .to_vec()
                    } else {
                        br#"{
                            "promos": {
                                "1.7.10-recommended": "10.13.4.1614",
                                "1.10-latest": "12.18.0.2000"
                            }
                        }"#
                        .to_vec()
                    };
                    Ok(crate::catalog::source::Fetched {
                        not_modified: false,
                        etag: None,
                        last_modified: None,
                        body,
                    })
                })
            }
        }

        let v1710 = loader_versions(&Stub, LoaderKind::Forge, "1.7.10")
            .await
            .unwrap();
        assert_eq!(v1710.len(), 2);
        assert_eq!(v1710[0].id, "1.7.10-10.13.4.1614-1.7.10");
        assert!(v1710[0].recommended);
        assert!(v1710[0].stable);
        assert_eq!(v1710[1].id, "1.7.10-10.13.4.1558-1.7.10");
        assert!(!v1710[1].recommended);
        assert!(!v1710[1].stable);

        let v110 = loader_versions(&Stub, LoaderKind::Forge, "1.10")
            .await
            .unwrap();
        assert_eq!(v110[0].id, "1.10-12.18.0.2000-1.10.0");
        assert!(v110[0].recommended);
    }
}
