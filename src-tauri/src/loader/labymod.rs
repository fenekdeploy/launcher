//! LabyMod: LabyMedia's closed client, installed from its own servers the way
//! its launcher does, but only as builds the security review has read.
//!
//! LabyMod publishes a build as a manifest (`api/v1/manifest/<channel>/latest.json`)
//! naming its core jar, its asset jars and a version profile per game version, and a
//! list of its libraries. The launcher reads none of these moving lists: each build it
//! installs is pinned in `shared/labymod.json` (or the signed kind `labymod`, which
//! replaces it), every file by the SHA-1 and size `scripts/labymod-pin.mjs`
//! measured. A file is taken only when it matches, from LabyMod's host first and our
//! mirror as the fallback. A signed list with no builds turns LabyMod off without a
//! launcher update.
//!
//! The profile is a whole game profile: Mojang's libraries without the ones LabyMod
//! brings newer copies of (LWJGL among them), and LaunchWrapper as the main class.
//! LabyMod would download its LWJGL itself when it starts (`isolated_libraries`, no
//! hashes); the launcher puts the pinned copies where it looks for them
//! (`labymod-neo/libraries/`), with its asset jars (`labymod-neo/assets/`).
//!
//! The host is written here, not in the data: the list can only name files under it.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use serde::Deserialize;
use serde_json::Value;

use super::LoaderKind;
use super::manifest::not_for_game;
use super::meta::LoaderVersion;
use super::valid_version;
use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// LabyMod's addon store: an addon jar by its SHA-1.
const STORE: &str = "https://flintmc.net/api/client-store/fetch-jar-by-hash/";

/// The maven repositories LabyMod's addons name; an addon library comes from one of
/// these or from nowhere.
pub const ADDON_REPOSITORIES: &[&str] = &[
    "https://maven.laby.net/api/v1/maven/release/",
    "https://jitpack.io/",
    "https://repo.maven.apache.org/maven2/",
    "https://repo.spongepowered.org/repository/maven-public/",
];

/// LabyMod's file host; every file of a build is under it.
pub const HOST: &str = "releases.r2.labymod.net";
const BASE: &str = "https://releases.r2.labymod.net";
/// The class every LabyMod profile starts.
pub const MAIN_CLASS: &str = "net.minecraft.launchwrapper.Launch";
/// The folder in the game folder LabyMod keeps its own files in.
pub const FOLDER: &str = "labymod-neo";
const BUILT_IN: &str = include_str!("../../../shared/labymod.json");

/// Bounds of a list: builds, game versions, files and one file's size.
const MAX_BUILDS: usize = 4;
const MAX_GAMES: usize = 64;
const MAX_ASSETS: usize = 32;
const MAX_LIBRARIES: usize = 400;
const MAX_ISOLATED: usize = 400;
const MAX_PATCHES: usize = 32;
const MAX_ADDONS: usize = 400;
const MAX_ADDON_LIBRARIES: usize = 600;
pub const MAX_FILE: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct List {
    #[serde(rename = "_comment", default)]
    _comment: Vec<String>,
    pub builds: Vec<Build>,
    /// Game versions where the launcher's own mod was seen working inside LabyMod
    /// (skins, safe chat, time left): only these are offered while the parental
    /// control is on.
    #[serde(default)]
    pub parental: Vec<String>,
    /// The systems LabyMod is offered on (`linux`, `windows`, `macos`): each only once a
    /// build was seen running there, its natives, links and processes checked.
    #[serde(default)]
    pub systems: Vec<String>,
    /// Every addon of LabyMod's store (Flint), pinned: LabyMod loads an addon jar only
    /// when it is here and not held back (the guard in the compat agent checks it).
    #[serde(default)]
    pub addons: Vec<Addon>,
    /// The maven libraries those addons name, which LabyMod loads from
    /// `labymod-neo/libraries/<path>`.
    #[serde(default)]
    pub addon_libraries: Vec<AddonLibrary>,
}

