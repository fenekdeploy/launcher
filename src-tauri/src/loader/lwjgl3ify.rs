//! lwjgl3ify (stage 6): Forge 1.7.10 on LWJGL 3 and a current Java, the way
//! GT New Horizons is played. Each release carries in its own jar the whole launch
//! profile it wants (`me/eigenraven/lwjgl3ify/relauncher/version.json`): the game's
//! and Forge's libraries, LWJGL 3, RetroFuturaBootstrap as the main class and the
//! Java it needs. Prism Launcher and the phone launchers start it from that profile,
//! and so does this launcher, with the mod's jar itself in the game's `mods/`.
//!
//! The profile is outside data, read with bounds and taken only in the shape the
//! releases from [`FIRST`] (3.0.28) on have: every library pinned by SHA-1 at an address
//! the launcher allows ([`crate::net`]), game arguments that are exactly Forge
//! 1.7.10's, and JVM options from a fixed list. Anything else refuses the build.

use serde_json::Value;

use super::coordinate::Coordinate;
use super::manifest::{LoaderJava, profile_java, read_entry, whole_profile_libraries};
use super::valid_version;
use crate::error::LauncherResult;
use crate::install::descriptor::{unsupported, valid_main_class, validate_relative_path};
use crate::storage::paths::SafeName;

/// GT New Horizons' Maven, where each release is published with `.sha1` and
/// `.sha256` beside it.
pub const MAVEN: &str = "https://nexus.gtnewhorizons.com/repository/public";
/// The Maven path of the mod's releases.
const PATH: &str = "com/github/GTNewHorizons/lwjgl3ify";
/// The list of releases.
pub const VERSIONS: &str = "https://nexus.gtnewhorizons.com/repository/public/com/github/GTNewHorizons/lwjgl3ify/maven-metadata.xml";
/// The one game version lwjgl3ify runs.
pub const GAME: &str = "1.7.10";
/// The first release whose profile pins every library in Mojang's form at a
/// release repository; earlier ones name Maven repositories without hashes or
/// LWJGL snapshots, and 3.0.27 leaves one library (lzma) without its hash.
const FIRST: (u32, u32, u32) = (3, 0, 28);
/// Where the profile is in the mod's jar.
const PROFILE_ENTRY: &str = "me/eigenraven/lwjgl3ify/relauncher/version.json";
/// Bound for the profile (3.1.0's is 72 KB).
const MAX_PROFILE: u64 = 1024 * 1024;
/// Bound for the libraries a profile names (3.1.0 names 185).
const MAX_LIBRARIES: usize = 512;
/// Bound for the `--add-opens` options (3.1.0 has 34).
const MAX_OPENS: usize = 128;
/// Bound for the versions read from the list.
const MAX_VERSIONS: usize = 4096;

/// The main classes of RetroFuturaBootstrap, which loads Forge's tweakers.
const MAIN_CLASSES: &[&str] = &[
    "com.gtnewhorizons.retrofuturabootstrap.MainStartOnFirstThread",
    "com.gtnewhorizons.retrofuturabootstrap.Main",
];

/// Forge 1.7.10's own game arguments, as its profile's `minecraftArguments` gives them.
const GAME_ARGUMENTS: &[&str] = &[
    "--username",
    "${auth_player_name}",
    "--version",
    "${version_name}",
    "--gameDir",
    "${game_directory}",
    "--assetsDir",
    "${assets_root}",
    "--assetIndex",
    "${assets_index_name}",
    "--uuid",
    "${auth_uuid}",
    "--accessToken",
    "${auth_access_token}",
    "--userProperties",
    "${user_properties}",
    "--userType",
    "${user_type}",
    "--tweakClass",
    "cpw.mods.fml.common.launcher.FMLTweaker",
];

