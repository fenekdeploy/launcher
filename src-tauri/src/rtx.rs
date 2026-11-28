//! RTX Remix in one click: NVIDIA's path-tracing renderer for Minecraft
//! 1.21.1 with Fabric, as an installation of its own.
//!
//! The launcher installs only the releases `shared/rtx-remix.json` pins, the newest
//! unless the player picks another: the jar from GitHub, else from our mirror,
//! checked by size and SHA-256 (from 0.1.0's archive, only the jar is read out, checked
//! the same way). Nothing else NVIDIA ships is run. NVIDIA's resource pack and
//! showcase world, when the release has them and the player keeps them, go into the
//! game folder as a pack and a world, checked the same way. The jar stays
//! in the launcher's own files, not in the installation's `mods/`, and the game
//! loads it from there (`fabric.addMods`), so a modpack or an import cannot put
//! another in its place.
//!
//! The jar unpacks NVIDIA's runtime (`remix-sdk/`, native code) into the game folder
//! on its first start and loads it from there on every start. Before every game
//! the launcher checks those files against the list it made from the verified jar,
//! and removes them when one differs, so the mod unpacks them again (`files.rs`).
//!
//! The runtime can send NVIDIA usage data and crash reports, which are on in its
//! own first-start guide. The launcher writes both off before the game unless the
//! player turned them on, keeps the reports from leaving otherwise, and removes the
//! crash dumps it leaves, which can hold the game's sign-in (`consent.rs`).

mod consent;
mod extras;
mod files;
pub mod list;

use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::compat::card::{Adapter, MAX_VALUE_CHARS};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::mods::content::LocalJar;
use crate::storage::paths::DataRoot;

pub use extras::ensure_extras;
pub use files::{ensure_jar, verified_jar};

/// The pinned releases (the security review checks each before it is added).
const PINS: &str = include_str!("../../shared/rtx-remix.json");
/// Where the archives are on GitHub; nothing else of NVIDIA's.
pub const RELEASES_PATH: &str = "/NVIDIAGameWorks/rtx-remix-minecraft/releases/download/";
/// Where CurseForge keeps its files: the resource pack and world NVIDIA put out with
/// 0.1.0 are there only.
pub const CURSEFORGE_PATH: &str = "/files/";
/// The mod's own ID in its jar.
pub const MOD_ID: &str = "rtx-remix-renderer";
/// The memory the installation starts with, MiB: what NVIDIA's installer gives it.
pub const HEAP_MIB: u32 = 2048;
/// Archives and jars bigger than this are not a release of this mod.
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
/// The most releases the list offers.
const MAX_RELEASES: usize = 8;

/// Mods that change rendering or chunk loading, which NVIDIA says the renderer
/// conflicts with; the game is not started beside them. Its own ID: a second copy.
pub const CONFLICTS: &[&str] = &[
    MOD_ID,
    "sodium",
    "iris",
    "embeddium",
    "rubidium",
    "nvidium",
    "indium",
    "vulkanmod",
    "canvas",
    "optifabric",
    "immediatelyfast",
    "entityculling",
    "moreculling",
    "enhancedblockentities",
    "c2me",
    "distanthorizons",
    "voxy",
    "bobby",
];

/// One pinned file: its address, or the jar's path in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinned {
    /// The archive's address, or the jar's path in the archive.
    pub at: String,
    pub sha256: String,
    pub size: u64,
}

/// A driver version as NVIDIA writes it: 616.92 is `(616, 92)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Driver(pub u32, pub u32);

impl std::fmt::Display for Driver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{:02}", self.0, self.1)
    }
}

/// A release the launcher installs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub game: String,
    /// The lowest Fabric Loader and Fabric API it runs with.
    pub fabric_loader: String,
    pub fabric_api: String,
    pub geforce: Driver,
    pub spark: Driver,
    /// The archive the jar is read out of; none when the jar is a file of its own.
    pub archive: Option<Pinned>,
    /// The jar: its address, or its path in [`Release::archive`].
    pub jar: Pinned,
    /// NVIDIA's resource pack, when the release has one.
    pub materials: Option<Pinned>,
    /// NVIDIA's showcase world and the folder it goes in under `saves/`.
    pub world: Option<(Pinned, String)>,
}

impl Release {
    /// What the install downloads for the jar.
    pub fn download(&self) -> &Pinned {
        self.archive.as_ref().unwrap_or(&self.jar)
    }