/// One addon of the store.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Addon {
    pub namespace: String,
    pub sha1: String,
    pub sha256: String,
    pub size: u64,
    /// One LabyMod installs with itself: the launcher puts it in place.
    #[serde(default)]
    pub bundled: bool,
    /// Paths of `addon_libraries` it needs.
    #[serde(default)]
    pub libraries: Vec<String>,
    #[serde(default)]
    pub flag: Option<Flag>,
}

/// What the security review holds an addon back from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Flag {
    /// Never loads.
    Blocked,
    /// Does not load while the parental control is on.
    NoParental,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddonLibrary {
    pub path: String,
    /// Under one of [`ADDON_REPOSITORIES`].
    pub url: String,
    pub sha1: String,
    pub sha256: String,
    pub size: u64,
}

/// A method of LabyMod's core the guard empties: one of the ways it updates
/// itself during play.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub class: String,
    pub method: String,
    pub descriptor: String,
}

impl Patch {
    fn valid(&self) -> bool {
        let plain = |t: &str, extra: &[u8]| {
            (1..=256).contains(&t.len())
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/$_".contains(&b) || extra.contains(&b))
        };
        plain(&self.class, b"")
            && plain(&self.method, b"")
            && self.descriptor.starts_with('(')
            && plain(&self.descriptor, b"();[")
    }
}

/// One pinned build.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// LabyMod's own version (`50.3`), the id players see.
    pub version: String,
    /// The commit LabyMod names the build's files by.
    pub commit: String,
    pub channel: String,
    pub core: File,
    pub assets: BTreeMap<String, File>,
    pub games: Vec<Game>,
    pub libraries: Vec<Library>,
    pub isolated: Vec<Isolated>,
    pub patches: Vec<Patch>,
    /// More methods the guard empties while the parental control is on: LabyConnect,
    /// LabyMod's own chat with anyone, outside the safe chat.
    pub parental_patches: Vec<Patch>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub sha1: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub game: String,
    pub java: u16,
    pub profile: File,
}

/// A library on the class path, under `<BASE>/libraries/`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub name: String,
    pub path: String,
    pub sha1: String,
    pub sha256: String,
    pub size: u64,
}

/// A library LabyMod loads itself from `labymod-neo/libraries/<path>`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Isolated {
    pub path: String,
    pub sha1: String,
    pub sha256: String,
    pub size: u64,
    pub games: Games,
}

/// The game versions an isolated library is for.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Games {
    /// `"all"`: every game version of the build.
    All(String),
    Some(Vec<String>),
}

impl Isolated {
    pub fn for_game(&self, game: &str) -> bool {
        match &self.games {
            Games::All(_) => true,
            Games::Some(list) => list.iter().any(|g| g == game),
        }
    }
}