/// JVM options the launcher already gives every game of this age
/// (`legacy_jvm_arguments` in [`crate::install::plan`]): dropped, never passed twice.
const REPEATED_JVM: &[&str] = &[
    "-Djava.library.path=${natives_directory}",
    "-cp",
    "${classpath}",
];

/// The system class loader lwjgl3ify's bootstrap (RetroFuturaBootstrap) starts in: its
/// own, from the profile's pinned jar. A phone passes this one option too, exactly so
/// ([`crate::launch::phone::jvm_option_allowed`]).
pub const SYSTEM_CLASS_LOADER: &str =
    "-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoader";

/// JVM options of lwjgl3ify's own that are kept, each exactly so.
const OWN_JVM: &[&str] = &["-Dfile.encoding=UTF-8", SYSTEM_CLASS_LOADER];

/// The repositories a profile's libraries come from, by their base addresses.
const REPOSITORIES: &[&str] = &[
    "https://libraries.minecraft.net/",
    "https://repo.maven.apache.org/maven2/",
    "https://maven.minecraftforge.net/",
    "https://nexus.gtnewhorizons.com/repository/public/",
];

/// The native jars of the game's LWJGL 2 era that the profile still names in
/// Mojang's older form: jinput's (LWJGL 2's controllers, which lwjgl3ify replaces)
/// and Twitch's (its service is gone). LWJGL 3 loads neither, so they are left out.
const OLD_NATIVES: &[&str] = &[
    "net.java.jinput:jinput-platform:2.0.5",
    "tv.twitch:twitch-platform:5.16",
    "tv.twitch:twitch-external-platform:4.5",
];

/// What the launcher takes from a release's profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub id: String,
    pub main_class: String,
    pub java: LoaderJava,
    /// Mojang-format library entries, for the targets the launcher runs on.
    pub libraries: Vec<Value>,
    pub jvm_arguments: Vec<Value>,
    /// Forge 1.7.10's game arguments.
    pub minecraft_arguments: String,
}

fn numbers(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('.');
    let mut next = || {
        parts
            .next()
            .filter(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|p| p.parse::<u32>().ok())
    };
    let out = (next()?, next()?, next()?);
    parts.next().is_none().then_some(out)
}

/// Releases the launcher installs: `3.x.y` from [`FIRST`] on, no betas. A 4.0 may
/// change the profile and waits for a review.
pub fn supported(version: &str) -> bool {
    valid_version(version) && numbers(version).is_some_and(|n| n >= FIRST && n.0 == 3)
}

/// The mod's jar of a release, in the Maven tree.
pub fn jar_path(version: &str) -> String {
    format!("{PATH}/{version}/lwjgl3ify-{version}.jar")
}

/// Active GT New Horizons Maven base URL (signed override or built-in [`MAVEN`]).
pub fn maven() -> String {
    crate::signed_data::upstream_endpoints::resolve(
        "lwjgl3ify_maven",
        MAVEN,
        crate::net::SourcePolicy::ModLoaders,
    )
}

/// Active lwjgl3ify release metadata URL (signed override or built-in [`VERSIONS`]).
pub fn versions_url() -> String {
    crate::signed_data::upstream_endpoints::resolve(
        "lwjgl3ify_versions",
        VERSIONS,
        crate::net::SourcePolicy::ModLoaders,
    )
}

/// Where a release's jar is downloaded from.
pub fn jar_url(version: &str) -> String {
    format!("{}/{}", maven(), jar_path(version))
}

/// The jar's name in the game's `mods/`.
pub fn mod_file(version: &str) -> String {
    format!("lwjgl3ify-{version}.jar")
}

/// The pinned mods lwjgl3ify cannot start without (`shared/lwjgl3ify-mods.json`).
const COMPANIONS: &str = include_str!("../../../shared/lwjgl3ify-mods.json");