    /// The resource pack's file name, as it goes in `resourcepacks/`.
    pub fn materials_name(&self) -> Option<&str> {
        self.materials.as_ref()?.at.rsplit('/').next()
    }
}

/// The releases built into the launcher, newest first; empty when the list does not
/// read, which tests rule out.
fn built_in() -> &'static [Release] {
    static RELEASES: OnceLock<Vec<Release>> = OnceLock::new();
    RELEASES.get_or_init(|| parse(PINS).unwrap_or_default())
}

/// The signed list from the update server in use (`list.rs`): its serial, when it
/// stops holding, and its releases. Each list taken is kept for the rest of the
/// run, so a release handed out stays valid; a new one comes at most once per
/// update check and only with a higher serial.
static LISTED: RwLock<Option<(u64, u64, &'static [Release])>> = RwLock::new(None);

fn listed_serial() -> Option<u64> {
    LISTED.read().ok()?.map(|(serial, _, _)| serial)
}

/// Takes a list newer than the one in use. Its releases live as long as the
/// launcher, as the built-in ones do; a list already in use is not taken again, so
/// the list read at every routes check costs nothing more.
fn use_listed(listed: list::Listed) {
    let Ok(mut slot) = LISTED.write() else {
        return;
    };
    if slot.is_some_and(|(serial, _, _)| listed.serial <= serial) {
        return;
    }
    let releases: &'static [Release] = Box::leak(listed.releases.into_boxed_slice());
    *slot = Some((listed.serial, listed.expires, releases));
}

/// `0.1.10` as numbers, for comparing versions.
fn version_key(version: &str) -> Vec<u32> {
    version.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// The releases offered, newest first: the signed list's while it holds and its
/// newest release is not older than the launcher's own newest, else the built-in
/// ones. A list may take a release out again (a bad one NVIDIA withdrew).
pub fn releases() -> &'static [Release] {
    let listed = LISTED.read().ok().and_then(|slot| *slot);
    choose(built_in(), listed.map(|(_, e, r)| (e, r)), list::now())
}

/// [`releases`]: the list's (when it stops holding, its releases) or the built-in.
fn choose<'a>(
    built: &'a [Release],
    listed: Option<(u64, &'a [Release])>,
    now: u64,
) -> &'a [Release] {
    match listed {
        Some((expires, releases))
            if expires > now
                && releases.first().map(|r| version_key(&r.version))
                    >= built.first().map(|r| version_key(&r.version)) =>
        {
            releases
        }
        _ => built,
    }
}

/// The newest pinned release.
pub fn release() -> Option<&'static Release> {
    releases().first()
}

/// The pinned release of this version.
pub fn release_of(version: &str) -> Option<&'static Release> {
    releases().iter().find(|r| r.version == version)
}

/// The release an installation's record names, while it is still pinned.
pub fn release_for(record: &Record) -> Option<&'static Release> {
    release_of(&record.version).filter(|r| r.jar.sha256 == record.jar_sha256)
}