fn sha1_ok(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn sha256_ok(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn sums_ok(sha1: &str, sha256: &str, size: u64) -> bool {
    sha1_ok(sha1) && sha256_ok(sha256) && (1..=MAX_FILE).contains(&size)
}

fn file_ok(file: &File) -> bool {
    sums_ok(&file.sha1, &file.sha256, file.size)
}

/// A library path: 2 to 16 parts of letters, digits and `._+-`, ending in `.jar`,
/// none of them `.` or `..`.
pub fn path_ok(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    path.len() <= 300
        && (2..=16).contains(&parts.len())
        && path.ends_with(".jar")
        && parts.iter().all(|p| {
            !p.is_empty()
                && *p != "."
                && *p != ".."
                && !p.starts_with('.')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
        })
}

fn word_ok(text: &str, max: usize, first_digit: bool) -> bool {
    (1..=max).contains(&text.len())
        && text.bytes().next().is_some_and(|b| {
            if first_digit {
                b.is_ascii_digit()
            } else {
                b.is_ascii_lowercase()
            }
        })
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

impl Build {
    fn valid(&self) -> bool {
        let games_ok = !self.games.is_empty()
            && self.games.len() <= MAX_GAMES
            && self.games.iter().all(|g| {
                valid_version(&g.game) && matches!(g.java, 21 | 25) && file_ok(&g.profile)
            });
        let mut seen = std::collections::BTreeSet::new();
        let unique_games = self.games.iter().all(|g| seen.insert(g.game.as_str()));
        let isolated_ok = self.isolated.len() <= MAX_ISOLATED
            && self.isolated.iter().all(|l| {
                path_ok(&l.path)
                    && sums_ok(&l.sha1, &l.sha256, l.size)
                    && match &l.games {
                        Games::All(word) => word == "all",
                        Games::Some(list) => {
                            !list.is_empty()
                                && list.len() <= MAX_GAMES
                                && list.iter().all(|g| valid_version(g))
                        }
                    }
            });
        word_ok(&self.version, 32, true)
            && (8..=40).contains(&self.commit.len())
            && self
                .commit
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && matches!(self.channel.as_str(), "production" | "snapshot")
            && file_ok(&self.core)
            && self.assets.len() <= MAX_ASSETS
            && self
                .assets
                .iter()
                .all(|(name, file)| word_ok(name, 32, false) && file_ok(file))
            && games_ok
            && unique_games
            && !self.libraries.is_empty()
            && self.libraries.len() <= MAX_LIBRARIES
            && self.libraries.iter().all(|l| {
                path_ok(&l.path)
                    && super::coordinate::Coordinate::parse(&l.name).is_ok()
                    && sums_ok(&l.sha1, &l.sha256, l.size)
            })
            && isolated_ok
            && !self.patches.is_empty()
            && self.patches.len() <= MAX_PATCHES
            && self.patches.iter().all(Patch::valid)
            && !self.parental_patches.is_empty()
            && self.parental_patches.len() <= MAX_PATCHES
            && self.parental_patches.iter().all(Patch::valid)
    }

    /// The core jar's address.
    pub fn core_url(&self) -> String {
        format!(
            "{BASE}/api/v1/download/labymod4/{}/{}.jar",
            self.channel, self.commit
        )
    }

    /// The core jar in the Maven tree: one path per build, as each build's jar differs.
    pub fn core_path(&self) -> String {
        format!(
            "net/labymod/LabyMod/4-{commit}/LabyMod-4-{commit}.jar",
            commit = self.commit
        )
    }

    pub fn core_name(&self) -> String {
        format!("net.labymod:LabyMod:4-{}", self.commit)
    }

    /// An asset jar's address.
    pub fn asset_url(&self, name: &str, file: &File) -> String {
        format!(
            "{BASE}/api/v1/download/assets/labymod4/{}/{}/{name}/{}.jar",
            self.channel, self.commit, file.sha1
        )
    }

    /// The game version's profile address.
    pub fn profile_url(&self, game: &str) -> String {
        format!(
            "{BASE}/api/v1/download/manifest/labymod4/{}/{game}/{}.json",
            self.channel, self.commit
        )
    }

    pub fn game(&self, game: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.game == game)
    }
}

/// A library's address.
pub fn library_url(path: &str) -> String {
    format!("{BASE}/libraries/{path}")
}

/// Reads a list, with every bound; `None` refuses it whole.
pub fn read(value: &Value) -> Option<List> {
    let list: List = serde_json::from_value(value.clone()).ok()?;
    let mut versions = std::collections::BTreeSet::new();
    let ok = list.builds.len() <= MAX_BUILDS
        && list.builds.iter().all(Build::valid)
        && list
            .builds
            .iter()
            .all(|b| versions.insert(b.version.as_str()))
        && list.parental.len() <= MAX_GAMES
        && list.parental.iter().all(|g| valid_version(g))
        && list.systems.len() <= SYSTEMS.len()
        && list.systems.iter().all(|s| SYSTEMS.contains(&s.as_str()))
        && list.addons.len() <= MAX_ADDONS
        && list.addon_libraries.len() <= MAX_ADDON_LIBRARIES
        && list.addon_libraries.iter().all(|l| {
            path_ok(&l.path)
                && sums_ok(&l.sha1, &l.sha256, l.size)
                && ADDON_REPOSITORIES
                    .iter()
                    .any(|r| l.url.strip_prefix(r) == Some(l.path.as_str()))
        })
        && list.addons.iter().all(|a| {
            word_ok(&a.namespace, 64, false)
                && sums_ok(&a.sha1, &a.sha256, a.size)
                && a.libraries.len() <= 64
                && a.libraries
                    .iter()
                    .all(|p| list.addon_libraries.iter().any(|l| &l.path == p))
        });
    ok.then_some(list)
}

fn built_in() -> Arc<List> {
    static CELL: OnceLock<Arc<List>> = OnceLock::new();
    Arc::clone(CELL.get_or_init(|| {
        let value: Value = serde_json::from_str(BUILT_IN).expect("shared/labymod.json");
        Arc::new(read(&value).expect("shared/labymod.json is within its bounds"))
    }))
}

/// The list in use: the signed one while it holds and reads, else the built-in one.
pub fn list() -> Arc<List> {
    crate::signed_data::current(crate::signed_data::LABYMOD)
        .and_then(|data| read(&data))
        .map_or_else(built_in, Arc::new)
}

/// The systems the list may name.
const SYSTEMS: &[&str] = &["linux", "windows", "macos"];

/// Whether LabyMod runs on this system: never on a phone, and elsewhere only
/// on a system the list names, once a build was checked there. An installation that
/// reaches another system (a synced recipe, a copied data folder) neither installs nor
/// starts. A debug build (the Game test's harness, never a release) may be told with
/// `LAUNCHER_LABYMOD_ANY_SYSTEM=1` to run it anyway: that is the check before a system
/// is named.
fn runs_here(list: &List) -> bool {
    let os = std::env::consts::OS;
    os != "android"
        && (list.systems.iter().any(|s| s == os)
            || (cfg!(debug_assertions)
                && std::env::var("LAUNCHER_LABYMOD_ANY_SYSTEM").is_ok_and(|v| v == "1")))
}

/// Game versions LabyMod is offered on: none where it does not run.
pub fn game_versions() -> Vec<String> {
    let list = list();
    if !runs_here(&list) {
        return Vec::new();
    }
    let mut games: Vec<String> = Vec::new();
    for build in &list.builds {
        for game in &build.games {
            if !games.contains(&game.game) {
                games.push(game.game.clone());
            }
        }
    }
    games
}

/// The builds for a game version, the newest first and recommended.
pub fn loader_versions(game: &str) -> LauncherResult<Vec<LoaderVersion>> {
    if !valid_version(game) {
        return Err(LauncherError::invalid_input("Choose a Minecraft version."));
    }
    if cfg!(target_os = "android") {
        return Ok(Vec::new());
    }
    Ok(list()
        .builds
        .iter()
        .filter(|b| b.game(game).is_some())
        .enumerate()
        .map(|(i, b)| LoaderVersion {
            id: b.version.clone(),
            label: b.version.clone(),
            stable: true,
            recommended: i == 0,
        })
        .collect())
}

/// The pinned build `version`, with `game` in it.
pub fn build(game: &str, version: &str) -> LauncherResult<Build> {
    build_in(&list(), game, version)
}

fn build_in(list: &List, game: &str, version: &str) -> LauncherResult<Build> {
    if !runs_here(list) {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedPlatform,
            "LabyMod isn’t available on this system yet.",
        ));
    }
    // The build the installation was made with, while the list still pins it;
    // otherwise the newest pinned build for its game (the list is newest first): an
    // installation moves on with the list, as LabyMod updates itself, instead of
    // failing once its build is no longer pinned.
    list.builds
        .iter()
        .find(|b| b.version == version && b.game(game).is_some())
        .or_else(|| list.builds.iter().find(|b| b.game(game).is_some()))
        .cloned()
        .ok_or_else(|| not_for_game(LoaderKind::LabyMod))
}