/// A mod lwjgl3ify needs next to it in `mods/` (UniMixins, GTNH Lib), pinned by its
/// hashes: the launcher puts it there unless the installation has its own copy of
/// the same mod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Companion {
    /// Which mod it is ([`family_of`]): `unimixins` or `gtnhlib`.
    pub family: &'static str,
    pub url: String,
    /// Its path in GT New Horizons' Maven.
    pub path: String,
    /// Its name in `mods/`: the Maven file's own.
    pub file: String,
    pub size: u64,
    pub sha1: String,
    pub sha256: String,
}

/// The pinned companions: signed `lwjgl3ify-mods` when valid and current, else
/// the list built into the launcher (`shared/lwjgl3ify-mods.json`).
pub fn companions() -> Vec<Companion> {
    if let Some(data) = crate::signed_data::current(crate::signed_data::LWJGL3IFY_MODS)
        && let Some((mods, _)) = signed_list_of(&data)
    {
        return mods;
    }
    static LIST: std::sync::LazyLock<Vec<Companion>> =
        std::sync::LazyLock::new(|| companions_of(COMPANIONS));
    LIST.clone()
}

pub(crate) fn signed_list_of(list: &Value) -> Option<(Vec<Companion>, Vec<Library>)> {
    let object = list.as_object()?;
    if object
        .keys()
        .any(|k| !["_comment", "mods", "libraries"].contains(&k.as_str()))
    {
        return None;
    }
    let raw_mods = object.get("mods")?.as_array()?;
    let raw_libs = object.get("libraries")?.as_array()?;
    if raw_mods.is_empty() || raw_mods.len() > 16 || raw_libs.is_empty() || raw_libs.len() > 16 {
        return None;
    }
    let mods = companions_in(list);
    let libs = loader_libraries_in(list);
    // Reject the whole signed list if any entry failed validation or duplicated.
    (mods.len() == raw_mods.len() && libs.len() == raw_libs.len()).then_some((mods, libs))
}

fn companions_of(text: &str) -> Vec<Companion> {
    let Ok(list) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    companions_in(&list)
}

fn companions_in(list: &Value) -> Vec<Companion> {
    let hex = |s: &str, n: usize| {
        s.len() == n
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && !s.bytes().all(|b| b == b'0')
    };
    list["mods"]
        .as_array()
        .into_iter()
        .flatten()
        .take(16)
        .filter_map(|m| {
            let map = m.as_object()?;
            if map.len() != 5 {
                return None;
            }
            let family = match m["family"].as_str()? {
                "unimixins" => "unimixins",
                "gtnhlib" => "gtnhlib",
                _ => return None,
            };
            let url = m["url"].as_str()?;
            let path = url.strip_prefix(MAVEN)?.strip_prefix('/')?;
            let file = path.rsplit('/').next()?;
            let (sha1, sha256, size) = (
                m["sha1"].as_str()?,
                m["sha256"].as_str()?,
                m["size"].as_u64()?,
            );
            let plain = |s: &str| {
                s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/'))
            };
            (plain(path)
                && path.len() <= 256
                && validate_relative_path(path).is_ok()
                && file.ends_with(".jar")
                && file.len() <= 128
                && family_of(file) == Some(family)
                && hex(sha1, 40)
                && hex(sha256, 64)
                && (1..=64 * 1024 * 1024).contains(&size))
            .then(|| Companion {
                family,
                url: url.to_owned(),
                path: path.to_owned(),
                file: file.to_owned(),
                size,
                sha1: sha1.to_owned(),
                sha256: sha256.to_owned(),
            })
        })
        .fold(Vec::<Companion>::new(), |mut list, companion| {
            // One pinned file of each mod.
            if !list.iter().any(|c| c.family == companion.family) {
                list.push(companion);
            }
            list
        })
}

/// Where the pinned libraries of GTNH Lib's dependency loader come from: Maven
/// Central and Mojang's libraries, each named exactly by its coordinate.
const LIBRARY_REPOSITORIES: &[&str] = &[
    "https://repo.maven.apache.org/maven2",
    "https://libraries.minecraft.net",
];