fn plain(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

fn sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn numbers(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `616.92`.
fn driver(text: &str) -> Option<Driver> {
    let (major, minor) = text.split_once('.')?;
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(major, 3) || !digits(minor, 2) {
        return None;
    }
    Some(Driver(major.parse().ok()?, minor.parse().ok()?))
}

fn pinned(value: &serde_json::Value, at: &str) -> Option<Pinned> {
    let at_value = value.get(at)?.as_str()?.to_owned();
    let sha = value.get("sha256")?.as_str()?.to_owned();
    let size = value.get("size")?.as_u64()?;
    (sha256(&sha) && size > 0 && size <= MAX_FILE).then_some(Pinned {
        at: at_value,
        sha256: sha,
        size,
    })
}

/// An address of NVIDIA's releases: on github.com, in the mod's own releases, a
/// plain file name with this ending.
fn release_url(at: &str, ending: &str) -> bool {
    let Ok(url) = url::Url::parse(at) else {
        return false;
    };
    let file = at.rsplit('/').next().unwrap_or_default();
    crate::net::SourcePolicy::RtxRemix.allows(&url)
        && url.host_str() == Some("github.com")
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path().starts_with(RELEASES_PATH)
        && url.path().matches('/').count() == 6
        && file.len() > ending.len()
        && file.ends_with(ending)
        && plain(file, 128)
}

/// A pinned file of NVIDIA's releases.
fn pinned_url(value: &serde_json::Value, ending: &str) -> Option<Pinned> {
    pinned(value, "url").filter(|p| release_url(&p.at, ending))
}

/// An address of a CurseForge file: `/files/<number>/<number>/<plain name>` on its
/// file host, for the pack and the world only, never the jar.
fn curseforge_url(at: &str, ending: &str) -> bool {
    let Ok(url) = url::Url::parse(at) else {
        return false;
    };
    let parts: Vec<&str> = url.path().split('/').collect();
    let number = |s: &str| !s.is_empty() && s.len() <= 6 && s.bytes().all(|b| b.is_ascii_digit());
    crate::net::SourcePolicy::RtxRemix.allows(&url)
        && url.host_str() == Some("mediafilez.forgecdn.net")
        && url.query().is_none()
        && url.fragment().is_none()
        && parts.len() == 5
        && parts[1] == "files"
        && number(parts[2])
        && number(parts[3])
        && parts[4].len() > ending.len()
        && parts[4].ends_with(ending)
        && plain(parts[4], 128)
}

/// A pinned pack or world: NVIDIA's releases or CurseForge.
fn pinned_extra(value: &serde_json::Value, ending: &str) -> Option<Pinned> {
    pinned(value, "url").filter(|p| release_url(&p.at, ending) || curseforge_url(&p.at, ending))
}

/// One release, every field checked as `rtx-files.ps1` does.
fn parse_release(value: &serde_json::Value) -> Option<Release> {
    let field = |name: &str| value.get(name)?.as_str().map(str::to_owned);
    let version = field("version").filter(|v| numbers(v))?;
    let game = field("game").filter(|v| plain(v, 32))?;
    let fabric_loader = field("fabricLoader").filter(|v| plain(v, 32))?;
    let fabric_api = field("fabricApi").filter(|v| plain(v, 64))?;
    let drivers = value.get("driver")?;
    let geforce = driver(drivers.get("geforce")?.as_str()?)?;
    let spark = driver(drivers.get("spark")?.as_str()?)?;
    let jar_value = value.get("jar")?;
    let (archive, jar) = match value.get("archive") {
        Some(archive) => {
            let archive = pinned_url(archive, ".zip")?;
            if jar_value.get("url").is_some() {
                return None;
            }
            let jar = pinned(jar_value, "path")?;
            let name = jar.at.strip_prefix("mods/")?;
            if !name.ends_with(".jar") || !plain(name, 128) {
                return None;
            }
            (Some(archive), jar)
        }
        None => {
            if jar_value.get("path").is_some() {
                return None;
            }
            (None, pinned_url(jar_value, ".jar")?)
        }
    };
    let materials = match value.get("materials") {
        Some(v) => Some(pinned_extra(v, ".zip")?),
        None => None,
    };
    let world = match value.get("world") {
        Some(v) => {
            let folder = v.get("folder")?.as_str()?;
            let plain_folder = !folder.is_empty()
                && folder.len() <= 64
                && folder == folder.trim()
                && folder
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'));
            if !plain_folder {
                return None;
            }
            Some((pinned_extra(v, ".zip")?, folder.to_owned()))
        }
        None => None,
    };
    Some(Release {
        version,
        game,
        fabric_loader,
        fabric_api,
        geforce,
        spark,
        archive,
        jar,
        materials,
        world,
    })
}

/// Every release of the list, newest first: none when any of them is off, two have
/// one version, or there are none or too many.
pub(crate) fn parse(text: &str) -> Option<Vec<Release>> {
    if text.len() > 64 * 1024 {
        return None;
    }
    let list: serde_json::Value = serde_json::from_str(text).ok()?;
    let values = list.get("releases")?.as_array()?;
    if values.is_empty() || values.len() > MAX_RELEASES {
        return None;
    }
    let releases: Vec<Release> = values.iter().map(parse_release).collect::<Option<_>>()?;
    let mut versions: Vec<&str> = releases.iter().map(|r| r.version.as_str()).collect();
    versions.sort_unstable();
    versions.dedup();
    (versions.len() == releases.len()).then_some(releases)
}

/// Which card the runtime runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// GeForce RTX 30 and newer.
    GeForce,
    /// RTX Spark, with its own lowest driver.
    Spark,
}

/// The card kind from its name, like `NVIDIA GeForce RTX 5070 Laptop GPU`.
fn kind(name: &str) -> Option<Kind> {
    if name.chars().count() > MAX_VALUE_CHARS {
        return None;
    }
    let name = name.to_ascii_lowercase();
    let words: Vec<&str> = name.split_whitespace().collect();
    let at = words.iter().position(|w| *w == "rtx")?;
    let next = words.get(at + 1)?;
    if *next == "spark" {
        return Some(Kind::Spark);
    }
    let number: u32 = (next.len() == 4 && next.bytes().all(|b| b.is_ascii_digit()))
        .then(|| next.parse().ok())
        .flatten()?;
    (words.contains(&"geforce") && number >= 3000).then_some(Kind::GeForce)
}

/// NVIDIA's version from Windows' `DriverVersion`: `32.0.16.1692` is 616.92 (the
/// last digit of the third part and the fourth part).
fn nvidia_driver(windows: &str) -> Option<Driver> {
    let parts: Vec<&str> = windows.trim().split('.').collect();
    if parts.len() != 4
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let third: u32 = parts[2].parse().ok()?;
    let fourth: u32 = parts[3].parse().ok()?;
    if fourth > 9999 {
        return None;
    }
    let whole = (third % 10) * 10_000 + fourth;
    Some(Driver(whole / 100, whole % 100))
}

/// Whether this computer can run the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    Ready,
    /// The card can, its driver is older than the runtime starts on.
    OldDriver,
    /// No GeForce RTX 30 or newer, nor RTX Spark.
    NoCard,
    /// Not Windows: the runtime is for Windows only.
    NotWindows,
}