/// Whether the launcher's own mod (its agent) was seen working inside LabyMod on
/// `game`: skins, the safe chat and the time left. Only there LabyMod gets it, and only
/// there LabyMod may start while the parental control is on.
pub fn agent_checked(game: &str) -> bool {
    list().parental.iter().any(|g| g == game) || live_test_checks(game)
}

/// The Game test's check that comes before a game is named in the list's `parental`
/// (tests/live_gametest.rs, `GAMETEST_PARENTAL`): only a build with the `live-test`
/// feature, which no release has, takes the game from `LAUNCHER_LABYMOD_PARENTAL`.
#[cfg(feature = "live-test")]
fn live_test_checks(game: &str) -> bool {
    std::env::var("LAUNCHER_LABYMOD_PARENTAL").is_ok_and(|v| v == game)
}

#[cfg(not(feature = "live-test"))]
fn live_test_checks(_game: &str) -> bool {
    false
}

/// The classifier's OS and processor of an isolated library's file name
/// (`lwjgl-3.4.3-natives-windows-arm64.jar`), or `None` for a plain jar. Mojang's
/// names: `windows`, `linux`, `osx`; processors `x86_64`, `arm64`, `x86`, `arm32`.
pub fn native_target(path: &str) -> Option<(&'static str, &'static str)> {
    let name = path.rsplit('/').next()?.strip_suffix(".jar")?;
    let (_, classifier) = name.rsplit_once("-natives-")?;
    Some(match classifier {
        "windows" => ("windows", "x86_64"),
        "windows-x86" => ("windows", "x86"),
        "windows-arm64" => ("windows", "arm64"),
        "linux" => ("linux", "x86_64"),
        "linux-arm64" => ("linux", "arm64"),
        "linux-arm32" => ("linux", "arm32"),
        "macos" => ("osx", "x86_64"),
        "macos-arm64" => ("osx", "arm64"),
        _ => ("unknown", "unknown"),
    })
}