/// The folder of the game folder where FalsePatternLib's dependency loader, which
/// GTNH Lib carries, looks for its libraries; the launcher points it at the game
/// folder (`-Dminecraft.sharedDataDir`) and lays them out there.
pub const LIBRARY_FOLDER: &str = "falsepattern";

/// The dependency loader's own settings in the game folder: the launcher turns its
/// downloads and its added trust roots off on every start.
pub const LOADER_SETTINGS: &str = "config/falsepatternlib-early.json";

/// What those settings say.
pub const LOADER_SETTINGS_TEXT: &str =
    "{\n  \"enableLibraryDownloads\": false,\n  \"enableLetsEncryptRoot\": false\n}\n";

/// A library GTNH Lib's dependency loader asks for at game start (`META-INF/
/// gtnhlib_deps*.json`), pinned by its hashes, which the launcher lays out in
/// [`LIBRARY_FOLDER`] so that the loader finds it there and never downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    /// `group:artifact:version[:classifier]`.
    pub name: String,
    pub url: String,
    /// Its path in its Maven tree.
    pub path: String,
    /// Its name in [`LIBRARY_FOLDER`], as the loader names it:
    /// `<group>-<artifact>-<version>[-<classifier>].jar`.
    pub file: String,
    pub size: u64,
    pub sha1: String,
    pub sha256: String,
}

/// The pinned libraries: signed `lwjgl3ify-mods` when valid and current, else
/// the list built into the launcher (`shared/lwjgl3ify-mods.json`).
pub fn loader_libraries() -> Vec<Library> {
    if let Some(data) = crate::signed_data::current(crate::signed_data::LWJGL3IFY_MODS)
        && let Some((_, libs)) = signed_list_of(&data)
    {
        return libs;
    }
    static LIST: std::sync::LazyLock<Vec<Library>> =
        std::sync::LazyLock::new(|| loader_libraries_of(COMPANIONS));
    LIST.clone()
}

fn loader_libraries_of(text: &str) -> Vec<Library> {
    let Ok(list) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    loader_libraries_in(&list)
}