/// The check before the installation is made, and before every game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardCheck {
    pub fit: Fit,
    /// The card's name as Windows has it, when it is one the runtime runs on.
    pub card: Option<String>,
    /// Its driver and the lowest one the runtime starts on, like `616.92`.
    pub driver: Option<String>,
    pub needs: Option<String>,
}

/// The best of this computer's cards for the runtime.
pub fn check_cards(adapters: &[Adapter], release: &Release) -> CardCheck {
    let mut old: Option<CardCheck> = None;
    for adapter in adapters.iter().take(crate::compat::card::MAX_ADAPTERS) {
        if !adapter
            .hardware
            .trim()
            .to_ascii_lowercase()
            .starts_with("pci\\ven_10de")
        {
            continue;
        }
        let Some(kind) = kind(&adapter.name) else {
            continue;
        };
        let needs = match kind {
            Kind::GeForce => release.geforce,
            Kind::Spark => release.spark,
        };
        let have = nvidia_driver(&adapter.driver);
        let check = CardCheck {
            fit: if have.is_some_and(|h| h >= needs) {
                Fit::Ready
            } else {
                Fit::OldDriver
            },
            card: Some(adapter.name.trim().to_owned()),
            driver: have.map(|d| d.to_string()),
            needs: Some(needs.to_string()),
        };
        if check.fit == Fit::Ready {
            return check;
        }
        old.get_or_insert(check);
    }
    old.unwrap_or(CardCheck {
        fit: Fit::NoCard,
        card: None,
        driver: None,
        needs: None,
    })
}

/// This computer's check.
pub fn this_computer(release: &Release) -> CardCheck {
    if !cfg!(windows) {
        return CardCheck {
            fit: Fit::NotWindows,
            card: None,
            driver: None,
            needs: None,
        };
    }
    check_cards(&crate::compat::card::adapters(), release)
}

/// What the installation keeps about the renderer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// The release installed.
    pub version: String,
    /// Its jar, as pinned.
    pub jar_sha256: String,
    /// The player let the runtime send NVIDIA usage data and crash reports; off
    /// unless they turn it on.
    #[serde(default)]
    pub reports: bool,
    /// NVIDIA's resource pack goes in and is turned on.
    #[serde(default)]
    pub materials: bool,
    /// NVIDIA's showcase world goes in.
    #[serde(default)]
    pub world: bool,
}

impl Record {
    /// The record for a release, with the pack and the world the player kept, when
    /// the release has them.
    pub fn new(release: &Release, materials: bool, world: bool) -> Self {
        Self {
            version: release.version.clone(),
            jar_sha256: release.jar.sha256.clone(),
            reports: false,
            materials: materials && release.materials.is_some(),
            world: world && release.world.is_some(),
        }
    }

    /// The record moved to a release, maybe another, with the player's new choices
    /// of the pack and the world (only where that release has them); their choice
    /// about NVIDIA's reports stays.
    pub fn moved_to(&self, release: &Release, materials: bool, world: bool) -> Self {
        Self {
            reports: self.reports,
            ..Self::new(release, materials, world)
        }
    }
}