impl Addon {
    /// Its address in LabyMod's store.
    pub fn url(&self) -> String {
        format!("{STORE}{}", self.sha1)
    }

    /// Whether it may load: never when blocked, and not under the parental control
    /// when so flagged.
    pub fn allowed(&self, parental: bool) -> bool {
        match self.flag {
            None => true,
            Some(Flag::Blocked) => false,
            Some(Flag::NoParental) => !parental,
        }
    }
}

impl List {
    /// The bundled addons the launcher puts in place, and the libraries of every addon
    /// that may load at all, bundled or one a player installs from LabyMod's store:
    /// LabyMod's own downloads are off, so they are in place before it starts.
    /// A blocked addon's libraries are not.
    pub fn bundled(&self) -> (Vec<&Addon>, Vec<&AddonLibrary>) {
        let addons: Vec<&Addon> = self
            .addons
            .iter()
            .filter(|a| a.bundled && a.allowed(false))
            .collect();
        let libraries = self
            .addon_libraries
            .iter()
            .filter(|l| {
                self.addons
                    .iter()
                    .any(|a| a.allowed(false) && a.libraries.contains(&l.path))
            })
            .collect();
        (addons, libraries)
    }
}

/// Whether `name` (a path under [`FOLDER`]) is a file the launcher places there: an
/// asset jar (`assets/<name>.jar`), a library (`libraries/<path>`, LabyMod's own or an
/// addon's) or a bundled addon (`addons/bundled/<namespace>.jar`).
pub fn placed_name(name: &str) -> bool {
    let list = list();
    if let Some(namespace) = name
        .strip_prefix("addons/bundled/")
        .and_then(|n| n.strip_suffix(".jar"))
    {
        return list.bundled().0.iter().any(|a| a.namespace == namespace);
    }
    if let Some(path) = name.strip_prefix("libraries/")
        && list.bundled().1.iter().any(|l| l.path == path)
    {
        return true;
    }
    if let Some(asset) = name
        .strip_prefix("assets/")
        .and_then(|n| n.strip_suffix(".jar"))
    {
        return list.builds.iter().any(|b| b.assets.contains_key(asset));
    }
    if let Some(path) = name.strip_prefix("libraries/") {
        return list
            .builds
            .iter()
            .any(|b| b.isolated.iter().any(|l| l.path == path));
    }
    false
}