fn loader_libraries_in(list: &Value) -> Vec<Library> {
    let hex = |s: &str, n: usize| {
        s.len() == n
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && !s.bytes().all(|b| b == b'0')
    };
    let part = |s: &str| {
        (1..=64).contains(&s.len())
            && !s.starts_with('.')
            && !s.contains("..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    };
    let mut out: Vec<Library> = Vec::new();
    for m in list["libraries"].as_array().into_iter().flatten().take(16) {
        if m.as_object().is_none_or(|o| o.len() != 5) {
            continue;
        }
        let (Some(name), Some(url), Some(sha1), Some(sha256), Some(size)) = (
            m["name"].as_str(),
            m["url"].as_str(),
            m["sha1"].as_str(),
            m["sha256"].as_str(),
            m["size"].as_u64(),
        ) else {
            continue;
        };
        let parts: Vec<&str> = name.split(':').collect();
        let (group, artifact, version, classifier) = match parts.as_slice() {
            [g, a, v] => (*g, *a, *v, None),
            [g, a, v, c] => (*g, *a, *v, Some(*c)),
            _ => continue,
        };
        if !parts.iter().all(|p| part(p)) {
            continue;
        }
        let jar = match classifier {
            Some(c) => format!("{artifact}-{version}-{c}.jar"),
            None => format!("{artifact}-{version}.jar"),
        };
        let path = format!("{}/{artifact}/{version}/{jar}", group.replace('.', "/"));
        let named = LIBRARY_REPOSITORIES
            .iter()
            .any(|repository| url == format!("{repository}/{path}"));
        let file = format!("{group}-{jar}");
        if !named
            || !hex(sha1, 40)
            || !hex(sha256, 64)
            || !(1..=64 * 1024 * 1024).contains(&size)
            || out.iter().any(|l| l.file == file)
        {
            continue;
        }
        out.push(Library {
            name: name.to_owned(),
            url: url.to_owned(),
            path,
            file,
            size,
            sha1: sha1.to_owned(),
            sha256: sha256.to_owned(),
        });
    }
    out
}

/// Which companion mod a jar in `mods/` is, by its name in any case: UniMixins (or
/// the mixin loaders it replaces, which a pack may carry instead) or GTNH Lib. GT New
/// Horizons names some of its jars with a leading `+` so that they load first.
pub fn family_of(file: &str) -> Option<&'static str> {
    let name = file.to_ascii_lowercase();
    let name = name.trim_start_matches('+');
    if !name.ends_with(".jar") {
        return None;
    }
    if ["unimixins", "gtnhmixins", "spongemixins"]
        .iter()
        .any(|p| name.starts_with(p))
    {
        Some("unimixins")
    } else if name.starts_with("gtnhlib") {
        Some("gtnhlib")
    } else {
        None
    }
}

/// The releases a Maven `maven-metadata.xml` lists that the launcher installs.
/// Only `<version>` elements are read; anything else in the file is ignored.
pub fn versions(xml: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(xml);
    let mut out = Vec::new();
    let mut rest = text.as_ref();
    while out.len() < MAX_VERSIONS
        && let Some(start) = rest.find("<version>")
    {
        rest = &rest[start + "<version>".len()..];
        let Some(end) = rest.find("</version>") else {
            break;
        };
        let version = rest[..end].trim();
        if supported(version) && !out.iter().any(|v| v == version) {
            out.push(version.to_owned());
        }
        rest = &rest[end..];
    }
    out
}

/// Reads and checks the profile in a release's jar (already checked by its sums).
pub fn read(jar: &[u8], version: &str) -> LauncherResult<Profile> {
    if !supported(version) {
        return Err(unsupported("lwjgl3ify version"));
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(jar))
        .map_err(|_| unsupported("lwjgl3ify archive"))?;
    let bytes = read_entry(&mut zip, PROFILE_ENTRY, MAX_PROFILE)?
        .ok_or_else(|| unsupported("lwjgl3ify profile"))?;
    let profile: Value =
        serde_json::from_slice(&bytes).map_err(|_| unsupported("lwjgl3ify profile"))?;
    profile_of(&profile, version)
}

/// Checks a release's profile; see the module documentation.
pub fn profile_of(profile: &Value, version: &str) -> LauncherResult<Profile> {
    let bad = |what: &'static str| move || unsupported(what);
    if !profile.is_object() || profile.get("inheritsFrom").is_some() {
        return Err(unsupported("lwjgl3ify inheritsFrom"));
    }
    if profile.get("assets").and_then(Value::as_str) != Some(GAME)
        || profile.pointer("/assetIndex/id").and_then(Value::as_str) != Some(GAME)
    {
        return Err(unsupported("lwjgl3ify game version"));
    }
    let id = profile
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| id.starts_with(&format!("{GAME}-")))
        .filter(|id| id.ends_with(&format!("-lwjgl3ify-{version}")))
        .filter(|id| SafeName::parse(id).is_ok())
        .ok_or_else(bad("lwjgl3ify id"))?;
    let main_class = profile
        .get("mainClass")
        .and_then(Value::as_str)
        .filter(|m| MAIN_CLASSES.contains(m) && valid_main_class(m))
        .ok_or_else(bad("lwjgl3ify mainClass"))?;
    let java = profile_java(profile)?;
    if !(17..=25).contains(&java.major) {
        return Err(unsupported("lwjgl3ify javaVersion"));
    }
    Ok(Profile {
        id: id.to_owned(),
        main_class: main_class.to_owned(),
        java,
        libraries: libraries(profile, version)?,
        jvm_arguments: jvm_arguments(profile.pointer("/arguments/jvm"))?,
        minecraft_arguments: game_arguments(profile.pointer("/arguments/game"))?,
    })
}