/// The mods of [`CONFLICTS`] turned on in the installation's `mods/`, by their IDs
/// (inside another jar too).
pub fn conflicts(local: &[LocalJar]) -> Vec<String> {
    // And those our server knows of since this launcher was built.
    let more = crate::signed_data::mod_knowledge::rtx_conflicts();
    let mut found: Vec<String> = local
        .iter()
        .filter(|jar| !jar.path.ends_with(".disabled"))
        .flat_map(|jar| jar.manifests.iter())
        .flat_map(|m| m.mods.iter())
        .filter(|m| CONFLICTS.contains(&m.id.as_str()) || more.contains(&m.id))
        .map(|m| m.id.clone())
        .collect();
    found.sort();
    found.dedup();
    found.truncate(8);
    found
}

/// The jars turned on in `mods/`, with what they say they are.
pub fn local_mods(mods: &Path) -> Vec<LocalJar> {
    const MAX_JARS: usize = 2000;
    const MAX_JAR: u64 = 512 * 1024 * 1024;
    let Ok(entries) = std::fs::read_dir(mods) else {
        return Vec::new();
    };
    entries
        .flatten()
        .take(MAX_JARS)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let meta = std::fs::symlink_metadata(entry.path()).ok()?;
            if !name.to_ascii_lowercase().ends_with(".jar")
                || !meta.is_file()
                || meta.len() > MAX_JAR
            {
                return None;
            }
            let file = std::fs::File::open(entry.path()).ok()?;
            Some(LocalJar {
                natives: mod_meta::Natives::default(),
                path: format!("mods/{name}"),
                manifests: mod_meta::read(std::io::BufReader::new(file)),
            })
        })
        .collect()
}

/// What a game with the renderer gets.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Launch {
    pub jvm: Vec<String>,
    pub env: Vec<(&'static str, String)>,
}

/// Readies a game with the renderer: the pinned jar, the runtime's files checked,
/// NVIDIA's reports as the player chose, earlier crash dumps removed.
pub async fn prepare(
    root: &DataRoot,
    game_dir: &Path,
    java: &Path,
    record: &Record,
) -> LauncherResult<Launch> {
    if !cfg!(windows) {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedPlatform,
            "RTX Remix runs on Windows only.",
        ));
    }
    let release = release_for(record).ok_or_else(|| {
        LauncherError::new(
            ErrorCode::RepairRequired,
            "This RTX Remix release is no longer available. Choose another version.",
        )
    })?;
    let (root, game_dir, java) = (root.clone(), game_dir.to_path_buf(), java.to_path_buf());
    let release = release.clone();
    let reports = record.reports;
    tokio::task::spawn_blocking(move || {
        let found = conflicts(&local_mods(&game_dir.join("mods")));
        if !found.is_empty() {
            return Err(LauncherError::new(
                ErrorCode::InvalidInput,
                "Mods that change rendering don’t work with RTX Remix. Turn them off.",
            )
            .with_detail("mods", found.join(", ")));
        }
        let jar = verified_jar(&root, &release).ok_or_else(|| {
            LauncherError::new(
                ErrorCode::RepairRequired,
                "RTX Remix files are missing or damaged. Repair the installation.",
            )
        })?;
        files::check_runtime(&root, &release, &game_dir)
            .map_err(|e| LauncherError::from_io(&e, "Checking the RTX Remix files"))?;
        consent::clear_reports(&game_dir);
        let roots: Vec<PathBuf> = [Some(game_dir.clone()), java.parent().map(Path::to_path_buf)]
            .into_iter()
            .flatten()
            .collect();
        if let Some(dir) = consent::settings_dir() {
            // Never stops the game: the reports are also kept from leaving below.
            let _ = consent::write(&dir, &roots, reports);
        }
        let mut launch = Launch {
            jvm: vec![format!(
                "-Dfabric.addMods={}",
                jar.to_str()
                    .ok_or_else(|| LauncherError::internal("Couldn’t read the path."))?
            )],
            env: Vec::new(),
        };
        if !reports {
            launch
                .env
                .push((consent::DSN_VAR, consent::NOWHERE.to_owned()));
        }
        Ok(launch)
    })
    .await
    .map_err(|_| LauncherError::internal("Preparing RTX Remix stopped unexpectedly."))?
}

/// After every game: in a game folder the renderer ran in, its crash dumps and
/// waiting reports go.
pub fn after_game(game_dir: &Path) {
    if game_dir.join(files::SDK_DIR).exists() || game_dir.join("rtx-remix").exists() {
        consent::clear_reports(game_dir);
    }
}

#[cfg(test)]
mod tests;