/// Removes from LabyMod's asset folder in `game_dir` the files `build` does not name, such
/// as an earlier build's: its guard stops the game for each. Folders stay, and a link in
/// the way is never followed. A file that cannot go is left for the guard to name.
pub fn clear_other_assets(game_dir: &std::path::Path, build: &Build) {
    let way = format!("{FOLDER}/assets/x");
    if !crate::sandbox::plain_way(game_dir, std::path::Path::new(&way)) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(game_dir.join(FOLDER).join("assets")) else {
        return;
    };
    // Windows and macOS find a file whatever the case of its name.
    let same = |a: &str, b: &str| {
        a == b || (cfg!(any(windows, target_os = "macos")) && a.eq_ignore_ascii_case(b))
    };
    for entry in entries.flatten() {
        let named = entry.file_name().to_str().is_some_and(|name| {
            build
                .assets
                .keys()
                .any(|asset| same(&format!("{asset}.jar"), name))
        });
        if !named && entry.file_type().is_ok_and(|t| !t.is_dir()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Whether an isolated library belongs on this computer: plain jars everywhere, natives
/// only for this system and processor.
pub fn here(path: &str) -> bool {
    match native_target(path) {
        None => true,
        Some((os, arch)) => os == this_os() && arch == this_arch(),
    }
}

fn this_os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "osx",
        other => other,
    }
}

fn this_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "arm" => "arm32",
        other => other,
    }
}

/// The profile's arguments the launcher takes from it, after the game's own: the
/// `-Dnet.labymod.*` properties of [`PROPERTIES`] and the module openings LabyMod asks for, and
/// LaunchWrapper's `--dummyMinecraftClass`. Anything else in the profile is Mojang's
/// own and comes from the game's descriptor instead.
/// The `-Dnet.labymod.<key>` properties a profile may set.
const PROPERTIES: &[&str] = &["running-version"];

pub fn extra_arguments(profile: &Value, game: &str) -> LauncherResult<(Vec<Value>, Vec<Value>)> {
    let bad = || crate::install::descriptor::unsupported("LabyMod arguments");
    let list = |key: &str| -> LauncherResult<Vec<Value>> {
        match profile.pointer(&format!("/arguments/{key}")) {
            Some(Value::Array(items)) => Ok(items.clone()),
            _ => Err(bad()),
        }
    };
    let mut jvm = Vec::new();
    for item in list("jvm")? {
        let Some(text) = item.as_str() else {
            continue;
        };
        if let Some(rest) = text.strip_prefix("-Dnet.labymod.") {
            let (key, value) = rest.split_once('=').ok_or_else(bad)?;
            let plain = |t: &str, max: usize| {
                (1..=max).contains(&t.len())
                    && t.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            };
            // Only the keys LabyMod's profiles set: never its development switches
            // (`dev-environment`, `addon-dev-environment`, `obfuscated-jar-path`).
            if !PROPERTIES.contains(&key) || !plain(value, 64) {
                return Err(bad());
            }
            jvm.push(Value::String(text.to_owned()));
        } else if let Some(rest) = text.strip_prefix("--add-opens=") {
            // `java.base/java.net=ALL-UNNAMED`: a JDK module's package, to the class path.
            let (target, to) = rest.split_once('=').ok_or_else(bad)?;
            let (module, package) = target.split_once('/').ok_or_else(bad)?;
            let java_name = |t: &str| {
                t.starts_with("java.")
                    && t.len() <= 64
                    && t.bytes().all(|b| b.is_ascii_lowercase() || b == b'.')
            };
            if !java_name(module) || !java_name(package) || to != "ALL-UNNAMED" {
                return Err(bad());
            }
            jvm.push(Value::String(text.to_owned()));
        }
    }
    if !jvm
        .iter()
        .any(|a| a.as_str() == Some(&format!("-Dnet.labymod.running-version={game}")))
    {
        return Err(bad());
    }
    let mut game_args = Vec::new();
    let items = list("game")?;
    let mut iter = items.iter();
    while let Some(item) = iter.next() {
        if item.as_str() == Some("--dummyMinecraftClass") {
            let class = iter.next().and_then(Value::as_str).ok_or_else(bad)?;
            if !crate::install::descriptor::valid_main_class(class) {
                return Err(bad());
            }
            game_args.push(Value::String("--dummyMinecraftClass".to_owned()));
            game_args.push(Value::String(class.to_owned()));
        }
    }
    Ok((jvm, game_args))
}