/// The profile's libraries: each pinned in Mojang's form (`downloads.artifact` with
/// its address, SHA-1 and size), Maven Central by the name the launcher reaches it
/// at; the LWJGL 2 era's old native jars are left out. The release's own
/// `forgePatches` must be there.
fn libraries(profile: &Value, version: &str) -> LauncherResult<Vec<Value>> {
    let bad = || unsupported("lwjgl3ify libraries");
    let list = profile
        .get("libraries")
        .and_then(Value::as_array)
        .filter(|l| !l.is_empty() && l.len() <= MAX_LIBRARIES)
        .ok_or_else(bad)?;
    let patches = format!("com.github.GTNewHorizons:lwjgl3ify:{version}:forgePatches");
    let mut found_patches = false;
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let object = entry.as_object().ok_or_else(bad)?;
        if !object.keys().all(|k| {
            matches!(
                k.as_str(),
                "name" | "downloads" | "rules" | "natives" | "extract"
            )
        }) {
            return Err(bad());
        }
        let name = entry.get("name").and_then(Value::as_str).ok_or_else(bad)?;
        if entry.get("natives").is_some() || entry.get("extract").is_some() {
            if OLD_NATIVES.contains(&name) && entry.pointer("/downloads/artifact").is_none() {
                continue;
            }
            return Err(bad());
        }
        let artifact = entry
            .pointer("/downloads/artifact")
            .and_then(Value::as_object)
            .ok_or_else(bad)?;
        if entry
            .get("downloads")
            .and_then(Value::as_object)
            .is_none_or(|d| d.len() != 1)
            || !artifact
                .keys()
                .all(|k| matches!(k.as_str(), "url" | "sha1" | "size" | "path"))
            || !artifact
                .get("sha1")
                .and_then(Value::as_str)
                .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            || artifact.get("size").and_then(Value::as_u64).is_none()
        {
            return Err(bad());
        }
        Coordinate::parse(name)?;
        let url = artifact
            .get("url")
            .and_then(Value::as_str)
            .ok_or_else(bad)?;
        // Maven Central by its other name, which the launcher reaches as
        // `repo.maven.apache.org`.
        let url = match url.strip_prefix("https://repo1.maven.org/maven2/") {
            Some(rest) => format!("https://repo.maven.apache.org/maven2/{rest}"),
            None => url.to_owned(),
        };
        // The file is kept at its path in its repository: LWJGL's natives have
        // names of Prism's (`org.lwjgl:lwjgl-natives-linux:3.4.3`) that are no
        // Maven path of theirs.
        let path = REPOSITORIES
            .iter()
            .find_map(|base| url.strip_prefix(base))
            .filter(|path| {
                path.ends_with(".jar")
                    && path.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'/' | b'-')
                    })
                    && validate_relative_path(path).is_ok()
            })
            .ok_or_else(bad)?
            .to_owned();
        if artifact
            .get("path")
            .is_some_and(|p| p.as_str() != Some(path.as_str()))
        {
            return Err(bad());
        }
        found_patches |= name == patches;
        let mut entry = entry.clone();
        entry["downloads"]["artifact"]["url"] = Value::from(url);
        entry["downloads"]["artifact"]["path"] = Value::from(path);
        out.push(entry);
    }
    if !found_patches {
        return Err(bad());
    }
    whole_profile_libraries(&out)
}

/// The rule-bound JVM options Mojang's profile of the game has, which the launcher
/// gives itself or has no target for: dropped.
fn repeated_rule(item: &Value) -> bool {
    let windows_heap_dump = serde_json::json!({
        "rules": [{ "action": "allow", "os": { "name": "windows" } }],
        "value": "-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump",
    });
    let x86_stack = serde_json::json!({
        "rules": [{ "action": "allow", "os": { "arch": "x86" } }],
        "value": "-Xss1M",
    });
    *item == windows_heap_dump || *item == x86_stack
}