#[cfg(test)]
mod tests;

/// One run of LabyMod, as the guard in the compat agent reads it.
pub struct GuardRun<'a> {
    pub build: &'a Build,
    pub game: &'a str,
    /// The game folder's [`FOLDER`].
    pub folder: &'a std::path::Path,
    /// LabyMod's core jar on the class path.
    pub core: &'a std::path::Path,
    /// LabyMod's own library jars on the class path: its code, whose program starts the
    /// guard refuses.
    pub laby: Vec<std::path::PathBuf>,
    /// Every jar the launcher verified for this run: the class path and the agents.
    pub code: Vec<std::path::PathBuf>,
    pub parental: bool,
}

/// Bounds on what the guard list reads from jars for their native libraries.
const MAX_NATIVES: usize = 4000;
const MAX_NATIVE: u64 = 64 * 1024 * 1024;
const NATIVE_ENDINGS: &[&str] = &[".so", ".dll", ".dylib", ".jnilib"];

/// The guard's list for a run: tab-separated lines, every path whole and plain. Every
/// pinned file may define classes; every native library inside a jar the run uses may
/// load (the jars are verified, so what they hold is too).
pub fn guard_list(run: &GuardRun<'_>, list: &List) -> LauncherResult<String> {
    use std::fmt::Write as _;
    let bad = || LauncherError::invalid_input("A game file path cannot be passed to LabyMod.");
    let text = |p: &std::path::Path| -> LauncherResult<String> {
        let t = p.to_str().ok_or_else(bad)?;
        if t.is_empty() || t.contains(['\t', '\n', '\r', '\0']) || !p.is_absolute() {
            return Err(bad());
        }
        Ok(t.to_owned())
    };
    let mut out = String::new();
    let _ = writeln!(out, "root\t{}", text(run.folder)?);
    let _ = writeln!(out, "core\t{}\t{}", text(run.core)?, run.build.core.sha256);
    for jar in &run.laby {
        let _ = writeln!(out, "laby\t{}", text(jar)?);
    }
    for jar in &run.code {
        let _ = writeln!(out, "code\t{}", text(jar)?);
    }
    let parental = run.parental.then_some(&run.build.parental_patches);
    for patch in run
        .build
        .patches
        .iter()
        .chain(parental.into_iter().flatten())
    {
        let _ = writeln!(
            out,
            "stub\t{}\t{}\t{}",
            patch.class, patch.method, patch.descriptor
        );
    }
    let mut allowed: Vec<&str> = Vec::new();
    allowed.extend(run.build.assets.values().map(|f| f.sha256.as_str()));
    allowed.extend(
        run.build
            .isolated
            .iter()
            .filter(|l| l.for_game(run.game))
            .map(|l| l.sha256.as_str()),
    );
    let addons: Vec<&Addon> = list
        .addons
        .iter()
        .filter(|a| a.allowed(run.parental))
        .collect();
    allowed.extend(addons.iter().map(|a| a.sha256.as_str()));
    // Only the libraries an addon allowed in this run names: a blocked addon's never.
    allowed.extend(
        list.addon_libraries
            .iter()
            .filter(|l| addons.iter().any(|a| a.libraries.contains(&l.path)))
            .map(|l| l.sha256.as_str()),
    );
    allowed.sort_unstable();
    allowed.dedup();
    for sum in &allowed {
        let _ = writeln!(out, "allow\t{sum}");
    }
    let mut natives = std::collections::BTreeSet::new();
    // Each jar is read from the handle it was hashed through, never by its name again.
    let mut jars: Vec<std::fs::File> = run
        .code
        .iter()
        .filter_map(|jar| std::fs::File::open(jar).ok())
        .collect();
    jars.extend(pinned_jars_in(run.folder, &allowed));
    for jar in jars {
        natives_of(jar, &mut natives);
        if natives.len() > MAX_NATIVES {
            return Err(LauncherError::invalid_input(
                "Too many native libraries for LabyMod.",
            ));
        }
    }
    for sum in &natives {
        let _ = writeln!(out, "native\t{sum}");
    }
    Ok(out)
}

/// The jars under LabyMod's folder whose natives the run may load: those of its
/// libraries and addons whose SHA-256 is in this run's `allowed` set. A jar anyone
/// dropped there adds no native. Each comes as the handle its sum was read from,
/// opened through no link and never waiting on a pipe.
fn pinned_jars_in(folder: &std::path::Path, allowed: &[&str]) -> Vec<std::fs::File> {
    let mut found = Vec::new();
    let mut seen = 0usize;
    let mut stack = vec![folder.join("libraries"), folder.join("addons")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() && !path.ends_with("remapped") {
                stack.push(path);
            } else if kind.is_file()
                && path.extension().is_some_and(|e| e == "jar")
                && let Some(mut file) = path
                    .strip_prefix(folder)
                    .ok()
                    .and_then(|relative| relative.to_str())
                    .and_then(|relative| crate::storage::plain::open_found(&path, relative).ok())
                    .flatten()
                && sha256_of(&mut file)
                    .is_some_and(|sum| allowed.binary_search(&sum.as_str()).is_ok())
                && std::io::Seek::rewind(&mut file).is_ok()
            {
                found.push(file);
            }
            seen += 1;
            if seen > MAX_LIBRARIES + MAX_ADDONS + MAX_ADDON_LIBRARIES {
                return found;
            }
        }
    }
    found
}

/// The SHA-256 of an opened file no larger than [`MAX_FILE`].
fn sha256_of(file: &mut std::fs::File) -> Option<String> {
    use sha2::Digest as _;
    if file.metadata().ok()?.len() > MAX_FILE {
        return None;
    }
    let mut hasher = sha2::Sha256::new();
    std::io::copy(&mut std::io::Read::take(file, MAX_FILE), &mut hasher).ok()?;
    Some(hex::encode(hasher.finalize()))
}

/// The SHA-256 of each native library inside a jar; a jar that does not read adds none.
fn natives_of(jar: std::fs::File, into: &mut std::collections::BTreeSet<String>) {
    use sha2::Digest as _;
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(jar)) else {
        return;
    };
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        let Ok(name) = entry.name().map(|n| n.to_ascii_lowercase()) else {
            continue;
        };
        if !entry.is_file()
            || entry.size() > MAX_NATIVE
            || !NATIVE_ENDINGS.iter().any(|e| name.ends_with(e))
        {
            continue;
        }
        let mut hasher = sha2::Sha256::new();
        let mut limited = std::io::Read::take(&mut entry, MAX_NATIVE);
        if std::io::copy(&mut limited, &mut hasher).is_ok() {
            into.insert(hex::encode(hasher.finalize()));
        }
    }
}