/// LWJGL 3 opens its window on the first thread on macOS.
fn first_thread() -> Value {
    serde_json::json!({
        "rules": [{ "action": "allow", "os": { "name": "osx" } }],
        "value": ["-XstartOnFirstThread"],
    })
}

/// A module or package name: dot-separated Java identifiers.
fn java_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// `module/package=target,…`, each target a module or `ALL-UNNAMED`.
fn opens(value: &str) -> bool {
    let Some((source, targets)) = value.split_once('=') else {
        return false;
    };
    let Some((module, package)) = source.split_once('/') else {
        return false;
    };
    java_name(module)
        && java_name(package)
        && !targets.is_empty()
        && targets
            .split(',')
            .all(|t| t == "ALL-UNNAMED" || java_name(t))
}

/// The profile's JVM options, from the fixed list only.
fn jvm_arguments(list: Option<&Value>) -> LauncherResult<Vec<Value>> {
    let bad = || unsupported("lwjgl3ify jvm arguments");
    let list = list.and_then(Value::as_array).ok_or_else(bad)?;
    let mut out = Vec::new();
    let mut opened = 0;
    let mut items = list.iter();
    while let Some(item) = items.next() {
        match item {
            Value::String(text) if REPEATED_JVM.contains(&text.as_str()) => {}
            Value::String(text) if OWN_JVM.contains(&text.as_str()) => out.push(item.clone()),
            Value::String(text) if text == "--enable-native-access" => {
                if items.next().and_then(Value::as_str) != Some("ALL-UNNAMED") {
                    return Err(bad());
                }
                out.extend(["--enable-native-access", "ALL-UNNAMED"].map(Value::from));
            }
            Value::String(text) if text == "--add-opens" => {
                let value = items
                    .next()
                    .and_then(Value::as_str)
                    .filter(|v| opens(v))
                    .ok_or_else(bad)?;
                opened += 1;
                if opened > MAX_OPENS {
                    return Err(bad());
                }
                out.extend([Value::from("--add-opens"), Value::from(value)]);
            }
            Value::Object(_) if repeated_rule(item) => {}
            Value::Object(_) if *item == first_thread() => out.push(item.clone()),
            _ => return Err(bad()),
        }
    }
    if !out.iter().any(|v| *v == first_thread()) {
        out.push(first_thread());
    }
    Ok(out)
}

/// The profile's game arguments: Forge 1.7.10's, then at most Mojang's demo and
/// window size options, which the launcher gives itself.
fn game_arguments(list: Option<&Value>) -> LauncherResult<String> {
    let bad = || unsupported("lwjgl3ify game arguments");
    let list = list.and_then(Value::as_array).ok_or_else(bad)?;
    if list.len() < GAME_ARGUMENTS.len()
        || !list[..GAME_ARGUMENTS.len()]
            .iter()
            .map(Value::as_str)
            .eq(GAME_ARGUMENTS.iter().map(|a| Some(*a)))
    {
        return Err(bad());
    }
    let demo = serde_json::json!({
        "rules": [{ "action": "allow", "features": { "is_demo_user": true } }],
        "value": "--demo",
    });
    let size = serde_json::json!({
        "rules": [{ "action": "allow", "features": { "has_custom_resolution": true } }],
        "value": ["--width", "${resolution_width}", "--height", "${resolution_height}"],
    });
    if !list[GAME_ARGUMENTS.len()..]
        .iter()
        .all(|item| *item == demo || *item == size)
        || list.len() > GAME_ARGUMENTS.len() + 2
    {
        return Err(bad());
    }
    Ok(GAME_ARGUMENTS.join(" "))
}

#[cfg(test)]
#[path = "lwjgl3ify_tests.rs"]
mod tests;
