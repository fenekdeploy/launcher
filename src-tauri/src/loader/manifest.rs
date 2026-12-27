//! Resolving one loader version into a [`LoaderManifest`].
//!
//! The manifest is the launcher's own normalized record of a loader version: its
//! version profile with every library pinned to a Maven path, a URL and a SHA-1,
//! and for Forge and NeoForge the installer and its client-side processors. It
//! is stored under its own SHA-1; the install lock names that hash, so planning
//! from a lock never needs the network.
//!
//! Trust anchors: the meta services' published hashes where they exist, otherwise
//! the `.sha1` file next to each artifact on the project's Maven repository, all
//! fetched over HTTPS from the allowlisted hosts. Files fetched to learn their size
//! are verified and kept in the Maven tree, so the installation reuses them.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::Digest as _;

use super::coordinate::Coordinate;
use super::meta::{
    CLEANROOM_GAME, NEOFORGE_LEGACY_GAME, cleanroom_supported, forge_supported, neoforge_game,
};
use super::{LoaderChoice, LoaderKind, valid_version};
use crate::catalog::source::Fetch;
use crate::download::resolve_managed_path;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::descriptor::{unsupported, valid_main_class, validate_relative_path};
use crate::install::rules::MetaOs;
use crate::net::SourcePolicy;
use crate::storage::atomic;
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::paths::{DataRoot, SafeName, Sha1};

/// DATA_ROOT-relative prefix of the Maven tree ([`DataRoot::maven_root`]).
pub const MAVEN_PREFIX: &str = "shared/maven";
/// Bound for version and install profiles.
pub const MAX_PROFILE_BYTES: usize = 4 * 1024 * 1024;
/// Bound for one installer or library fetched while resolving.
pub const MAX_FILE_BYTES: usize = 128 * 1024 * 1024;
/// Bound for one file inside an installer.
const MAX_ENTRY_BYTES: u64 = 128 * 1024 * 1024;

/// One library of a loader profile or of an installer's tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderLibrary {
    /// Maven coordinate.
    pub name: String,
    /// Path inside the Maven tree.
    pub path: String,
    /// Empty when the installer provides the file: packed inside it, or built by
    /// its processors.
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<Sha1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Value>,
    /// A native jar to extract before launch rather than a classpath entry,
    /// with the entry-name prefixes not to extract (Legacy Fabric's LWJGL 2).
    ///Its `rules` name its OS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub natives: Option<Vec<String>>,
}

/// A file packed inside an installer for a path in the Maven tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedFile {
    pub path: String,
    pub sha1: Sha1,
    pub size: u64,
    /// The installer entry, when it is not `maven/` + `path` (the universal jar of
    /// an old Forge installer, OptiFine's LaunchWrapper at the jar's root).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
}

impl EmbeddedFile {
    /// Where the file is inside the installer.
    pub fn entry_name(&self) -> String {
        self.entry
            .clone()
            .unwrap_or_else(|| format!("maven/{}", self.path))
    }
}

/// Where libraries named without a repository come from.
const MOJANG_LIBRARIES: &str = "https://libraries.minecraft.net";
/// Libraries old Forge profiles name without a repository that Mojang does not
/// host: Maven Central has them, the same files.
const NOT_AT_MOJANG: [&str; 1] = ["org.ow2.asm:asm-all:5.1"];
const MAVEN_CENTRAL: &str = "https://repo.maven.apache.org/maven2";

/// The repository of a library of an old installer profile (stage 7): its
/// `url`, Mojang's when it names none, Central for the few Mojang lacks, and
/// Forge's Maven by its own address rather than the `files.minecraftforge.net/maven`
/// address that redirects there (the mirror copies the files under that address).
fn legacy_library_base<'a>(name: &str, url: Option<&'a str>) -> &'a str {
    match url {
        None if NOT_AT_MOJANG.contains(&name) => MAVEN_CENTRAL,
        None => MOJANG_LIBRARIES,
        Some(base) => match base.trim_end_matches('/') {
            "https://files.minecraftforge.net/maven"
            | "http://files.minecraftforge.net/maven"
            | "http://maven.minecraftforge.net" => super::meta::FORGE_MAVEN,
            _ => base,
        },
    }
}
/// Keys of an install profile that are not needed later, and large (base64 images).
const INSTALLER_EXTRAS: [&str; 6] = [
    "icon",
    "logo",
    "welcome",
    "mirrorList",
    "_comment",
    "_comment_",
];

/// One client-side installer processor: a Java tool run with arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Processor {
    /// Coordinate of the tool jar.
    pub jar: String,
    /// Coordinates of the tool's dependencies.
    pub classpath: Vec<String>,
    /// Argument templates (`{DATA}`, `[coordinate]`).
    pub args: Vec<String>,
    /// Output file template → expected SHA-1 template.
    #[serde(default)]
    pub outputs: BTreeMap<String, String>,
    /// The class to start when not the jar's `Main-Class` (OptiFine's jar
    /// starts its installer window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_class: Option<String>,
}

/// A Forge, NeoForge or OptiFine installer and its install profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installer {
    pub url: String,
    /// Path inside the Maven tree.
    pub path: String,
    pub sha1: Sha1,
    pub size: u64,
    /// `spec` of the install profile (0 or 1).
    pub spec: u64,
    /// Client values of the install profile's `data`.
    pub data: BTreeMap<String, String>,
    pub processors: Vec<Processor>,
    /// The processors' tools and inputs.
    pub libraries: Vec<LoaderLibrary>,
    pub embedded: Vec<EmbeddedFile>,
}

/// The dedicated server's command line from a Forge-style installer
/// (`data/unix_args.txt`, `data/win_args.txt`): JVM options, the main class and
/// its arguments, with files named relative to `libraries/`, the Maven tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerArguments {
    pub unix: Vec<String>,
    pub windows: Vec<String>,
}

/// Bound for one start-arguments file of an installer.
const MAX_ARGUMENTS_BYTES: u64 = 64 * 1024;
/// Bound for the tokens of one start-arguments file.
const MAX_ARGUMENTS: usize = 512;
/// Bound for a loader JAR's manifest: Forge 1.7.10 and 1.8.9 sign theirs,
/// with a digest for every class after the main section (112 and 162 KiB).
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// The directory the start arguments name files under.
const LIBRARIES: &str = "libraries";
/// JVM options a start-arguments file may not carry: they would load code or
/// run commands the launcher did not check.
const REFUSED_OPTIONS: [&str; 7] = [
    "-javaagent",
    "-agentlib",
    "-agentpath",
    "-Xbootclasspath",
    "-XX:",
    "-Djava.system.class.loader",
    "@",
];

/// What one element of a start argument names.
enum Named<'a> {
    /// `libraries`: the Maven tree itself.
    Libraries,
    /// `libraries/<path>`: a file in the Maven tree.
    Library(&'a str),
    /// Mojang's server JAR.
    GameJar,
}

/// The element that stands for Mojang's server JAR in arguments the launcher
/// builds from a loader JAR's manifest.
const GAME_JAR: &str = "{MINECRAFT_JAR}";

/// Maps the files of one argument: an element of a `:` or `;` list (or of the
/// value of `-Dkey=`) under `libraries/`, or the game JAR, goes through
/// `place`.
fn map_libraries(
    token: &str,
    separator: char,
    place: &mut dyn FnMut(Named<'_>) -> LauncherResult<String>,
) -> LauncherResult<String> {
    let (head, value) = match token.split_once('=') {
        Some((key, value)) if key.starts_with("-D") => (Some(key), value),
        _ => (None, token),
    };
    let mut out = Vec::new();
    for element in value.split(separator) {
        out.push(if element == LIBRARIES {
            place(Named::Libraries)?
        } else if element == GAME_JAR {
            place(Named::GameJar)?
        } else if let Some(rest) = element.strip_prefix("libraries/") {
            validate_relative_path(rest)?;
            place(Named::Library(rest))?
        } else {
            element.to_owned()
        });
    }
    let value = out.join(&separator.to_string());
    Ok(match head {
        Some(key) => format!("{key}={value}"),
        None => value,
    })
}

/// Checks the tokens of a start command.
fn check_tokens(tokens: &[String], separator: char) -> LauncherResult<()> {
    let fine = |token: &String| {
        token.bytes().all(|b| b.is_ascii_graphic())
            && !REFUSED_OPTIONS.iter().any(|o| token.starts_with(o))
            && map_libraries(token, separator, &mut |_| Ok(String::new())).is_ok()
    };
    if tokens.is_empty() || tokens.len() > MAX_ARGUMENTS || !tokens.iter().all(fine) {
        return Err(unsupported("server arguments"));
    }
    Ok(())
}

/// Reads and checks one start-arguments file of an installer.
fn server_arguments<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> LauncherResult<Vec<String>> {
    let bytes = read_entry(zip, name, MAX_ARGUMENTS_BYTES)?
        .ok_or_else(|| unsupported("server arguments"))?;
    let text = String::from_utf8(bytes).map_err(|_| unsupported("server arguments"))?;
    let tokens: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    check_tokens(&tokens, if name.contains("win_") { ';' } else { ':' })?;
    Ok(tokens)
}

/// The main attributes of a JAR's manifest, continuation lines joined.
fn jar_manifest(jar: &[u8]) -> LauncherResult<BTreeMap<String, String>> {
    let mut zip =
        zip::ZipArchive::new(Cursor::new(jar)).map_err(|_| unsupported("loader server JAR"))?;
    let bytes = read_entry(&mut zip, "META-INF/MANIFEST.MF", MAX_MANIFEST_BYTES)?
        .ok_or_else(|| unsupported("loader server JAR"))?;
    let text = String::from_utf8(bytes).map_err(|_| unsupported("loader server JAR"))?;
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            break;
        }
        match (line.strip_prefix(' '), lines.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(line.to_owned()),
        }
    }
    Ok(lines
        .iter()
        .filter_map(|l| l.split_once(": "))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect())
}

/// A Java class name, as a start command names its main class.
fn class_name(name: &str) -> LauncherResult<&str> {
    let fine = !name.is_empty()
        && name.len() <= 256
        && name.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        });
    if fine {
        Ok(name)
    } else {
        Err(unsupported("loader main class"))
    }
}

/// A start command the launcher builds: a class path, a main class and its
/// arguments, for both separators.
fn built_command(
    classpath: &[String],
    main_class: &str,
    arguments: &[String],
) -> LauncherResult<ServerArguments> {
    let command = |separator: &str| {
        let mut tokens = vec!["-cp".to_owned(), classpath.join(separator)];
        tokens.push(main_class.to_owned());
        tokens.extend(arguments.iter().cloned());
        tokens
    };
    let arguments = ServerArguments {
        unix: command(":"),
        windows: command(";"),
    };
    check_tokens(&arguments.unix, ':')?;
    check_tokens(&arguments.windows, ';')?;
    Ok(arguments)
}

/// A class-path element of a loader JAR's manifest: a library under
/// `libraries/`, or Mojang's server JAR by its name in the server folder.
fn manifest_element(element: &str, game: &str) -> LauncherResult<String> {
    if element == format!("minecraft_server.{game}.jar") {
        return Ok(GAME_JAR.to_owned());
    }
    let rest = element
        .strip_prefix("libraries/")
        .ok_or_else(|| unsupported("loader class path"))?;
    validate_relative_path(rest)?;
    Ok(element.to_owned())
}

/// The server's start command of an installer without start-arguments files
/// (W12): the loader JAR the install profile names starts the server with its
/// manifest's class path (Forge 1.12.2 to 1.16.5); Forge's shim (26.1 on) is
/// replaced by the bootstrap it would start, with the libraries it lists.
fn jar_command<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    install_profile: &Value,
    game: &str,
) -> LauncherResult<ServerArguments> {
    let coordinate = install_profile
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| unsupported("server arguments"))?;
    let coordinate = Coordinate::parse(coordinate)?;
    let jar = read_entry(
        zip,
        &format!("maven/{}", coordinate.path()),
        MAX_ENTRY_BYTES,
    )?
    .ok_or_else(|| unsupported("loader server JAR"))?;
    command_of_jar(&jar, &coordinate, game)
}

/// The start command of a loader JAR at `coordinate` in the Maven tree: its
/// manifest's main class and class path, or, for Forge's shim, the bootstrap.
fn command_of_jar(
    jar: &[u8],
    coordinate: &Coordinate,
    game: &str,
) -> LauncherResult<ServerArguments> {
    let path = coordinate.path();
    let manifest = jar_manifest(jar)?;
    let mut classpath = Vec::new();
    if coordinate.classifier.as_deref() != Some("shim") {
        classpath.push(format!("{LIBRARIES}/{path}"));
    }
    for element in manifest
        .get("Class-Path")
        .map_or("", String::as_str)
        .split_whitespace()
    {
        classpath.push(manifest_element(element, game)?);
    }
    if coordinate.classifier.as_deref() != Some("shim") {
        let main = manifest
            .get("Main-Class")
            .ok_or_else(|| unsupported("loader main class"))?;
        return built_command(&classpath, class_name(main)?, &[]);
    }
    let mut shim =
        zip::ZipArchive::new(Cursor::new(jar)).map_err(|_| unsupported("loader server JAR"))?;
    let read = |shim: &mut zip::ZipArchive<_>, name| -> LauncherResult<String> {
        let bytes = read_entry(shim, name, MAX_ARGUMENTS_BYTES)?
            .ok_or_else(|| unsupported("loader server JAR"))?;
        String::from_utf8(bytes).map_err(|_| unsupported("loader server JAR"))
    };
    let properties = read(&mut shim, "bootstrap-shim.properties")?;
    let property = |key: &str| {
        properties.lines().find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_owned())
        })
    };
    let main = property("Main-Class").ok_or_else(|| unsupported("loader main class"))?;
    let arguments: Vec<String> = property("Arguments")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    for line in read(&mut shim, "bootstrap-shim.list")?.lines() {
        let library = line
            .split('\t')
            .nth(2)
            .ok_or_else(|| unsupported("loader class path"))?;
        validate_relative_path(library)?;
        let element = format!("{LIBRARIES}/{library}");
        if !classpath.contains(&element) {
            classpath.push(element);
        }
    }
    built_command(&classpath, class_name(&main)?, &arguments)
}

impl ServerArguments {
    /// The arguments for this computer, files placed in the Maven tree at
    /// `maven_root` and Mojang's server JAR at `game_jar`. `place` also learns
    /// each file in the Maven tree, for checks.
    pub fn command(
        &self,
        maven_root: &std::path::Path,
        game_jar: &std::path::Path,
        place: &mut dyn FnMut(&str),
    ) -> LauncherResult<Vec<String>> {
        let (tokens, separator) = if cfg!(windows) {
            (&self.windows, ';')
        } else {
            (&self.unix, ':')
        };
        let text = |path: &std::path::Path| {
            path.to_str().map(str::to_owned).ok_or_else(|| {
                LauncherError::new(
                    ErrorCode::UnsupportedPathEncoding,
                    "A game path can’t be passed to Java as text.",
                )
            })
        };
        let root = text(maven_root)?;
        let game_jar = text(game_jar)?;
        tokens
            .iter()
            .map(|token| {
                map_libraries(token, separator, &mut |named| {
                    Ok(match named {
                        Named::Libraries => root.clone(),
                        Named::GameJar => game_jar.clone(),
                        Named::Library(rest) => {
                            place(rest);
                            format!("{root}/{rest}")
                        }
                    })
                })
            })
            .collect()
    }
}

/// The side an installer is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallSide {
    Client,
    Server,
}

impl InstallSide {
    /// The install profile's name for the side.
    pub fn key(self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Server => "server",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderManifest {
    pub schema_version: u64,
    pub kind: LoaderKind,
    pub version: String,
    pub game_version: String,
    /// Where the profile came from; provenance only.
    pub source: String,
    /// The loader profile's own version id, `${version_name}` at launch.
    pub profile_id: String,
    pub main_class: String,
    /// Classpath libraries in profile order.
    pub libraries: Vec<LoaderLibrary>,
    /// Added after the game's JVM arguments.
    #[serde(default)]
    pub jvm_arguments: Vec<Value>,
    /// Added after the game's arguments.
    #[serde(default)]
    pub game_arguments: Vec<Value>,
    /// A legacy `minecraftArguments` string that replaces the game's (Forge 1.12.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minecraft_arguments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer: Option<Installer>,
    /// A dedicated server's command line (W12), for a server read from an
    /// installer; its arguments name the main class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_arguments: Option<ServerArguments>,
    /// The profile stands alone instead of inheriting from the game's
    /// (Cleanroom): its libraries and natives replace all of the game's,
    /// LWJGL 2 included, and only the game's client jar and assets are kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_profile: bool,
    /// The Java the profile needs when it is not the game's (Cleanroom: 25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<LoaderJava>,
    /// Archives laid over the game's client jar in this order (Forge before 1.6):
    ///the classpath names the jar built from them ([`super::jarmods`]), and
    /// the game's own main class and arguments start it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jar_mods: Vec<LoaderLibrary>,
    /// Files the loader checks in the game folder, placed there before each start
    /// (FML's `lib/` before 1.6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game_files: Vec<GameFile>,
}

/// A pinned file the loader expects in the game folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameFile {
    /// `/`-separated path inside the game folder (`lib/argo-2.25.jar`).
    pub name: String,
    pub url: String,
    pub sha1: Sha1,
    pub size: u64,
}

impl GameFile {
    /// Where the launcher keeps it, shared by content.
    pub fn store_path(&self) -> LauncherResult<String> {
        validate_game_file(&self.name)?;
        let file = self.name.rsplit('/').next().unwrap_or_default();
        Ok(format!("shared/game-files/{}/{file}", self.sha1))
    }
}

/// A game-folder file stays in a folder of its own (`lib/`), never at the game
/// folder's top or in its saves.
pub fn validate_game_file(name: &str) -> LauncherResult<()> {
    validate_relative_path(name)?;
    let mut parts = name.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        // lwjgl3ify's jar, a coremod FML finds only in `mods/`, and the
        // pinned mods it needs next to it.
        (Some("mods"), Some(file), None)
            if super::lwjgl3ify::companions()
                .iter()
                .any(|c| c.file == file) =>
        {
            Ok(())
        }
        (Some("mods"), Some(file), None)
            if file.starts_with("lwjgl3ify-")
                && file.ends_with(".jar")
                && file.len() <= 128
                && file
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')) =>
        {
            Ok(())
        }
        // The libraries GTNH Lib's dependency loader finds there.
        (Some(super::lwjgl3ify::LIBRARY_FOLDER), Some(file), None)
            if super::lwjgl3ify::loader_libraries()
                .iter()
                .any(|l| l.file == file) =>
        {
            Ok(())
        }
        // LabyMod's assets and the libraries it loads itself, only the pinned ones.
        (Some(super::labymod::FOLDER), Some(_), Some(_))
            if super::labymod::placed_name(&name[super::labymod::FOLDER.len() + 1..]) =>
        {
            Ok(())
        }
        (Some("lib"), Some(file), None)
            if file.len() <= 128
                && file
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')) =>
        {
            Ok(())
        }
        _ => Err(unsupported("game folder file")),
    }
}

/// A loader profile's `javaVersion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderJava {
    pub major: u16,
    /// Mojang's runtime component (`java-runtime-epsilon`), when named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
}

impl LoaderManifest {
    pub fn choice(&self) -> LoaderChoice {
        LoaderChoice {
            kind: self.kind,
            version: self.version.clone(),
        }
    }
}

fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(sha1::Sha1::digest(bytes))
}

fn hash_mismatch(what: &str) -> LauncherError {
    LauncherError::templated(
        ErrorCode::HashMismatch,
        "The downloaded file ({what}) doesn’t match its expected checksum.",
        crate::error::params([("what", what.into())]),
    )
}

fn storage_error(error: &std::io::Error) -> LauncherError {
    LauncherError::from_io(error, "Saving mod loader files")
}

fn optional_sha1(value: Option<&Value>) -> LauncherResult<Option<Sha1>> {
    match value.and_then(Value::as_str) {
        None | Some("") => Ok(None),
        Some(text) => Sha1::parse(text).map(Some),
    }
}

/// The DATA_ROOT-relative path of a Maven-tree file.
pub fn maven_path(path: &str) -> String {
    format!("{MAVEN_PREFIX}/{path}")
}

/// A stored manifest, if present and intact.
pub fn load(root: &DataRoot, sha1: &Sha1) -> Option<LoaderManifest> {
    let bytes = std::fs::read(root.loader_manifest(sha1)).ok()?;
    if sha1_hex(&bytes) != sha1.as_str() {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// Stores a manifest under its SHA-1 and returns the hash.
pub fn store(root: &DataRoot, manifest: &LoaderManifest) -> LauncherResult<Sha1> {
    let bytes = serde_json::to_vec(manifest)
        .map_err(|_| LauncherError::internal("Couldn’t save the mod loader data."))?;
    let sha1 = Sha1::parse(&sha1_hex(&bytes))?;
    let path = root.loader_manifest(&sha1);
    if std::fs::read(&path).is_ok_and(|current| current == bytes) {
        return Ok(sha1);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| storage_error(&e))?;
    }
    atomic::write(&path, &bytes).map_err(|e| storage_error(&e))?;
    Ok(sha1)
}

/// The unsupported-version error naming the loader.
pub(super) fn old_installer(kind: LoaderKind) -> LauncherError {
    LauncherError::templated(
        ErrorCode::UnsupportedVersionMetadata,
        "This {loader} version uses an older installer format the launcher does not \
         support. Choose a newer {loader} version.",
        crate::error::params([("loader", kind.name().to_owned().into())]),
    )
}

pub(super) fn not_for_game(kind: LoaderKind) -> LauncherError {
    LauncherError::templated(
        ErrorCode::InvalidInput,
        "This {loader} version doesn’t work with the Minecraft version you chose.",
        crate::error::params([("loader", kind.name().to_owned().into())]),
    )
}

/// Where a Forge, NeoForge or Cleanroom installer lives: its URL and Maven path.
pub fn installer_location(
    kind: LoaderKind,
    game: &str,
    version: &str,
) -> LauncherResult<(String, String)> {
    let (repository, group, artifact, maven_version) = match kind {
        LoaderKind::Forge => {
            if super::legacy_forge::jar_mod_game(game) {
                return Err(LauncherError::internal("This loader has no installer."));
            }
            if !forge_supported(game, version) {
                return Err(if version.starts_with(&format!("{game}-")) {
                    old_installer(kind)
                } else {
                    not_for_game(kind)
                });
            }
            (
                super::meta::forge_maven(),
                "net.minecraftforge",
                "forge",
                version.to_owned(),
            )
        }
        LoaderKind::NeoForge if game == NEOFORGE_LEGACY_GAME => {
            let maven_version = if version.starts_with(&format!("{game}-")) {
                version.to_owned()
            } else if version.starts_with("47.1.") && valid_version(version) {
                format!("{game}-{version}")
            } else {
                return Err(not_for_game(kind));
            };
            (
                super::meta::neoforge_maven(),
                "net.neoforged",
                "forge",
                maven_version,
            )
        }
        LoaderKind::NeoForge => {
            if neoforge_game(version).as_deref() != Some(game) {
                return Err(not_for_game(kind));
            }
            (
                super::meta::neoforge_maven(),
                "net.neoforged",
                "neoforge",
                version.to_owned(),
            )
        }
        LoaderKind::Cleanroom => {
            if game != CLEANROOM_GAME || !cleanroom_supported(version) {
                return Err(not_for_game(kind));
            }
            (
                super::meta::cleanroom_maven(),
                "com.cleanroommc",
                "cleanroom",
                version.to_owned(),
            )
        }
        LoaderKind::Fabric
        | LoaderKind::Quilt
        | LoaderKind::LegacyFabric
        | LoaderKind::Ornithe
        | LoaderKind::OrnitheQuilt
        | LoaderKind::Babric
        | LoaderKind::OptiFine
        | LoaderKind::LiteLoader
        | LoaderKind::ModLoader
        | LoaderKind::Lwjgl3ify
        | LoaderKind::LabyMod => {
            return Err(LauncherError::internal("This loader has no installer."));
        }
    };
    let coordinate = Coordinate::parse(&format!("{group}:{artifact}:{maven_version}:installer"))?;
    let path = coordinate.path();
    Ok((format!("{repository}/{path}"), path))
}

/// Arguments of a version profile: modern lists, or the legacy string.
fn arguments(profile: &Value) -> LauncherResult<(Vec<Value>, Vec<Value>, Option<String>)> {
    let list = |key: &str| -> LauncherResult<Vec<Value>> {
        match profile.pointer(&format!("/arguments/{key}")) {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) => Ok(items.clone()),
            Some(_) => Err(unsupported("loader arguments")),
        }
    };
    let legacy = match profile.get("minecraftArguments") {
        None => None,
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.clone()),
        Some(_) => return Err(unsupported("loader minecraftArguments")),
    };
    Ok((list("jvm")?, list("game")?, legacy))
}

/// Ornithe's profiles name the game `{game}-vanilla`, the version its own installer
/// writes for Mojang's launcher; here that is Mojang's version of the same id.
fn ornithe_names_the_game(profile: &mut Value, game: &str) {
    if profile.get("inheritsFrom").and_then(Value::as_str) == Some(&format!("{game}-vanilla")) {
        profile["inheritsFrom"] = Value::String(game.to_owned());
    }
}

fn profile_identity(profile: &Value, game: &str) -> LauncherResult<(String, String)> {
    if profile.get("inheritsFrom").and_then(Value::as_str) != Some(game) {
        return Err(unsupported("loader inheritsFrom"));
    }
    profile_names(profile)
}

/// The id and main class of a version profile.
fn profile_names(profile: &Value) -> LauncherResult<(String, String)> {
    let id = profile
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| unsupported("loader id"))?;
    // The id names the client jar at launch (Forge's ignore list matches it). Fabric
    // Loader up to 0.10.6 has a `+` in its version (`0.10.6+build.214`), which no file of
    // ours has in its name: a dash stands there.
    let id = id.replace('+', "-");
    SafeName::parse(&id).map_err(|_| unsupported("loader id"))?;
    let main_class = profile
        .get("mainClass")
        .and_then(Value::as_str)
        .filter(|m| valid_main_class(m))
        .ok_or_else(|| unsupported("loader mainClass"))?;
    Ok((id, main_class.to_owned()))
}

/// Legacy Fabric's LWJGL 2 replaces Mojang's, natives included, and its
/// only other pin is the `.sha1` on the same host. These are the builds the
/// security review reviewed: a library of group `org.lwjgl` that is not here, or
/// is here with another SHA-1, is refused until it is reviewed and added.
const LEGACY_LWJGL: &[(&str, &str)] = &[
    (
        "org.lwjgl.lwjgl:lwjgl:2.9.4+legacyfabric.17",
        "b0d3b134274c82aa401c90b42f0572063b1bf735",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl_util:2.9.4+legacyfabric.17",
        "60b2bc63267f55fda5295d470e61d9fc672fa14c",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl-platform:2.9.4+legacyfabric.17:natives-linux",
        "6b4690115497fae88493aaf2e102993fe1a3dd1a",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl-platform:2.9.4+legacyfabric.17:natives-osx",
        "720009ad4fb3ebc510d2452e97dec3b0c6b4182f",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl-platform:2.9.4+legacyfabric.17:natives-windows",
        "ef651faca2fc0fdf97ef53ed56bbe0881655a96e",
    ),
];

/// Babric's LWJGL 2, as Legacy Fabric's: the builds the security review
/// reviewed, each with the SHA-1 its profile names.
const BABRIC_LWJGL: &[(&str, &str)] = &[
    (
        "org.lwjgl.lwjgl:lwjgl:2.9.4-babric.1",
        "3cf0e66ef512a7320eb25d34dd87b402f6c068e5",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl_util:2.9.4-babric.1",
        "985500842d01f9325533c86b02a3bc152cbff601",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-babric.1:natives-linux",
        "d64be007d5446346187bf11d28845b83f6f6ceb9",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-babric.1:natives-osx",
        "c25add747e2d564cece97bdb783678573a8abbc6",
    ),
    (
        "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-babric.1:natives-windows",
        "e4f0bfdb3d0c436c53cac5ac1fdf61ac5e7d8f45",
    ),
];

/// Whether every LWJGL library is one of `pinned`, with its SHA-1.
fn lwjgl_reviewed(libraries: &[LoaderLibrary], pinned: &[(&str, &str)]) -> bool {
    for library in libraries {
        let group = library.name.split(':').next().unwrap_or_default();
        if group != "org.lwjgl" && !group.starts_with("org.lwjgl.") {
            continue;
        }
        let known = pinned
            .iter()
            .find(|(name, _)| *name == library.name)
            .map(|(_, sha1)| *sha1);
        if known.is_none() || known != library.sha1.as_ref().map(Sha1::as_str) {
            return false;
        }
    }
    true
}

/// The game arguments Babric's profiles repeat: Beta 1.7.3's own.
const BABRIC_GAME_ARGUMENTS: &[&str] = &[
    "${auth_player_name}",
    "${auth_session}",
    "--gameDir",
    "${game_directory}",
    "--assetsDir",
    "${game_assets}",
];
/// The one JVM option of Babric's own (MultiMC's form of naming the game's main
/// class to Fabric Loader), kept with exactly this value.
const BABRIC_MC_EMU: &str = "-DFabricMcEmu= net.minecraft.client.main.Main ";
/// JVM options Babric's profiles repeat from the game's.
const BABRIC_REPEATED_JVM: &[&str] = &[
    "-cp",
    "${classpath}",
    "-Djava.library.path=${natives_directory}",
];

/// Babric's profiles carry Beta 1.7.3's game arguments and the class path and
/// natives options the launcher already gives: those are dropped, so nothing is
/// passed twice, and anything else there is refused. Maven Central's other name
/// becomes the one the launcher trusts.
fn babric_arguments(profile: &mut Value) -> LauncherResult<()> {
    let bad = || unsupported("Babric arguments");
    // Maven Central by its other name, which the launcher reaches as
    // `repo.maven.apache.org`.
    if let Some(libraries) = profile.get_mut("libraries").and_then(Value::as_array_mut) {
        for library in libraries {
            if library.get("url").and_then(Value::as_str) == Some("https://repo1.maven.org/maven2/")
            {
                library["url"] = Value::from("https://repo.maven.apache.org/maven2/");
            }
        }
    }
    let Some(arguments) = profile.get_mut("arguments") else {
        return Ok(());
    };
    let arguments = arguments.as_object_mut().ok_or_else(bad)?;
    if let Some(game) = arguments.remove("game") {
        let game = game.as_array().ok_or_else(bad)?;
        if !game.is_empty()
            && !game
                .iter()
                .map(Value::as_str)
                .eq(BABRIC_GAME_ARGUMENTS.iter().map(|a| Some(*a)))
        {
            return Err(bad());
        }
    }
    if let Some(jvm) = arguments.get_mut("jvm") {
        let list = jvm.as_array().ok_or_else(bad)?;
        let mut kept = Vec::new();
        for item in list {
            match item.as_str() {
                Some(BABRIC_MC_EMU) => kept.push(item.clone()),
                Some(text) if BABRIC_REPEATED_JVM.contains(&text) => {}
                _ => return Err(bad()),
            }
        }
        *jvm = Value::Array(kept);
    }
    Ok(())
}

/// Resolves loader versions with the network; see the module documentation.
pub struct Resolver<'a> {
    /// Client for the mod loader hosts.
    pub loaders: &'a dyn Fetch,
    /// Client for Mojang's artifact hosts, which Forge profiles also name.
    pub mojang: &'a dyn Fetch,
    /// OptiFine's builds, from the mods catalog; none where it is not reached.
    pub optifine: Option<&'a dyn super::optifine::Releases>,
    pub root: &'a DataRoot,
}

impl Resolver<'_> {
    /// Resolves symbolic loader version aliases (`recommended`, `latest`, or
    /// `<game>-recommended` / `<game>-latest`) that older CurseForge modpacks
    /// put in `manifest.json` into a concrete build id from loader metadata.
    async fn resolve_version(
        &self,
        kind: LoaderKind,
        game: &str,
        version: &str,
    ) -> LauncherResult<String> {
        let bare = version
            .strip_prefix(game)
            .and_then(|rest| rest.strip_prefix('-'))
            .unwrap_or(version);
        let latest = if bare.eq_ignore_ascii_case("recommended") {
            false
        } else if bare.eq_ignore_ascii_case("latest") {
            true
        } else {
            return Ok(version.to_owned());
        };
        let versions = if kind == LoaderKind::OptiFine {
            let releases = self
                .optifine
                .ok_or_else(|| LauncherError::internal("OptiFine builds aren’t available here."))?;
            super::optifine::loader_versions(releases, game).await?
        } else {
            super::meta::loader_versions(self.loaders, kind, game).await?
        };
        let versions = super::refused::offered(kind, game, versions);
        let picked = if latest {
            versions.first()
        } else {
            versions
                .iter()
                .find(|v| v.recommended)
                .or_else(|| versions.iter().find(|v| v.stable))
                .or_else(|| versions.first())
        };
        picked
            .map(|v| v.id.clone())
            .ok_or_else(|| not_for_game(kind))
    }

    /// Resolves and stores the manifest of a loader version for a game version.
    pub async fn resolve(
        &self,
        choice: &LoaderChoice,
        game: &str,
    ) -> LauncherResult<(LoaderManifest, Sha1)> {
        choice.validate()?;
        if !valid_version(game) {
            return Err(LauncherError::invalid_input("Choose a Minecraft version."));
        }
        let version = self
            .resolve_version(choice.kind, game, &choice.version)
            .await?;
        let manifest = match choice.kind {
            LoaderKind::Fabric
            | LoaderKind::Quilt
            | LoaderKind::LegacyFabric
            | LoaderKind::Ornithe
            | LoaderKind::OrnitheQuilt
            | LoaderKind::Babric => self.meta_profile(choice.kind, game, &version).await?,
            LoaderKind::Forge if super::legacy_forge::jar_mod_game(game) => {
                self.jar_mod_forge(game, &version).await?
            }
            LoaderKind::Forge | LoaderKind::NeoForge | LoaderKind::Cleanroom => {
                self.installer(choice.kind, game, &version).await?
            }
            LoaderKind::OptiFine => {
                let releases = self.optifine.ok_or_else(|| {
                    LauncherError::internal("OptiFine builds aren’t available here.")
                })?;
                super::optifine::resolve(releases, self.root, game, &version).await?
            }
            LoaderKind::LiteLoader => super::liteloader::resolve(game, &version)?,
            LoaderKind::ModLoader => super::modloader::resolve(game, &version)?,
            LoaderKind::Lwjgl3ify => self.lwjgl3ify(game, &version).await?,
            LoaderKind::LabyMod => self.labymod(game, &version).await?,
        };
        let sha1 = store(self.root, &manifest)?;
        Ok((manifest, sha1))
    }

    /// Resolves and stores the dedicated server's manifest of a loader version
    /// (W12): for Fabric and Quilt the meta service's server profile, whose
    /// main class starts Mojang's server JAR named by `fabric.gameJarPath`
    /// (Quilt: `loader.gameJarPath`); for Forge and NeoForge their installer
    /// read for the server side, whose processors the launcher runs itself.
    pub async fn resolve_server(
        &self,
        choice: &LoaderChoice,
        game: &str,
    ) -> LauncherResult<(LoaderManifest, Sha1)> {
        choice.validate()?;
        if !valid_version(game) {
            return Err(LauncherError::invalid_input("Choose a Minecraft version."));
        }
        let version = self
            .resolve_version(choice.kind, game, &choice.version)
            .await?;
        let manifest = match choice.kind {
            LoaderKind::Fabric
            | LoaderKind::Quilt
            | LoaderKind::LegacyFabric
            | LoaderKind::Ornithe
            | LoaderKind::OrnitheQuilt => {
                self.meta_profile_of(choice.kind, game, &version, "server")
                    .await?
            }
            LoaderKind::Forge if super::legacy_forge::jar_mod_game(game) => {
                return Err(LauncherError::invalid_input(
                    "The launcher can’t run Forge servers older than 1.6. A world with mods needs Minecraft 1.6.1 or newer.",
                ));
            }
            LoaderKind::Forge | LoaderKind::NeoForge => {
                self.installer_of(choice.kind, game, &version, InstallSide::Server)
                    .await?
            }
            LoaderKind::OptiFine => {
                return Err(LauncherError::invalid_input(
                    "OptiFine doesn’t have a server version. A world with mods needs Fabric, Quilt, Forge or NeoForge.",
                ));
            }
            LoaderKind::LiteLoader => {
                return Err(LauncherError::invalid_input(
                    "LiteLoader doesn’t have a server. For a world with mods, you need Fabric, Quilt, Forge or NeoForge.",
                ));
            }
            LoaderKind::Cleanroom => {
                return Err(LauncherError::invalid_input(
                    "The launcher can’t run Cleanroom servers yet. A world with mods needs Fabric, Quilt, Forge or NeoForge.",
                ));
            }
            LoaderKind::Babric => {
                return Err(LauncherError::invalid_input(
                    "Babric has no server here because Mojang doesn’t release a server for Beta 1.7.3.",
                ));
            }
            LoaderKind::ModLoader => {
                return Err(LauncherError::invalid_input(
                    "ModLoader doesn’t have a server. For a world with mods, use Fabric, Quilt, Forge or NeoForge.",
                ));
            }
            LoaderKind::Lwjgl3ify => {
                return Err(LauncherError::invalid_input(
                    "The launcher can’t run lwjgl3ify servers yet. A world with mods needs Fabric, Quilt, Forge or NeoForge.",
                ));
            }
            LoaderKind::LabyMod => {
                return Err(LauncherError::invalid_input(
                    "LabyMod doesn’t have a server. For a world with mods, you need Fabric, Quilt, Forge or NeoForge.",
                ));
            }
        };
        let sha1 = store(self.root, &manifest)?;
        Ok((manifest, sha1))
    }

    fn client_for(&self, url: &str) -> LauncherResult<&dyn Fetch> {
        Ok(match SourcePolicy::for_artifact(url)?.0 {
            SourcePolicy::ModLoaders => self.loaders,
            _ => self.mojang,
        })
    }

    async fn get(&self, url: &str, max: usize) -> LauncherResult<Vec<u8>> {
        Ok(self
            .client_for(url)?
            .fetch(url, None, None, max)
            .await?
            .body)
    }

    /// The SHA-256 published next to a Maven artifact, in lowercase hex.
    async fn sidecar_sha256(&self, url: &str) -> LauncherResult<String> {
        let body = self.get(&format!("{url}.sha256"), 1024).await?;
        let text = String::from_utf8_lossy(&body);
        let sum = text
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(sum)
        } else {
            Err(hash_mismatch("mod loader installer"))
        }
    }

    /// The SHA-1 published next to a Maven artifact.
    async fn sidecar_sha1(&self, url: &str) -> LauncherResult<Sha1> {
        let body = self.get(&format!("{url}.sha1"), 1024).await?;
        let text = String::from_utf8_lossy(&body);
        Sha1::parse(text.split_whitespace().next().unwrap_or_default())
    }

    /// Makes sure a Maven-tree file with this hash exists, fetching it when needed,
    /// and returns its size.
    async fn ensure_file(&self, path: &str, url: &str, sha1: &Sha1) -> LauncherResult<u64> {
        let destination = resolve_managed_path(self.root, &maven_path(path))?;
        if let Ok(bytes) = std::fs::read(&destination)
            && sha1_hex(&bytes) == sha1.as_str()
        {
            return Ok(bytes.len() as u64);
        }
        let body = self.get(url, MAX_FILE_BYTES).await?;
        if sha1_hex(&body) != sha1.as_str() {
            return Err(hash_mismatch("mod loader file"));
        }
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|e| storage_error(&e))?;
        }
        atomic::write(&destination, &body).map_err(|e| storage_error(&e))?;
        Ok(body.len() as u64)
    }

    /// Pins one declared library: its SHA-1 and size, from the installer, the
    /// declaration or the repository.
    async fn pin(
        &self,
        mut library: LoaderLibrary,
        embedded: &[EmbeddedFile],
    ) -> LauncherResult<LoaderLibrary> {
        validate_relative_path(&library.path)?;
        if library.url.is_empty() {
            if let Some(file) = embedded.iter().find(|e| e.path == library.path) {
                if library.sha1.as_ref().is_some_and(|s| *s != file.sha1) {
                    return Err(hash_mismatch("mod loader file"));
                }
                library.sha1 = Some(file.sha1.clone());
                library.size = Some(file.size);
            }
        } else {
            SourcePolicy::for_artifact(&library.url)?;
            if library.sha1.is_none() || library.size.is_none() {
                let pinned = match library.sha1.take() {
                    Some(sha1) => sha1,
                    None => self.sidecar_sha1(&library.url).await?,
                };
                library.size = Some(
                    self.ensure_file(&library.path, &library.url, &pinned)
                        .await?,
                );
                library.sha1 = Some(pinned);
            }
        }
        Ok(library)
    }

    /// Mojang-format `libraries` entries (`downloads.artifact`).
    async fn libraries(
        &self,
        list: &[Value],
        embedded: &[EmbeddedFile],
    ) -> LauncherResult<Vec<LoaderLibrary>> {
        let mut out = Vec::with_capacity(list.len());
        for entry in list {
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| unsupported("loader library name"))?;
            let rules = entry.get("rules");
            let library = match entry.pointer("/downloads/artifact") {
                Some(artifact) => {
                    let coordinate = Coordinate::parse(name)?;
                    let declared = LoaderLibrary {
                        name: name.to_owned(),
                        path: artifact
                            .get("path")
                            .and_then(Value::as_str)
                            .map_or_else(|| coordinate.path(), str::to_owned),
                        url: artifact
                            .get("url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        sha1: optional_sha1(artifact.get("sha1"))?,
                        size: artifact.get("size").and_then(Value::as_u64),
                        rules: rules.cloned(),
                        natives: None,
                    };
                    self.pin(declared, embedded).await?
                }
                // Mojang's older form (Cleanroom's LWJGL 3): the native jar is a
                // classifier download, picked by the OS's rule.
                None if entry.pointer("/downloads/classifiers").is_some()
                    && entry
                        .get("natives")
                        .and_then(Value::as_object)
                        .is_some_and(|m| m.len() == 1) =>
                {
                    out.push(
                        self.pin(classifier_native(entry, name, rules)?, embedded)
                            .await?,
                    );
                    continue;
                }
                // Fabric and Quilt name the repository; the path follows from the
                // coordinate.
                None if entry.get("natives").is_some() => {
                    // One jar per OS (Legacy Fabric's LWJGL 2): each is pinned
                    // here, and the OS's rule picks it at launch.
                    for native in fabric_natives(entry, name, rules)? {
                        out.push(self.pin(native, embedded).await?);
                    }
                    continue;
                }
                None => {
                    let base = entry
                        .get("url")
                        .and_then(Value::as_str)
                        .ok_or_else(|| unsupported("loader library url"))?;
                    let path = Coordinate::parse(name)?.path();
                    let url = format!("{}/{path}", base.trim_end_matches('/'));
                    let declared = LoaderLibrary {
                        name: name.to_owned(),
                        path,
                        url,
                        sha1: optional_sha1(entry.get("sha1"))?,
                        size: entry.get("size").and_then(Value::as_u64),
                        rules: rules.cloned(),
                        natives: None,
                    };
                    self.pin(declared, embedded).await?
                }
            };
            out.push(library);
        }
        Ok(out)
    }

    async fn meta_profile(
        &self,
        kind: LoaderKind,
        game: &str,
        version: &str,
    ) -> LauncherResult<LoaderManifest> {
        self.meta_profile_of(kind, game, version, "profile").await
    }

    /// The meta service's `profile` (the game) or `server` profile.
    async fn meta_profile_of(
        &self,
        kind: LoaderKind,
        game: &str,
        version: &str,
        side: &str,
    ) -> LauncherResult<LoaderManifest> {
        let base = super::meta::fabric_loader_meta(kind);
        let url = format!("{base}/{game}/{version}/{side}/json");
        let body = self
            .loaders
            .fetch(&url, None, None, MAX_PROFILE_BYTES)
            .await?
            .body;
        let mut profile: Value =
            serde_json::from_slice(&body).map_err(|_| unsupported("loader profile JSON"))?;
        if matches!(kind, LoaderKind::Ornithe | LoaderKind::OrnitheQuilt) {
            ornithe_names_the_game(&mut profile, game);
        }
        if kind == LoaderKind::Babric {
            babric_arguments(&mut profile)?;
        }
        let (profile_id, main_class) = profile_identity(&profile, game)?;
        let (jvm_arguments, game_arguments, minecraft_arguments) = arguments(&profile)?;
        let libraries = self
            .libraries(
                profile
                    .get("libraries")
                    .and_then(Value::as_array)
                    .ok_or_else(|| unsupported("loader libraries"))?,
                &[],
            )
            .await?;
        if libraries.iter().any(|l| l.url.is_empty()) {
            return Err(unsupported("loader library url"));
        }
        if kind == LoaderKind::LegacyFabric && !lwjgl_reviewed(&libraries, LEGACY_LWJGL) {
            return Err(LauncherError::invalid_input(
                "This Legacy Fabric version uses an LWJGL build the launcher doesn’t know yet. Choose another version or update the launcher.",
            ));
        }
        if kind == LoaderKind::Babric && !lwjgl_reviewed(&libraries, BABRIC_LWJGL) {
            return Err(LauncherError::invalid_input(
                "This Babric version uses an LWJGL build the launcher doesn’t know yet. Choose another version or update the launcher.",
            ));
        }
        Ok(LoaderManifest {
            schema_version: SCHEMA_VERSION,
            kind,
            version: version.to_owned(),
            game_version: game.to_owned(),
            source: url,
            profile_id,
            main_class,
            libraries,
            jvm_arguments,
            game_arguments,
            minecraft_arguments,
            installer: None,
            server_arguments: None,
            whole_profile: false,
            java: None,
            jar_mods: Vec::new(),
            game_files: Vec::new(),
        })
    }

    /// Forge before 1.6 (stage 5): its archive from Forge's Maven, pinned by
    /// the `.sha1` beside it, laid over the game's jar; from 1.3.2 FML's libraries
    /// in `lib/`, pinned by the SHA-1s FML checks. The game's main class and
    /// arguments stay.
    async fn jar_mod_forge(&self, game: &str, version: &str) -> LauncherResult<LoaderManifest> {
        let path = super::legacy_forge::archive_path(game, version)?;
        let url = format!("{}/{path}", super::meta::forge_maven());
        let sha1 = self.sidecar_sha1(&url).await?;
        let size = self.ensure_file(&path, &url, &sha1).await?;
        let classifier = if path.ends_with("-client.zip") {
            "client"
        } else {
            "universal"
        };
        let game_files = super::legacy_forge::fml_libraries(game)
            .iter()
            .map(|library| {
                Ok(GameFile {
                    name: format!("lib/{}", library.name),
                    url: library.url(),
                    sha1: library.sha1()?,
                    size: library.size,
                })
            })
            .collect::<LauncherResult<Vec<_>>>()?;
        let build = version.strip_prefix(&format!("{game}-")).unwrap_or(version);
        let forge = LoaderLibrary {
            name: format!("net.minecraftforge:forge:{version}:{classifier}@zip"),
            path,
            url,
            sha1: Some(sha1),
            size: Some(size),
            rules: None,
            natives: None,
        };
        // Forge before 1.2.5 is a ModLoader mod: ModLoader's build of the game first.
        let mut jar_mods = Vec::new();
        if super::legacy_forge::needs_modloader(game) {
            let modloader = super::modloader::recommended(game)
                .ok_or_else(|| not_for_game(LoaderKind::Forge))?;
            jar_mods.push(super::modloader::archive(&modloader)?);
        }
        jar_mods.push(forge);
        Ok(LoaderManifest {
            schema_version: SCHEMA_VERSION,
            kind: LoaderKind::Forge,
            version: version.to_owned(),
            game_version: game.to_owned(),
            source: jar_mods.last().map(|l| l.url.clone()).unwrap_or_default(),
            profile_id: format!("{game}-Forge{build}"),
            // The game's own.
            main_class: String::new(),
            libraries: Vec::new(),
            jvm_arguments: Vec::new(),
            game_arguments: Vec::new(),
            minecraft_arguments: None,
            installer: None,
            server_arguments: None,
            whole_profile: false,
            java: None,
            jar_mods,
            game_files,
        })
    }

    async fn installer(
        &self,
        kind: LoaderKind,
        game: &str,
        version: &str,
    ) -> LauncherResult<LoaderManifest> {
        self.installer_of(kind, game, version, InstallSide::Client)
            .await
    }

    async fn installer_of(
        &self,
        kind: LoaderKind,
        game: &str,
        version: &str,
        side: InstallSide,
    ) -> LauncherResult<LoaderManifest> {
        let (url, path) = installer_location(kind, game, version)?;
        let (url, path, sha1) = match self.sidecar_sha1(&url).await {
            Ok(sha1) => (url, path, sha1),
            Err(first_err)
                if kind == LoaderKind::Forge
                    && !matches!(
                        first_err.code,
                        ErrorCode::RateLimited | ErrorCode::ServiceUnavailable
                    ) =>
            {
                // Older Forge builds (1.7.2 through 1.12.2, including
                // 1.7.10-10.13.4.1614 and 1.8.9-11.15.1.2318) live on Maven
                // under a branch suffix (-1.7.10, -1.10.0, -mc172, etc.) that
                // modpack manifests omit.
                let candidate = super::meta::resolve_forge_build(self.loaders, game, version)
                    .await
                    .filter(|resolved| resolved != version)
                    .or_else(|| {
                        let suffixed = format!("{version}-{game}");
                        (!version.ends_with(&format!("-{game}"))).then_some(suffixed)
                    });
                if let Some(resolved) = candidate
                    && let Ok((resolved_url, resolved_path)) =
                        installer_location(kind, game, &resolved)
                    && let Ok(sha1) = self.sidecar_sha1(&resolved_url).await
                {
                    (resolved_url, resolved_path, sha1)
                } else {
                    return Err(first_err);
                }
            }
            Err(err) => return Err(err),
        };
        // Cleanroom publishes a SHA-256 too: both must match.
        let sha256 = match kind {
            LoaderKind::Cleanroom => Some(self.sidecar_sha256(&url).await?),
            _ => None,
        };
        let size = self.ensure_file(&path, &url, &sha1).await?;
        let bytes = std::fs::read(resolve_managed_path(self.root, &maven_path(&path))?)
            .map_err(|e| storage_error(&e))?;
        if sha1_hex(&bytes) != sha1.as_str()
            || sha256.is_some_and(|sum| hex::encode(sha2::Sha256::digest(&bytes)) != sum)
        {
            return Err(hash_mismatch("mod loader installer"));
        }
        let contents = InstallerContents::read_side(&bytes, kind, side)?;
        let install = &contents.install_profile;
        if install.get("minecraft").and_then(Value::as_str) != Some(game) {
            return Err(not_for_game(kind));
        }
        let profile = &contents.version_profile;
        let cleanroom = kind == LoaderKind::Cleanroom;
        // Cleanroom from 0.5.16 stands alone; before, it names the game's profile.
        let whole_profile = cleanroom && profile.get("inheritsFrom").is_none();
        let (profile_id, main_class) = if whole_profile {
            whole_profile_identity(profile)?
        } else {
            profile_identity(profile, game)?
        };
        let (mut jvm_arguments, game_arguments, minecraft_arguments) = arguments(profile)?;
        let declared = profile
            .get("libraries")
            .and_then(Value::as_array)
            .ok_or_else(|| unsupported("loader libraries"))?;
        let (libraries, java) = if cleanroom {
            // Cleanroom's installer only unpacks its universal jar and its profile adds no
            // JVM option: a build that ever wants either is refused, never run.
            if !contents.processors.is_empty() {
                return Err(unsupported("loader processors"));
            }
            if !jvm_arguments.is_empty() {
                return Err(unsupported("loader jvm arguments"));
            }
            // LWJGL 3 opens its window on the first thread on macOS (Prism's
            // `FirstThreadOnMacOS` trait for Cleanroom).
            jvm_arguments.push(serde_json::json!({
                "rules": [{ "action": "allow", "os": { "name": "osx" } }],
                "value": ["-XstartOnFirstThread"],
            }));
            let java = if whole_profile {
                profile_java(profile)?
            } else {
                cleanroom_java(version)?
            };
            (
                self.libraries(&whole_profile_libraries(declared)?, &contents.embedded)
                    .await?,
                Some(java),
            )
        } else {
            (self.libraries(declared, &contents.embedded).await?, None)
        };
        let mut tools: Vec<Value> = install
            .get("libraries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if cleanroom {
            // With no processor to run, a whole profile's installer only gives
            // the files it carries; what it would download is a processor's
            // input (Cleanroom 0.6 names MCP data on a host of its own).
            tools.retain(carried_by_installer);
        }
        let tools = self.libraries(&tools, &contents.embedded).await?;
        Ok(LoaderManifest {
            schema_version: SCHEMA_VERSION,
            kind,
            version: version.to_owned(),
            game_version: game.to_owned(),
            source: url.clone(),
            profile_id,
            main_class,
            libraries,
            jvm_arguments,
            game_arguments,
            minecraft_arguments,
            installer: Some(Installer {
                url,
                path,
                sha1,
                size,
                spec: contents.spec,
                data: contents.data,
                processors: contents.processors,
                libraries: tools,
                embedded: contents.embedded,
            }),
            server_arguments: contents.server_arguments,
            whole_profile,
            java,
            jar_mods: Vec::new(),
            game_files: Vec::new(),
        })
    }
}

impl Resolver<'_> {
    /// lwjgl3ify (stage 6): its jar from GTNH's Maven, checked by the `.sha1`
    /// and `.sha256` beside it, and the whole profile inside it
    /// ([`super::lwjgl3ify`]); the jar itself goes into the game's `mods/`.
    async fn lwjgl3ify(&self, game: &str, version: &str) -> LauncherResult<LoaderManifest> {
        let kind = LoaderKind::Lwjgl3ify;
        if game != super::lwjgl3ify::GAME || !super::lwjgl3ify::supported(version) {
            return Err(not_for_game(kind));
        }
        let path = super::lwjgl3ify::jar_path(version);
        let url = super::lwjgl3ify::jar_url(version);
        let sha1 = self.sidecar_sha1(&url).await?;
        let sha256 = self.sidecar_sha256(&url).await?;
        let size = self.ensure_file(&path, &url, &sha1).await?;
        let bytes = std::fs::read(resolve_managed_path(self.root, &maven_path(&path))?)
            .map_err(|e| storage_error(&e))?;
        if sha1_hex(&bytes) != sha1.as_str() || hex::encode(sha2::Sha256::digest(&bytes)) != sha256
        {
            return Err(hash_mismatch("mod loader file"));
        }
        let profile = super::lwjgl3ify::read(&bytes, version)?;
        let libraries = self.libraries(&profile.libraries, &[]).await?;
        if libraries
            .iter()
            .any(|l| l.url.is_empty() || l.natives.is_some())
        {
            return Err(unsupported("lwjgl3ify libraries"));
        }
        let mut game_files = vec![GameFile {
            name: format!("mods/{}", super::lwjgl3ify::mod_file(version)),
            url: url.clone(),
            sha1,
            size,
        }];
        // The mods it cannot start without, pinned by their own hashes.
        for companion in super::lwjgl3ify::companions() {
            let sha1 = Sha1::parse(&companion.sha1)?;
            let size = self
                .ensure_file(&companion.path, &companion.url, &sha1)
                .await?;
            let bytes = std::fs::read(resolve_managed_path(
                self.root,
                &maven_path(&companion.path),
            )?)
            .map_err(|e| storage_error(&e))?;
            if size != companion.size
                || sha1_hex(&bytes) != sha1.as_str()
                || hex::encode(sha2::Sha256::digest(&bytes)) != companion.sha256
            {
                return Err(hash_mismatch("mod loader file"));
            }
            game_files.push(GameFile {
                name: format!("mods/{}", companion.file),
                url: companion.url.clone(),
                sha1,
                size,
            });
        }
        // The libraries GTNH Lib's dependency loader would otherwise download at
        // game start, laid out where it looks for them.
        for library in super::lwjgl3ify::loader_libraries() {
            let sha1 = Sha1::parse(&library.sha1)?;
            let size = self.ensure_file(&library.path, &library.url, &sha1).await?;
            let bytes = std::fs::read(resolve_managed_path(self.root, &maven_path(&library.path))?)
                .map_err(|e| storage_error(&e))?;
            if size != library.size
                || sha1_hex(&bytes) != sha1.as_str()
                || hex::encode(sha2::Sha256::digest(&bytes)) != library.sha256
            {
                return Err(hash_mismatch("mod loader file"));
            }
            game_files.push(GameFile {
                name: format!("{}/{}", super::lwjgl3ify::LIBRARY_FOLDER, library.file),
                url: library.url.clone(),
                sha1,
                size,
            });
        }
        Ok(LoaderManifest {
            schema_version: SCHEMA_VERSION,
            kind,
            version: version.to_owned(),
            game_version: game.to_owned(),
            source: url.clone(),
            profile_id: profile.id,
            main_class: profile.main_class,
            libraries,
            jvm_arguments: profile.jvm_arguments,
            game_arguments: Vec::new(),
            minecraft_arguments: Some(profile.minecraft_arguments),
            installer: None,
            server_arguments: None,
            whole_profile: true,
            java: Some(profile.java),
            jar_mods: Vec::new(),
            game_files,
        })
    }
}

impl Resolver<'_> {
    /// LabyMod: the pinned build's profile for the game version, checked by
    /// its SHA-1 and size, as a whole profile with LabyMod's own libraries and core
    /// on the class path, and its asset jars and LWJGL put where it looks for them.
    async fn labymod(&self, game: &str, version: &str) -> LauncherResult<LoaderManifest> {
        use super::labymod;
        let kind = LoaderKind::LabyMod;
        let build = labymod::build(game, version)?;
        let pinned = build.game(game).ok_or_else(|| not_for_game(kind))?;
        let url = build.profile_url(game);
        let max = usize::try_from(pinned.profile.size)
            .unwrap_or(usize::MAX)
            .min(MAX_PROFILE_BYTES);
        let bytes = self.get(&url, max).await?;
        if bytes.len() as u64 != pinned.profile.size || sha1_hex(&bytes) != pinned.profile.sha1 {
            return Err(hash_mismatch("LabyMod profile"));
        }
        let profile: Value =
            serde_json::from_slice(&bytes).map_err(|_| unsupported("LabyMod profile"))?;
        if profile.get("inheritsFrom").is_some()
            || profile.get("mainClass").and_then(Value::as_str) != Some(labymod::MAIN_CLASS)
            || profile.get("_minecraftVersion").and_then(Value::as_str) != Some(game)
        {
            return Err(unsupported("LabyMod profile"));
        }
        let (jvm_arguments, game_arguments) = labymod::extra_arguments(&profile, game)?;
        let declared = profile
            .get("libraries")
            .and_then(Value::as_array)
            .ok_or_else(|| unsupported("loader libraries"))?;
        let declared = labymod_natives(&whole_profile_libraries(declared)?)?;
        let mut libraries = self.libraries(&declared, &[]).await?;
        // Mojang's libraries only: LabyMod's own come from the pinned list.
        if libraries.iter().any(|l| {
            SourcePolicy::for_artifact(&l.url).map(|(p, _)| p) != Ok(SourcePolicy::MojangArtifacts)
        }) {
            return Err(unsupported("LabyMod libraries"));
        }
        for library in &build.libraries {
            libraries.push(LoaderLibrary {
                name: library.name.clone(),
                path: library.path.clone(),
                url: labymod::library_url(&library.path),
                sha1: Some(Sha1::parse(&library.sha1)?),
                size: Some(library.size),
                rules: None,
                natives: None,
            });
        }
        libraries.push(LoaderLibrary {
            name: build.core_name(),
            path: build.core_path(),
            url: build.core_url(),
            sha1: Some(Sha1::parse(&build.core.sha1)?),
            size: Some(build.core.size),
            rules: None,
            natives: None,
        });
        let mut game_files = Vec::new();
        for (name, file) in &build.assets {
            game_files.push(GameFile {
                name: format!("{}/assets/{name}.jar", labymod::FOLDER),
                url: build.asset_url(name, file),
                sha1: Sha1::parse(&file.sha1)?,
                size: file.size,
            });
        }
        for library in build
            .isolated
            .iter()
            .filter(|l| l.for_game(game) && labymod::here(&l.path))
        {
            game_files.push(GameFile {
                name: format!("{}/libraries/{}", labymod::FOLDER, library.path),
                url: labymod::library_url(&library.path),
                sha1: Sha1::parse(&library.sha1)?,
                size: library.size,
            });
        }
        // The addons LabyMod installs with itself, and the libraries of every addon that
        // may load (also those a player installs from its store): in place before it
        // starts, as it would download them (its downloads are off).
        let list = labymod::list();
        let (addons, addon_libraries) = list.bundled();
        for addon in addons {
            game_files.push(GameFile {
                name: format!("{}/addons/bundled/{}.jar", labymod::FOLDER, addon.namespace),
                url: addon.url(),
                sha1: Sha1::parse(&addon.sha1)?,
                size: addon.size,
            });
        }
        for library in addon_libraries {
            game_files.push(GameFile {
                name: format!("{}/libraries/{}", labymod::FOLDER, library.path),
                url: library.url.clone(),
                sha1: Sha1::parse(&library.sha1)?,
                size: library.size,
            });
        }
        Ok(LoaderManifest {
            schema_version: SCHEMA_VERSION,
            kind,
            version: version.to_owned(),
            game_version: game.to_owned(),
            source: url,
            profile_id: game.to_owned(),
            main_class: labymod::MAIN_CLASS.to_owned(),
            libraries,
            jvm_arguments,
            game_arguments,
            minecraft_arguments: None,
            installer: None,
            server_arguments: None,
            whole_profile: true,
            java: Some(LoaderJava {
                major: pinned.java,
                component: Some(
                    if pinned.java >= 25 {
                        "java-runtime-epsilon"
                    } else {
                        "java-runtime-delta"
                    }
                    .to_owned(),
                ),
            }),
            jar_mods: Vec::new(),
            game_files,
        })
    }
}

/// Mojang's older native libraries in a LabyMod profile name one jar per OS
/// (`jinput-platform` with `natives` for linux, osx and windows): each becomes an
/// entry of its own for its OS, where the library's own rules allow that OS.
fn labymod_natives(list: &[Value]) -> LauncherResult<Vec<Value>> {
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let Some(map) = entry.get("natives").and_then(Value::as_object) else {
            out.push(entry.clone());
            continue;
        };
        // One system's natives stay as they are, unless their name is still to be filled
        // in (1.8.9's twitch-external-platform, Windows only).
        let unnamed = |c: &Value| c.as_str().is_some_and(|c| c.contains("${arch}"));
        if map.len() <= 1 && !map.values().any(unnamed) {
            out.push(entry.clone());
            continue;
        }
        let classifiers = entry
            .pointer("/downloads/classifiers")
            .and_then(Value::as_object)
            .ok_or_else(|| unsupported("loader library natives"))?;
        for (os, classifier) in map {
            if !NATIVE_OSES.contains(&os.as_str()) {
                return Err(unsupported("loader library natives"));
            }
            let os_kind = match os.as_str() {
                "linux" => MetaOs::Linux,
                "osx" => MetaOs::Osx,
                _ => MetaOs::Windows,
            };
            let ctx =
                crate::install::rules::RuleContext::with_default_features(os_kind, "x86_64", None);
            if !crate::install::rules::evaluate(entry.get("rules"), &ctx)? {
                continue;
            }
            // `${arch}` names a 32- or 64-bit jar (twitch's on Windows): the 64-bit one.
            let classifier = classifier
                .as_str()
                .ok_or_else(|| unsupported("loader library natives"))?
                .replace("${arch}", "64");
            let Some(download) = classifiers.get(&classifier) else {
                continue;
            };
            let mut one = entry.clone();
            one["natives"] = serde_json::json!({ os.clone(): classifier.clone() });
            one["downloads"] = serde_json::json!({ "classifiers": { classifier: download } });
            one["rules"] = serde_json::json!([{ "action": "allow", "os": { "name": os } }]);
            out.push(one);
        }
    }
    Ok(out)
}

/// A profile that stands alone (Cleanroom): no `inheritsFrom`.
fn whole_profile_identity(profile: &Value) -> LauncherResult<(String, String)> {
    if profile.get("inheritsFrom").is_some() {
        return Err(unsupported("loader inheritsFrom"));
    }
    profile_names(profile)
}

/// The Java of a Cleanroom build that names the game's profile, which says none
/// its classes are for Java 21 up to 0.4, for Java 25 from 0.5.
fn cleanroom_java(version: &str) -> LauncherResult<LoaderJava> {
    let (major, component) =
        if super::compare_versions(version, "0.5.0-alpha") == std::cmp::Ordering::Less {
            (21, "java-runtime-delta")
        } else {
            (25, "java-runtime-epsilon")
        };
    Ok(LoaderJava {
        major,
        component: Some(component.to_owned()),
    })
}

/// A profile's `javaVersion`: a major from 8 to 99, and Mojang's component name.
pub(super) fn profile_java(profile: &Value) -> LauncherResult<LoaderJava> {
    let bad = || unsupported("loader javaVersion");
    let java = profile.get("javaVersion").ok_or_else(bad)?;
    let major = java
        .get("majorVersion")
        .and_then(Value::as_u64)
        .filter(|m| (8..=99).contains(m))
        .ok_or_else(bad)?;
    let component = match java.get("component") {
        None => None,
        Some(Value::String(name))
            if (1..=64).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') =>
        {
            Some(name.clone())
        }
        Some(_) => return Err(bad()),
    };
    Ok(LoaderJava {
        major: u16::try_from(major).map_err(|_| bad())?,
        component,
    })
}

/// The targets the launcher runs on, in Mojang's rule names.
const TARGETS: [(MetaOs, &str); 6] = {
    [
        (MetaOs::Linux, "x86_64"),
        (MetaOs::Linux, "arm64"),
        (MetaOs::Windows, "x86_64"),
        (MetaOs::Windows, "arm64"),
        (MetaOs::Osx, "x86_64"),
        (MetaOs::Osx, "arm64"),
    ]
};

/// True for an installer library the installer itself carries: one whose
/// artifact URL is empty.
fn carried_by_installer(library: &Value) -> bool {
    library
        .pointer("/downloads/artifact/url")
        .and_then(Value::as_str)
        == Some("")
}

/// The libraries of a whole profile, for the targets the launcher runs on:
/// a rule's `arch: "x64"` is the launcher's `x86_64`, and a library no target
/// takes (FreeBSD, 32-bit, RISC-V, POWER) is left out instead of pinned.
pub(super) fn whole_profile_libraries(list: &[Value]) -> LauncherResult<Vec<Value>> {
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let mut entry = entry.clone();
        if let Some(rules) = entry.get_mut("rules").and_then(Value::as_array_mut) {
            for rule in rules {
                if let Some(arch) = rule.pointer_mut("/os/arch")
                    && arch.as_str() == Some("x64")
                {
                    *arch = "x86_64".into();
                }
            }
        }
        let mut taken = false;
        for (os, arch) in TARGETS {
            let ctx = crate::install::rules::RuleContext::with_default_features(os, arch, None);
            // A rule the launcher does not know refuses the profile here.
            if crate::install::rules::evaluate(entry.get("rules"), &ctx)? {
                taken = true;
                break;
            }
        }
        if taken {
            out.push(entry);
        }
    }
    Ok(out)
}

/// What an installer jar holds, read with bounds.
pub struct InstallerContents {
    pub spec: u64,
    pub install_profile: Value,
    pub version_profile: Value,
    pub data: BTreeMap<String, String>,
    pub processors: Vec<Processor>,
    pub embedded: Vec<EmbeddedFile>,
    /// Read for the server side only.
    pub server_arguments: Option<ServerArguments>,
}

/// The OSes a natives map may name, as Mojang's rules name them.
const NATIVE_OSES: [&str; 3] = ["linux", "osx", "windows"];

/// A Fabric-style library with a `natives` map (`{"linux": "natives-linux"}`,
/// no `downloads`): one native jar for each OS it names, the classifier added
/// to its coordinate, each allowed only on its OS. A library that also has
/// rules of its own is refused: the two do not combine.
fn fabric_natives(
    entry: &Value,
    name: &str,
    rules: Option<&Value>,
) -> LauncherResult<Vec<LoaderLibrary>> {
    let bad = || unsupported("loader library natives");
    if rules.is_some() {
        return Err(bad());
    }
    let map = entry
        .get("natives")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty() && m.len() <= NATIVE_OSES.len())
        .ok_or_else(bad)?;
    let base = entry
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| unsupported("loader library url"))?;
    let coordinate = Coordinate::parse(name)?;
    if coordinate.classifier.is_some() || coordinate.extension != "jar" {
        return Err(bad());
    }
    let exclude = extract_exclude(entry)?;
    let mut out = Vec::with_capacity(map.len());
    for (os, classifier) in map {
        if !NATIVE_OSES.contains(&os.as_str()) {
            return Err(bad());
        }
        // Only 64-bit JVMs are supported.
        let classifier = classifier
            .as_str()
            .ok_or_else(bad)?
            .replace("${arch}", "64");
        let native = Coordinate::parse(&format!(
            "{}:{}:{}:{classifier}",
            coordinate.group, coordinate.artifact, coordinate.version
        ))?;
        let path = native.path();
        let url = format!("{}/{path}", base.trim_end_matches('/'));
        // Babric's profiles also give each jar's hash in Mojang's form; it is
        // taken only for the same address.
        let declared = entry
            .pointer("/downloads/classifiers")
            .and_then(|c| c.get(&classifier))
            .filter(|d| d.get("url").and_then(Value::as_str) == Some(url.as_str()));
        let (sha1, size) = match declared {
            Some(download) => (
                optional_sha1(download.get("sha1"))?,
                download.get("size").and_then(Value::as_u64),
            ),
            None => (None, None),
        };
        out.push(LoaderLibrary {
            name: format!("{name}:{classifier}"),
            url,
            path,
            sha1,
            size,
            rules: Some(serde_json::json!([{ "action": "allow", "os": { "name": os } }])),
            natives: Some(exclude.clone()),
        });
    }
    Ok(out)
}

/// The entry-name prefixes a native jar's `extract.exclude` keeps out.
fn extract_exclude(entry: &Value) -> LauncherResult<Vec<String>> {
    let bad = || unsupported("loader library natives");
    match entry.pointer("/extract/exclude") {
        None => Ok(Vec::new()),
        Some(list) => list
            .as_array()
            .filter(|l| l.len() <= 16)
            .ok_or_else(bad)?
            .iter()
            .map(|e| {
                e.as_str()
                    .filter(|e| !e.is_empty() && e.len() <= 128)
                    .map(str::to_owned)
                    .ok_or_else(bad)
            })
            .collect(),
    }
}

/// A native jar in Mojang's older form: `natives` names one OS and its
/// classifier, `downloads.classifiers` holds that jar with its hash, and the
/// entry's own rules name the OS and processor (Cleanroom's LWJGL 3).
fn classifier_native(
    entry: &Value,
    name: &str,
    rules: Option<&Value>,
) -> LauncherResult<LoaderLibrary> {
    let bad = || unsupported("loader library natives");
    let map = entry
        .get("natives")
        .and_then(Value::as_object)
        .filter(|m| m.len() == 1)
        .ok_or_else(bad)?;
    let (os, classifier) = map.iter().next().ok_or_else(bad)?;
    let classifier = classifier.as_str().ok_or_else(bad)?;
    if !NATIVE_OSES.contains(&os.as_str()) || rules.is_none() {
        return Err(bad());
    }
    let coordinate = Coordinate::parse(name)?;
    if coordinate.classifier.is_some() || coordinate.extension != "jar" {
        return Err(bad());
    }
    let native = Coordinate::parse(&format!(
        "{}:{}:{}:{classifier}",
        coordinate.group, coordinate.artifact, coordinate.version
    ))?;
    let download = entry
        .pointer("/downloads/classifiers")
        .and_then(Value::as_object)
        .filter(|c| c.len() == 1)
        .and_then(|c| c.get(classifier))
        .ok_or_else(bad)?;
    let path = native.path();
    let url = download
        .get("url")
        .and_then(Value::as_str)
        .filter(|url| url.ends_with(&format!("/{path}")))
        .ok_or_else(bad)?;
    Ok(LoaderLibrary {
        name: format!("{name}:{classifier}"),
        url: url.to_owned(),
        path,
        sha1: Some(optional_sha1(download.get("sha1"))?.ok_or_else(bad)?),
        size: Some(
            download
                .get("size")
                .and_then(Value::as_u64)
                .ok_or_else(bad)?,
        ),
        rules: rules.cloned(),
        natives: Some(extract_exclude(entry)?),
    })
}

pub(super) fn read_entry<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    max: u64,
) -> LauncherResult<Option<Vec<u8>>> {
    let mut entry = match zip.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(_) => return Err(unsupported("installer archive")),
    };
    if entry.size() > max {
        return Err(unsupported("installer entry too large"));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
    entry
        .by_ref()
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unsupported("installer archive"))?;
    if bytes.len() as u64 > max {
        return Err(unsupported("installer entry too large"));
    }
    Ok(Some(bytes))
}

/// Reads one file out of an installer jar.
pub fn installer_entry(installer: &[u8], name: &str) -> LauncherResult<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(installer))
        .map_err(|_| unsupported("installer archive"))?;
    read_entry(&mut zip, name, MAX_ENTRY_BYTES)?.ok_or_else(|| unsupported("installer entry"))
}

fn strings(value: Option<&Value>) -> LauncherResult<Vec<String>> {
    match value {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| unsupported("installer processor"))
            })
            .collect(),
        Some(_) => Err(unsupported("installer processor")),
    }
}

/// Gives the server's side its own name for a file that a step both sides run writes
/// under one coordinate and without a declared hash: Forge's `MERGED_MAPPINGS` (1.17 to
/// 1.20) holds each side's own names, and both sides record its size and hash, so a
/// world's server and the installation would break each other in the shared Maven tree.
/// Steps name such a file only through its `data` key.
fn keep_server_files_apart(install_profile: &Value, data: &mut BTreeMap<String, String>) {
    let steps = install_profile.get("processors").and_then(Value::as_array);
    for step in steps.into_iter().flatten() {
        let declared = step
            .get("outputs")
            .and_then(Value::as_object)
            .is_some_and(|o| !o.is_empty());
        let one_side = step
            .get("sides")
            .and_then(Value::as_array)
            .is_some_and(|s| !s.is_empty());
        let Some(args) = step.get("args").and_then(Value::as_array) else {
            continue;
        };
        if declared || one_side {
            continue;
        }
        for pair in args.windows(2) {
            let key = (pair[0].as_str() == Some("--output"))
                .then(|| pair[1].as_str()?.strip_prefix('{')?.strip_suffix('}'))
                .flatten();
            let Some((key, value)) = key.and_then(|k| Some((k, data.get_mut(k)?))) else {
                continue;
            };
            // Read from the profile, not from `data`: a key two steps write is renamed once.
            let both = &install_profile["data"][key];
            if both["client"] != both["server"] || both["server"].as_str() != Some(value) {
                continue;
            }
            let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
                continue;
            };
            let (name, extension) = match inner.split_once('@') {
                Some((name, extension)) => (name, format!("@{extension}")),
                None => (inner, String::new()),
            };
            let joint = if name.split(':').count() > 3 {
                '-'
            } else {
                ':'
            };
            *value = format!("[{name}{joint}server{extension}]");
        }
    }
}

impl InstallerContents {
    pub fn read(bytes: &[u8], kind: LoaderKind) -> LauncherResult<Self> {
        Self::read_side(bytes, kind, InstallSide::Client)
    }

    /// Reads the installer for one side: that side's `data` values and
    /// processors. For the server, the step that only unpacks start scripts
    /// is left out, files bound for `{ROOT}/libraries/` go to the Maven tree,
    /// and the start arguments are read from the installer.
    pub fn read_side(bytes: &[u8], kind: LoaderKind, side: InstallSide) -> LauncherResult<Self> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| unsupported("installer archive"))?;
        let install_bytes = read_entry(&mut zip, "install_profile.json", MAX_PROFILE_BYTES as u64)?
            .ok_or_else(|| unsupported("install_profile.json"))?;
        let mut install_profile: Value = serde_json::from_slice(&install_bytes)
            .map_err(|_| unsupported("install_profile.json"))?;
        if let (Some(install), Some(info)) = (
            install_profile.get("install"),
            install_profile.get("versionInfo"),
        ) {
            return Self::legacy(&mut zip, install.clone(), info.clone(), side);
        }
        // NeoForge of late November 2024 (21.3.38 to 21.4.0) writes the number as text.
        let spec = install_profile
            .get("spec")
            .and_then(|spec| spec.as_u64().or_else(|| spec.as_str()?.parse().ok()));
        let json_name = install_profile.get("json").and_then(Value::as_str);
        let (Some(spec), Some(json_name)) = (spec, json_name) else {
            return Err(old_installer(kind));
        };
        if spec > 1 {
            return Err(unsupported("install profile spec"));
        }
        let version_bytes = read_entry(
            &mut zip,
            json_name.trim_start_matches('/'),
            MAX_PROFILE_BYTES as u64,
        )?
        .ok_or_else(|| unsupported("installer version profile"))?;
        let version_profile: Value = serde_json::from_slice(&version_bytes)
            .map_err(|_| unsupported("installer version profile"))?;

        let mut data = BTreeMap::new();
        if let Some(entries) = install_profile.get("data").and_then(Value::as_object) {
            for (key, value) in entries {
                let valid_key = !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
                let value = value.get(side.key()).and_then(Value::as_str);
                match (valid_key, value) {
                    (true, Some(value)) => {
                        data.insert(key.clone(), value.to_owned());
                    }
                    _ => return Err(unsupported("install profile data")),
                }
            }
        }
        if side == InstallSide::Server {
            keep_server_files_apart(&install_profile, &mut data);
        }
        let mut processors = Vec::new();
        for processor in install_profile
            .get("processors")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let sides = strings(processor.get("sides"))?;
            if !sides.is_empty() && !sides.iter().any(|s| s == side.key()) {
                continue;
            }
            let mut args = strings(processor.get("args"))?;
            if side == InstallSide::Server {
                if args
                    .windows(2)
                    .any(|w| w[0] == "--task" && w[1] == "EXTRACT_FILES")
                {
                    continue;
                }
                for arg in &mut args {
                    if let Some(rest) = arg.strip_prefix("{ROOT}/libraries/") {
                        *arg = format!("{{LIBRARY_DIR}}/{rest}");
                    }
                }
            }
            let jar = processor
                .get("jar")
                .and_then(Value::as_str)
                .ok_or_else(|| unsupported("installer processor"))?;
            Coordinate::parse(jar)?;
            let classpath = strings(processor.get("classpath"))?;
            for entry in &classpath {
                Coordinate::parse(entry)?;
            }
            let mut outputs = BTreeMap::new();
            if let Some(map) = processor.get("outputs").and_then(Value::as_object) {
                for (file, sha1) in map {
                    let sha1 = sha1
                        .as_str()
                        .ok_or_else(|| unsupported("installer processor"))?;
                    outputs.insert(file.clone(), sha1.to_owned());
                }
            }
            processors.push(Processor {
                jar: jar.to_owned(),
                classpath,
                args,
                outputs,
                main_class: None,
            });
        }

        let mut embedded = Vec::new();
        let mut names = Vec::new();
        for name in zip.file_names() {
            let name = name.map_err(|_| unsupported("installer archive"))?;
            if name.starts_with("maven/") && !name.ends_with('/') {
                names.push(name.into_owned());
            }
        }
        for name in names {
            let path = name["maven/".len()..].to_owned();
            validate_relative_path(&path)?;
            let bytes = read_entry(&mut zip, &name, MAX_ENTRY_BYTES)?
                .ok_or_else(|| unsupported("installer entry"))?;
            embedded.push(EmbeddedFile {
                path,
                sha1: Sha1::parse(&sha1_hex(&bytes))?,
                size: bytes.len() as u64,
                entry: None,
            });
        }
        embedded.sort_by(|a, b| a.path.cmp(&b.path));
        let shim = install_profile
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|path| path.ends_with(":shim"));
        let server_arguments = match side {
            InstallSide::Client => None,
            InstallSide::Server if !shim && zip.index_for_name("data/unix_args.txt").is_some() => {
                Some(ServerArguments {
                    unix: server_arguments(&mut zip, "data/unix_args.txt")?,
                    windows: server_arguments(&mut zip, "data/win_args.txt")?,
                })
            }
            InstallSide::Server => {
                let game = install_profile
                    .get("minecraft")
                    .and_then(Value::as_str)
                    .ok_or_else(|| unsupported("install profile"))?;
                Some(jar_command(&mut zip, &install_profile, game)?)
            }
        };
        if let Some(map) = install_profile.as_object_mut() {
            for key in INSTALLER_EXTRAS {
                map.remove(key);
            }
        }
        Ok(Self {
            spec,
            install_profile,
            version_profile,
            data,
            processors,
            embedded,
            server_arguments,
        })
    }

    /// Forge's installers before 1.12.2 build 2851: `install` names the universal jar
    /// packed in the installer, `versionInfo` is the version profile in the launcher's
    /// old format, and nothing runs at install time (FML patches the game as it
    /// starts). The profile's libraries are rewritten to the current format: the
    /// universal jar comes from the installer, a library without a repository from
    /// Mojang's, and a declared checksum pins the jar (the first is the jar's own; two
    /// of Forge's old Scala jars have no `.sha1` file). The client leaves out the
    /// server's own libraries; the server takes only those marked `serverreq`
    /// (Mojang's server JAR holds the rest) and starts from the universal jar's
    /// manifest (1.7.10, 1.8.9).
    fn legacy<R: Read + std::io::Seek>(
        zip: &mut zip::ZipArchive<R>,
        mut install: Value,
        mut version_profile: Value,
        side: InstallSide,
    ) -> LauncherResult<Self> {
        let forge = install
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| unsupported("install path"))?
            .to_owned();
        let entry = install
            .get("filePath")
            .and_then(Value::as_str)
            .filter(|name| !name.contains('/') && !name.contains('\\'))
            .ok_or_else(|| unsupported("install filePath"))?
            .to_owned();
        validate_relative_path(&entry)?;
        let bytes = read_entry(zip, &entry, MAX_ENTRY_BYTES)?
            .ok_or_else(|| unsupported("installer entry"))?;
        let coordinate = Coordinate::parse(&forge)?;
        let server_arguments = match side {
            InstallSide::Client => None,
            InstallSide::Server => {
                let game = install
                    .get("minecraft")
                    .and_then(Value::as_str)
                    .ok_or_else(|| unsupported("installer game version"))?;
                Some(command_of_jar(&bytes, &coordinate, game)?)
            }
        };
        let universal = EmbeddedFile {
            path: coordinate.path(),
            sha1: Sha1::parse(&sha1_hex(&bytes))?,
            size: bytes.len() as u64,
            entry: Some(entry),
        };

        // The earliest builds (1.6.x, 1.7.2, 1.7.10 before 10.13.4) repeat the whole game
        // profile instead of naming it in `inheritsFrom`: they are read as the later
        // builds are, the game's own libraries and natives coming from Mojang's
        // profile of the version the installer names.
        let whole = match version_profile.get("inheritsFrom") {
            None => true,
            Some(Value::String(_)) => false,
            Some(_) => return Err(unsupported("loader inheritsFrom")),
        };
        if whole {
            let game = install
                .get("minecraft")
                .and_then(Value::as_str)
                .filter(|game| valid_version(game))
                .ok_or_else(|| unsupported("installer game version"))?
                .to_owned();
            version_profile["inheritsFrom"] = Value::String(game);
        }

        let mut libraries = Vec::new();
        for library in version_profile
            .get("libraries")
            .and_then(Value::as_array)
            .ok_or_else(|| unsupported("loader libraries"))?
        {
            let name = library
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| unsupported("loader library name"))?;
            if whole && !forge_s_own(library) {
                continue;
            }
            // LaunchWrapper before 1.12 stops on Java 8 from update 20
            // (`ConcurrentModificationException` in `Launch.launch`, Forge 1.7.2 to
            // 1.8): 1.12 is the same loader with that fixed, as Prism and MultiMC run.
            let name = match name {
                "net.minecraft:launchwrapper:1.9"
                | "net.minecraft:launchwrapper:1.10"
                | "net.minecraft:launchwrapper:1.11" => "net.minecraft:launchwrapper:1.12",
                name => name,
            };
            let wanted = match side {
                InstallSide::Client => {
                    library.get("clientreq").and_then(Value::as_bool) != Some(false)
                }
                InstallSide::Server => {
                    name == forge || library.get("serverreq").and_then(Value::as_bool) == Some(true)
                }
            };
            if !wanted {
                continue;
            }
            let path = Coordinate::parse(name)?.path();
            let url = if name == forge {
                String::new()
            } else {
                let base = match library.get("url") {
                    None => legacy_library_base(name, None),
                    Some(Value::String(base)) => legacy_library_base(name, Some(base)),
                    Some(_) => return Err(unsupported("loader library url")),
                };
                format!("{}/{path}", base.trim_end_matches('/'))
            };
            let mut artifact = serde_json::json!({ "path": path, "url": url });
            if let Some(sha1) = library.pointer("/checksums/0") {
                artifact["sha1"] = sha1.clone();
            }
            libraries.push(serde_json::json!({
                "name": name,
                "downloads": { "artifact": artifact },
            }));
        }
        version_profile["libraries"] = Value::Array(libraries);
        if let Some(map) = install.as_object_mut() {
            for key in INSTALLER_EXTRAS {
                map.remove(key);
            }
        }
        Ok(Self {
            spec: 0,
            install_profile: install,
            version_profile,
            data: BTreeMap::new(),
            processors: Vec::new(),
            embedded: vec![universal],
            server_arguments,
        })
    }
}

/// Of a Forge profile that repeats the whole game profile, the libraries it
/// takes over: every plain jar, the game's among them in the versions Forge wants
/// (Guava 16 for 1.7.10's 15), each replacing the game's own as `inheritsFrom` does.
/// LWJGL and the other libraries with natives or rules for an OS stay the game's,
/// from Mojang's profile.
fn forge_s_own(library: &Value) -> bool {
    library.get("natives").is_none() && library.get("rules").is_none()
}

#[cfg(test)]
mod cleanroom_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Fabric Loader up to 0.10.6 names its builds with a `+`, and none of them could be
    /// installed on any game version.
    #[test]
    fn a_profile_id_with_a_plus_is_taken() {
        let profile = |id: &str| serde_json::json!({ "id": id, "inheritsFrom": "1.16.3", "mainClass": "net.fabricmc.loader.launch.knot.KnotClient" });
        let (id, _) =
            profile_identity(&profile("fabric-loader-0.10.6+build.214-1.16.3"), "1.16.3").unwrap();
        assert_eq!(id, "fabric-loader-0.10.6-build.214-1.16.3");
        for bad in ["../x", "a/b", "", "a%2Fb"] {
            assert!(profile_identity(&profile(bad), "1.16.3").is_err(), "{bad}");
        }
    }

    /// 1.8.9's profile has natives for Windows alone, named with `${arch}`: the entry
    /// was passed on as it came and refused the whole LabyMod build on every system.
    #[test]
    fn labymod_natives_of_one_system_get_their_name() {
        let file = serde_json::json!({ "url": "https://libraries.minecraft.net/x.jar", "sha1": "a".repeat(40), "size": 1 });
        let twitch = serde_json::json!({
            "name": "tv.twitch:twitch-external-platform:4.5",
            "natives": { "windows": "natives-windows-${arch}" },
            "rules": [{ "action": "allow", "os": { "name": "windows" } }],
            "downloads": { "classifiers": { "natives-windows-32": file, "natives-windows-64": file } },
        });
        let named = serde_json::json!({
            "name": "a:b:1",
            "natives": { "linux": "natives-linux" },
            "downloads": { "classifiers": { "natives-linux": file } },
        });
        let out = labymod_natives(&[twitch, named.clone()]).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0]["natives"],
            serde_json::json!({ "windows": "natives-windows-64" })
        );
        assert_eq!(
            out[0]["downloads"]["classifiers"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            ["natives-windows-64"]
        );
        assert_eq!(out[1], named);
    }

    #[test]
    fn old_profiles_take_their_libraries_from_where_the_files_are() {
        assert_eq!(legacy_library_base("a:b:1", None), MOJANG_LIBRARIES);
        assert_eq!(
            legacy_library_base("org.ow2.asm:asm-all:5.1", None),
            MAVEN_CENTRAL
        );
        assert_eq!(
            legacy_library_base("org.ow2.asm:asm-all:5.0.3", None),
            MOJANG_LIBRARIES
        );
        for forge in [
            "https://files.minecraftforge.net/maven/",
            "http://files.minecraftforge.net/maven/",
            "http://maven.minecraftforge.net/",
        ] {
            assert_eq!(
                legacy_library_base("a:b:1", Some(forge)),
                super::super::meta::FORGE_MAVEN,
                "{forge}"
            );
        }
        assert_eq!(
            legacy_library_base("a:b:1", Some("https://maven.minecraftforge.net/")),
            "https://maven.minecraftforge.net/"
        );
        // Anything else stays as named, for the source policy to judge.
        assert_eq!(
            legacy_library_base("a:b:1", Some("http://files.minecraftforge.net/other/")),
            "http://files.minecraftforge.net/other/"
        );
    }

    #[test]
    fn only_reviewed_legacy_lwjgl_builds_pass() {
        let library = |name: &str, sha1: &str| LoaderLibrary {
            name: name.to_owned(),
            path: Coordinate::parse(name).unwrap().path(),
            url: "https://maven.legacyfabric.net/x.jar".to_owned(),
            sha1: Some(Sha1::parse(sha1).unwrap()),
            size: Some(1),
            rules: None,
            natives: None,
        };
        let reviewed: Vec<LoaderLibrary> = LEGACY_LWJGL
            .iter()
            .map(|(name, sha1)| library(name, sha1))
            .chain([library(
                "net.legacyfabric:intermediary:1.8.9",
                "0000000000000000000000000000000000000000",
            )])
            .collect();
        assert!(lwjgl_reviewed(&reviewed, LEGACY_LWJGL));
        let other = "1111111111111111111111111111111111111111";
        for bad in [
            library("org.lwjgl.lwjgl:lwjgl:2.9.4+legacyfabric.17", other),
            library("org.lwjgl.lwjgl:lwjgl:2.9.4+legacyfabric.18", other),
            library(
                "org.lwjgl.lwjgl:lwjgl-platform:2.9.4+legacyfabric.17:natives-linux",
                LEGACY_LWJGL[0].1,
            ),
            library("org.lwjgl:lwjgl:3.3.3", other),
        ] {
            assert!(
                !lwjgl_reviewed(std::slice::from_ref(&bad), LEGACY_LWJGL),
                "{}",
                bad.name
            );
        }
    }

    #[test]
    fn a_natives_map_becomes_one_jar_per_os() {
        let entry = serde_json::json!({
            "name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.4+legacyfabric.17",
            "url": "https://maven.legacyfabric.net/",
            "natives": {"linux": "natives-linux", "osx": "natives-osx", "windows": "natives-windows-${arch}"},
            "extract": {"exclude": ["META-INF/"]}
        });
        let name = entry["name"].as_str().unwrap();
        let mut natives = fabric_natives(&entry, name, None).unwrap();
        natives.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(natives.len(), 3);
        assert_eq!(
            natives[0].url,
            "https://maven.legacyfabric.net/org/lwjgl/lwjgl/lwjgl-platform/2.9.4+legacyfabric.17/lwjgl-platform-2.9.4+legacyfabric.17-natives-linux.jar"
        );
        assert_eq!(
            natives[0].natives.as_deref(),
            Some(&["META-INF/".to_owned()][..])
        );
        assert_eq!(natives[0].rules.as_ref().unwrap()[0]["os"]["name"], "linux");
        assert!(natives[2].path.ends_with("-natives-windows-64.jar"));
        assert!(Coordinate::parse(&natives[2].name).is_ok());

        let refused = |entry: serde_json::Value, rules: Option<&Value>| {
            fabric_natives(&entry, name, rules).is_err()
        };
        let with = |key: &str, value: serde_json::Value| {
            let mut e = entry.clone();
            e[key] = value;
            e
        };
        assert!(refused(entry.clone(), Some(&serde_json::json!([]))));
        assert!(refused(
            with("natives", serde_json::json!({"beos": "natives-beos"})),
            None
        ));
        assert!(refused(
            with("natives", serde_json::json!({"linux": "../x"})),
            None
        ));
        assert!(refused(
            with("natives", serde_json::json!({"linux": 1})),
            None
        ));
        assert!(refused(with("natives", serde_json::json!({})), None));
        assert!(refused(
            with("natives", serde_json::json!(["natives-linux"])),
            None
        ));
        assert!(refused(
            with("extract", serde_json::json!({"exclude": [""]})),
            None
        ));
        assert!(refused(
            with("extract", serde_json::json!({"exclude": "META-INF/"})),
            None
        ));
        let mut no_url = entry.clone();
        no_url.as_object_mut().unwrap().remove("url");
        assert!(refused(no_url, None));
        assert!(fabric_natives(&entry, "a:b:c:natives", None).is_err());
    }

    #[test]
    fn installers_live_on_their_maven() {
        let (url, path) = installer_location(LoaderKind::Forge, "1.21.1", "1.21.1-52.1.0").unwrap();
        assert_eq!(
            url,
            "https://maven.minecraftforge.net/net/minecraftforge/forge/1.21.1-52.1.0/forge-1.21.1-52.1.0-installer.jar"
        );
        assert_eq!(
            path,
            "net/minecraftforge/forge/1.21.1-52.1.0/forge-1.21.1-52.1.0-installer.jar"
        );
        let (url, _) = installer_location(LoaderKind::NeoForge, "1.21.1", "21.1.262").unwrap();
        assert_eq!(
            url,
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.262/neoforge-21.1.262-installer.jar"
        );
        let (url, _) =
            installer_location(LoaderKind::NeoForge, "1.20.1", "1.20.1-47.1.106").unwrap();
        assert!(
            url.ends_with(
                "/net/neoforged/forge/1.20.1-47.1.106/forge-1.20.1-47.1.106-installer.jar"
            )
        );
        // Every build from 1.6.1 on; before, Forge is a jar mod with no installer.
        assert!(installer_location(LoaderKind::Forge, "1.12.2", "1.12.2-14.23.5.2847").is_ok());
        assert!(installer_location(LoaderKind::Forge, "1.6.4", "1.6.4-9.11.1.1345").is_ok());
        let old = installer_location(LoaderKind::Forge, "1.5.2", "1.5.2-7.8.1.738").unwrap_err();
        assert_eq!(old.code, ErrorCode::Internal);
        let wrong = installer_location(LoaderKind::NeoForge, "1.21.1", "21.4.1").unwrap_err();
        assert_eq!(wrong.code, ErrorCode::InvalidInput);
        assert!(installer_location(LoaderKind::Forge, "1.21.1", "1.20.1-47.4.10").is_err());
    }

    fn legacy_installer(file_path: &str) -> Vec<u8> {
        legacy_installer_with(file_path, b"universal")
    }

    fn legacy_installer_with(file_path: &str, universal: &[u8]) -> Vec<u8> {
        use std::io::Write as _;
        let profile = serde_json::json!({
            "install": {
                "path": "net.minecraftforge:forge:1.8.9-11.15.1.2318-1.8.9",
                "filePath": file_path,
                "minecraft": "1.8.9",
                "logo": "/big_logo.png",
            },
            "versionInfo": {
                "id": "1.8.9-forge1.8.9-11.15.1.2318-1.8.9",
                "inheritsFrom": "1.8.9",
                "jar": "1.8.9",
                "mainClass": "net.minecraft.launchwrapper.Launch",
                "minecraftArguments": "--username ${auth_player_name} --tweakClass net.minecraftforge.fml.common.launcher.FMLTweaker",
                "libraries": [
                    {"name": "net.minecraftforge:forge:1.8.9-11.15.1.2318-1.8.9", "url": "https://maven.minecraftforge.net/"},
                    {"name": "net.minecraft:launchwrapper:1.12", "serverreq": true},
                    {"name": "jline:jline:2.13", "url": "https://maven.minecraftforge.net/", "serverreq": true, "clientreq": false},
                    {
                        "name": "org.scala-lang:scala-xml_2.11:1.0.2",
                        "url": "https://maven.minecraftforge.net/",
                        "checksums": ["7a80ec00aec122fba7cd4e0d4cdd87ff7e4cb6d0", "62736b01689d56b6d09a0164b7ef9da2b0b9633d"],
                        "serverreq": true,
                        "clientreq": true
                    }
                ]
            }
        });
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("install_profile.json", options).unwrap();
        zip.write_all(profile.to_string().as_bytes()).unwrap();
        zip.start_file("forge-1.8.9-11.15.1.2318-1.8.9-universal.jar", options)
            .unwrap();
        zip.write_all(universal).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_server_keeps_its_own_copy_of_a_file_both_sides_write() {
        // The shape of Forge 1.20.1-47.3.0's profile.
        let profile = serde_json::json!({
            "data": {
                "MERGED_MAPPINGS": {
                    "client": "[de.oceanlabs.mcp:mcp_config:1.20.1:mappings-merged@txt]",
                    "server": "[de.oceanlabs.mcp:mcp_config:1.20.1:mappings-merged@txt]",
                },
                "PLAIN": { "client": "[a:b:1]", "server": "[a:b:1]" },
                "MC_SRG": { "client": "[net.minecraft:client:1:srg]", "server": "[net.minecraft:server:1:srg]" },
                "DECLARED": { "client": "[a:c:1:x]", "server": "[a:c:1:x]" },
                "READ": { "client": "[a:d:1:x]", "server": "[a:d:1:x]" },
            },
            "processors": [
                { "args": ["--right", "{READ}", "--output", "{MERGED_MAPPINGS}"] },
                { "args": ["--again", "--output", "{MERGED_MAPPINGS}"] },
                { "args": ["--output", "{PLAIN}"] },
                { "args": ["--output", "{MC_SRG}"] },
                { "args": ["--output", "{DECLARED}"], "outputs": { "{DECLARED}": "'00'" } },
                { "args": ["--output"] },
            ],
        });
        let mut data: BTreeMap<String, String> = profile["data"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v["server"].as_str().unwrap().to_owned()))
            .collect();
        keep_server_files_apart(&profile, &mut data);
        assert_eq!(
            data["MERGED_MAPPINGS"],
            "[de.oceanlabs.mcp:mcp_config:1.20.1:mappings-merged-server@txt]"
        );
        assert_eq!(data["PLAIN"], "[a:b:1:server]");
        assert_eq!(data["MC_SRG"], "[net.minecraft:server:1:srg]");
        assert_eq!(data["DECLARED"], "[a:c:1:x]");
        assert_eq!(data["READ"], "[a:d:1:x]");
        for value in data.values() {
            Coordinate::parse(value.trim_matches(['[', ']'])).unwrap();
        }
    }

    #[test]
    fn an_old_forge_server_takes_its_libraries_and_starts_from_the_universal_jar() {
        let mut manifest = "Manifest-Version: 1.0\r\nTweakClass: net.minecraftforge.fml.common.launcher.FMLTweaker\r\nClass-Path: libraries/net/minecraft/launchwrapper/1.12/launchwrapper-1\r\n .12.jar libraries/jline/jline/2.13/jline-2.13.jar minecraft_server.1.8.9.jar\r\nMain-Class: net.minecraftforge.fml.relauncher.ServerLaunchWrapper\r\n".to_owned();
        // A signed manifest: a digest for every class follows (162 KiB in
        // Forge 1.8.9's), and its `Main-Class` entries are not the jar's.
        for class in 0..2000 {
            manifest.push_str(&format!(
                "\r\nName: net/minecraftforge/C{class}.class\r\nMain-Class: x.Y\r\nSHA-256-Digest: MdWIiX4OOfE2aefloA+1GaXaZKW52cSH/VI5Y1e2CuE=\r\n"
            ));
        }
        assert!(manifest.len() > 128 * 1024);
        let universal = jar_of(&[("META-INF/MANIFEST.MF", &manifest)]);
        let bytes =
            legacy_installer_with("forge-1.8.9-11.15.1.2318-1.8.9-universal.jar", &universal);
        let contents =
            InstallerContents::read_side(&bytes, LoaderKind::Forge, InstallSide::Server).unwrap();
        let names: Vec<&str> = contents.version_profile["libraries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["name"].as_str().unwrap())
            .collect();
        // Forge itself and the libraries marked for the server: jline, which
        // the client leaves out, is in.
        assert_eq!(
            names,
            [
                "net.minecraftforge:forge:1.8.9-11.15.1.2318-1.8.9",
                "net.minecraft:launchwrapper:1.12",
                "jline:jline:2.13",
                "org.scala-lang:scala-xml_2.11:1.0.2",
            ]
        );
        assert_eq!(contents.embedded.len(), 1);
        let arguments = contents.server_arguments.unwrap();
        assert_eq!(
            arguments.unix,
            [
                "-cp",
                "libraries/net/minecraftforge/forge/1.8.9-11.15.1.2318-1.8.9/forge-1.8.9-11.15.1.2318-1.8.9.jar:libraries/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar:libraries/jline/jline/2.13/jline-2.13.jar:{MINECRAFT_JAR}",
                "net.minecraftforge.fml.relauncher.ServerLaunchWrapper",
            ]
        );
        // The client reads the same installer as before, with no command.
        assert!(
            InstallerContents::read(&bytes, LoaderKind::Forge)
                .unwrap()
                .server_arguments
                .is_none()
        );

        // A universal jar that is no jar, or names files outside `libraries/`
        // or another game's server JAR, refuses the server.
        for bad in [
            b"universal".to_vec(),
            jar_of(&[(
                "META-INF/MANIFEST.MF",
                "Class-Path: ../evil.jar\nMain-Class: a.Main\n",
            )]),
            jar_of(&[(
                "META-INF/MANIFEST.MF",
                "Class-Path: minecraft_server.1.7.10.jar\nMain-Class: a.Main\n",
            )]),
            jar_of(&[("META-INF/MANIFEST.MF", "Class-Path: libraries/a.jar\n")]),
        ] {
            let bytes = legacy_installer_with("forge-1.8.9-11.15.1.2318-1.8.9-universal.jar", &bad);
            assert!(
                InstallerContents::read_side(&bytes, LoaderKind::Forge, InstallSide::Server)
                    .is_err()
            );
        }
    }

    #[test]
    fn an_old_forge_installer_brings_its_universal_jar_and_a_profile() {
        let bytes = legacy_installer("forge-1.8.9-11.15.1.2318-1.8.9-universal.jar");
        let contents = InstallerContents::read(&bytes, LoaderKind::Forge).unwrap();
        assert_eq!(contents.install_profile["minecraft"], "1.8.9");
        assert!(contents.install_profile.get("logo").is_none());
        assert!(contents.processors.is_empty() && contents.data.is_empty());
        let forge_path =
            "net/minecraftforge/forge/1.8.9-11.15.1.2318-1.8.9/forge-1.8.9-11.15.1.2318-1.8.9.jar";
        assert_eq!(
            contents.embedded,
            [EmbeddedFile {
                path: forge_path.to_owned(),
                sha1: Sha1::parse(&sha1_hex(b"universal")).unwrap(),
                size: 9,
                entry: Some("forge-1.8.9-11.15.1.2318-1.8.9-universal.jar".to_owned()),
            }]
        );
        assert_eq!(
            installer_entry(&bytes, &contents.embedded[0].entry_name()).unwrap(),
            b"universal"
        );
        let libraries = contents.version_profile["libraries"].as_array().unwrap();
        let artifacts: Vec<&Value> = libraries
            .iter()
            .map(|l| &l["downloads"]["artifact"])
            .collect();
        // The server-only jline is left out.
        assert_eq!(artifacts.len(), 3);
        assert_eq!(artifacts[0]["path"], forge_path);
        assert_eq!(artifacts[0]["url"], "");
        assert_eq!(
            artifacts[1]["url"],
            "https://libraries.minecraft.net/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar"
        );
        assert!(artifacts[1].get("sha1").is_none());
        assert_eq!(
            artifacts[2]["url"],
            "https://maven.minecraftforge.net/org/scala-lang/scala-xml_2.11/1.0.2/scala-xml_2.11-1.0.2.jar"
        );
        assert_eq!(
            artifacts[2]["sha1"],
            "7a80ec00aec122fba7cd4e0d4cdd87ff7e4cb6d0"
        );
        assert_eq!(
            arguments(&contents.version_profile).unwrap().2.as_deref(),
            Some(
                "--username ${auth_player_name} --tweakClass net.minecraftforge.fml.common.launcher.FMLTweaker"
            )
        );
        assert_eq!(
            profile_identity(&contents.version_profile, "1.8.9").unwrap(),
            (
                "1.8.9-forge1.8.9-11.15.1.2318-1.8.9".to_owned(),
                "net.minecraft.launchwrapper.Launch".to_owned()
            )
        );

        // The universal jar is named by a plain file name inside the installer.
        for bad in ["../forge.jar", "maven/forge.jar", "missing.jar", ""] {
            assert!(
                InstallerContents::read(&legacy_installer(bad), LoaderKind::Forge).is_err(),
                "{bad:?}"
            );
        }
    }

    /// Forge 1.7.2's first build (10.12.0.967): the whole game profile, LWJGL's
    /// natives and the game's libraries included, and no `inheritsFrom`.
    fn whole_profile_installer(info: Value) -> Vec<u8> {
        use std::io::Write as _;
        let profile = serde_json::json!({
            "install": {
                "path": "net.minecraftforge:forge:1.7.2-10.12.0.967",
                "filePath": "forge-1.7.2-10.12.0.967-universal.jar",
                "minecraft": "1.7.2",
            },
            "versionInfo": info,
        });
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("install_profile.json", options).unwrap();
        zip.write_all(profile.to_string().as_bytes()).unwrap();
        zip.start_file("forge-1.7.2-10.12.0.967-universal.jar", options)
            .unwrap();
        zip.write_all(b"universal").unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn forge_1_7_2_profile() -> Value {
        serde_json::json!({
            "id": "1.7.2-Forge10.12.0.967",
            "mainClass": "net.minecraft.launchwrapper.Launch",
            "minecraftArguments": "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${game_assets} --uuid ${auth_uuid} --accessToken ${auth_access_token} --tweakClass cpw.mods.fml.common.launcher.FMLTweaker",
            "libraries": [
                {"name": "net.minecraftforge:forge:1.7.2-10.12.0.967", "url": "https://maven.minecraftforge.net/"},
                {"name": "net.minecraft:launchwrapper:1.9"},
                {"name": "org.ow2.asm:asm-all:4.1"},
                {"name": "org.scala-lang:scala-library:2.10.2", "url": "https://maven.minecraftforge.net/", "checksums": ["e2a9e1a1b2bc2e6bd8be8d0f2e0d8b1e1d5c8f1a"], "serverreq": true, "clientreq": true},
                {"name": "java3d:vecmath:1.3.1"},
                {"name": "lzma:lzma:0.0.1"},
                {"name": "com.google.guava:guava:15.0"},
                {"name": "net.sf.jopt-simple:jopt-simple:4.5", "serverreq": true},
                {"name": "org.lwjgl.lwjgl:lwjgl:2.9.0", "rules": [{"action": "allow"}, {"action": "disallow", "os": {"name": "osx"}}]},
                {"name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.0", "natives": {"linux": "natives-linux", "windows": "natives-windows"}, "extract": {"exclude": ["META-INF/"]}},
                {"name": "net.java.jinput:jinput-platform:2.0.5", "natives": {"linux": "natives-linux", "windows": "natives-windows", "osx": "natives-osx"}}
            ]
        })
    }

    #[test]
    fn an_early_forge_profile_that_repeats_the_game_leaves_the_natives_to_it() {
        let bytes = whole_profile_installer(forge_1_7_2_profile());
        let contents = InstallerContents::read(&bytes, LoaderKind::Forge).unwrap();
        // It names the game it was made for, as the later builds do.
        assert_eq!(
            profile_identity(&contents.version_profile, "1.7.2").unwrap(),
            (
                "1.7.2-Forge10.12.0.967".to_owned(),
                "net.minecraft.launchwrapper.Launch".to_owned()
            )
        );
        let names: Vec<&str> = contents.version_profile["libraries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["name"].as_str().unwrap())
            .collect();
        // Every plain jar, in the profile's order, the game's in Forge's versions;
        // LWJGL and the natives (jinput's too) come from Mojang's profile.
        assert_eq!(
            names,
            [
                "net.minecraftforge:forge:1.7.2-10.12.0.967",
                // LaunchWrapper 1.9 stops on Java 8: 1.12 runs in its place.
                "net.minecraft:launchwrapper:1.12",
                "org.ow2.asm:asm-all:4.1",
                "org.scala-lang:scala-library:2.10.2",
                "java3d:vecmath:1.3.1",
                "lzma:lzma:0.0.1",
                "com.google.guava:guava:15.0",
                "net.sf.jopt-simple:jopt-simple:4.5",
            ]
        );
        assert_eq!(
            contents.version_profile["libraries"][1]["downloads"]["artifact"]["url"],
            "https://libraries.minecraft.net/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar"
        );
        assert_eq!(
            contents.version_profile["libraries"][5]["downloads"]["artifact"]["url"],
            "https://libraries.minecraft.net/lzma/lzma/0.0.1/lzma-0.0.1.jar"
        );
        // The server takes Forge and what is marked for it.
        let server = InstallerContents::read_side(&bytes, LoaderKind::Forge, InstallSide::Server);
        // (Its universal jar here is no jar, so the server's command is refused.)
        assert!(server.is_err());

        // A profile that names another game, or names it in another shape, is
        // refused; one without a game version in its installer too.
        let mut other = forge_1_7_2_profile();
        other["inheritsFrom"] = "1.7.10".into();
        let contents =
            InstallerContents::read(&whole_profile_installer(other), LoaderKind::Forge).unwrap();
        assert!(profile_identity(&contents.version_profile, "1.7.2").is_err());
        let mut odd = forge_1_7_2_profile();
        odd["inheritsFrom"] = serde_json::json!(["1.7.2"]);
        assert!(InstallerContents::read(&whole_profile_installer(odd), LoaderKind::Forge).is_err());
        // A library name that is no coordinate is refused, not skipped.
        let mut junk = forge_1_7_2_profile();
        junk["libraries"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name": "../../evil"}));
        assert!(
            InstallerContents::read(&whole_profile_installer(junk), LoaderKind::Forge).is_err()
        );
    }

    fn modern_installer(unix: &str, win: &str) -> Vec<u8> {
        use std::io::Write as _;
        let profile = serde_json::json!({
            "spec": 1,
            "minecraft": "1.21.1",
            "json": "/version.json",
            "data": {
                "BINPATCH": {"client": "/data/client.lzma", "server": "/data/server.lzma"},
                "PATCHED": {
                    "client": "[net.neoforged:neoforge:21.1.264:client]",
                    "server": "[net.neoforged:neoforge:21.1.264:server]"
                }
            },
            "processors": [
                {"sides": ["server"], "jar": "net.neoforged.installertools:installertools:2.1.2",
                 "args": ["--task", "EXTRACT_FILES", "--archive", "{INSTALLER}"]},
                {"sides": ["server"], "jar": "net.neoforged.installertools:installertools:2.1.2",
                 "args": ["--task", "BUNDLER_EXTRACT", "--input", "{MINECRAFT_JAR}",
                          "--output", "{ROOT}/libraries/", "--libraries"]},
                {"sides": ["client"], "jar": "net.neoforged.installertools:installertools:2.1.2",
                 "args": ["--task", "PROCESS_MINECRAFT_JAR", "--input", "{MINECRAFT_JAR}"]},
                {"jar": "net.neoforged:binarypatcher:2.0.2", "args": ["--patch", "{BINPATCH}"]}
            ],
        });
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in [
            ("install_profile.json", profile.to_string()),
            ("version.json", "{}".to_owned()),
            ("data/unix_args.txt", unix.to_owned()),
            ("data/win_args.txt", win.to_owned()),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// NeoForge 21.3.38 to 21.3.56 and 21.4.0 write `"spec": "1"`.
    #[test]
    fn an_installer_may_write_its_format_as_text() {
        use std::io::{Read as _, Write as _};
        let mut zip = zip::ZipArchive::new(Cursor::new(modern_installer("Main", "Main"))).unwrap();
        for (spec, taken) in [
            ("\"1\"", true),
            ("\"2\"", false),
            ("\"one\"", false),
            ("[1]", false),
        ] {
            let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for index in 0..zip.len() {
                let mut file = zip.by_index(index).unwrap();
                let mut body = String::new();
                file.read_to_string(&mut body).unwrap();
                out.start_file(
                    file.name().unwrap().into_owned(),
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
                out.write_all(
                    body.replace("\"spec\":1", &format!("\"spec\":{spec}"))
                        .as_bytes(),
                )
                .unwrap();
            }
            let bytes = out.finish().unwrap().into_inner();
            let read = InstallerContents::read(&bytes, LoaderKind::NeoForge);
            assert_eq!(read.is_ok(), taken, "{spec}");
        }
    }

    #[test]
    fn a_server_reads_its_side_of_the_installer() {
        let unix = "-DlibraryDirectory=libraries\n-p libraries/a/b/1/b-1.jar:libraries/c/d/2/d-2.jar\n--add-modules ALL-MODULE-PATH\ncpw.mods.bootstraplauncher.BootstrapLauncher --launchTarget forgeserver\n";
        let win = "-DlibraryDirectory=libraries -p libraries/a/b/1/b-1.jar;libraries/c/d/2/d-2.jar cpw.mods.bootstraplauncher.BootstrapLauncher";
        let bytes = modern_installer(unix, win);
        let server =
            InstallerContents::read_side(&bytes, LoaderKind::NeoForge, InstallSide::Server)
                .unwrap();
        assert_eq!(server.data["BINPATCH"], "/data/server.lzma");
        assert_eq!(
            server.data["PATCHED"],
            "[net.neoforged:neoforge:21.1.264:server]"
        );
        // The start-script step is left out, the client's step too; the
        // server's files go to the Maven tree.
        assert_eq!(server.processors.len(), 2);
        assert_eq!(server.processors[0].args[5], "{LIBRARY_DIR}/");
        assert_eq!(
            server.processors[1].jar,
            "net.neoforged:binarypatcher:2.0.2"
        );
        let arguments = server.server_arguments.unwrap();
        assert_eq!(arguments.unix.len(), 8);
        assert_eq!(arguments.windows.len(), 4);

        let mut named = Vec::new();
        let command = arguments
            .command(
                std::path::Path::new("/data/maven"),
                std::path::Path::new("/data/server.jar"),
                &mut |rest: &str| {
                    named.push(rest.to_owned());
                },
            )
            .unwrap();
        assert_eq!(named, ["a/b/1/b-1.jar", "c/d/2/d-2.jar"]);
        if cfg!(windows) {
            assert_eq!(command[0], "-DlibraryDirectory=/data/maven");
            assert_eq!(
                command[2],
                "/data/maven/a/b/1/b-1.jar;/data/maven/c/d/2/d-2.jar"
            );
        } else {
            assert_eq!(
                command,
                [
                    "-DlibraryDirectory=/data/maven",
                    "-p",
                    "/data/maven/a/b/1/b-1.jar:/data/maven/c/d/2/d-2.jar",
                    "--add-modules",
                    "ALL-MODULE-PATH",
                    "cpw.mods.bootstraplauncher.BootstrapLauncher",
                    "--launchTarget",
                    "forgeserver",
                ]
            );
        }

        // The client reads the same installer as before.
        let client = InstallerContents::read(&bytes, LoaderKind::NeoForge).unwrap();
        assert_eq!(client.data["BINPATCH"], "/data/client.lzma");
        assert_eq!(client.processors.len(), 2);
        assert!(client.server_arguments.is_none());
    }

    #[test]
    fn server_arguments_load_nothing_unchecked() {
        for bad in [
            "-javaagent:libraries/x.jar Main",
            "-agentlib:jdwp=transport=dt_socket Main",
            "-agentpath:/tmp/a.so Main",
            "-Xbootclasspath/a:libraries/x.jar Main",
            "-XX:OnOutOfMemoryError=calc Main",
            "-Djava.system.class.loader=Evil Main",
            "@/etc/args Main",
            "-p libraries/../../etc/passwd Main",
            "-p libraries/a/../../x.jar Main",
            "-cp libraries//x.jar Main",
            "Main caf\u{e9}",
            "",
        ] {
            let bytes = modern_installer(bad, "Main");
            assert!(
                InstallerContents::read_side(&bytes, LoaderKind::NeoForge, InstallSide::Server)
                    .is_err(),
                "{bad:?}"
            );
        }
        let many = "Main ".repeat(MAX_ARGUMENTS + 1);
        let bytes = modern_installer(&many, "Main");
        assert!(
            InstallerContents::read_side(&bytes, LoaderKind::NeoForge, InstallSide::Server)
                .is_err()
        );
        let huge = "M".repeat(MAX_ARGUMENTS_BYTES as usize + 1);
        let bytes = modern_installer(&huge, "Main");
        assert!(
            InstallerContents::read_side(&bytes, LoaderKind::NeoForge, InstallSide::Server)
                .is_err()
        );
        // A plain library path and an absolute path outside `libraries/` pass
        // unchanged: only files under `libraries/` are placed.
        let bytes = modern_installer("-Dx=y Main", "Main");
        assert!(
            InstallerContents::read_side(&bytes, LoaderKind::NeoForge, InstallSide::Server).is_ok()
        );
        // An old installer has no server side the launcher runs.
        let old = legacy_installer("forge-1.8.9-11.15.1.2318-1.8.9-universal.jar");
        assert!(
            InstallerContents::read_side(&old, LoaderKind::Forge, InstallSide::Server).is_err()
        );
    }

    fn jar_of(entries: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn forge_installer(path: &str, jar: &[u8]) -> Vec<u8> {
        use std::io::Write as _;
        let coordinate = Coordinate::parse(path).unwrap();
        let profile = serde_json::json!({
            "spec": 0,
            "minecraft": "1.12.2",
            "json": "/version.json",
            "path": path,
        });
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("install_profile.json", options).unwrap();
        zip.write_all(profile.to_string().as_bytes()).unwrap();
        zip.start_file("version.json", options).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.start_file(format!("maven/{}", coordinate.path()), options)
            .unwrap();
        zip.write_all(jar).unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn server_of(bytes: &[u8]) -> LauncherResult<ServerArguments> {
        InstallerContents::read_side(bytes, LoaderKind::Forge, InstallSide::Server)?
            .server_arguments
            .ok_or_else(|| unsupported("server arguments"))
    }

    #[test]
    fn an_older_forge_server_starts_from_its_jar_manifest() {
        let manifest = "Manifest-Version: 1.0\r\nClass-Path: libraries/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar libraries/org/ow2/asm\r\n /asm-debug-all/5.2/asm-debug-all-5.2.jar minecraft_server.1.12.2.jar\r\nMain-Class: net.minecraftforge.fml.relauncher.ServerLaunchWrapper\r\n\r\nName: x\r\nMain-Class: Other\r\n";
        let jar = jar_of(&[("META-INF/MANIFEST.MF", manifest)]);
        let path = "net.minecraftforge:forge:1.12.2-14.23.5.2864";
        let arguments = server_of(&forge_installer(path, &jar)).unwrap();
        assert_eq!(
            arguments.unix,
            [
                "-cp",
                "libraries/net/minecraftforge/forge/1.12.2-14.23.5.2864/forge-1.12.2-14.23.5.2864.jar:libraries/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar:libraries/org/ow2/asm/asm-debug-all/5.2/asm-debug-all-5.2.jar:{MINECRAFT_JAR}",
                "net.minecraftforge.fml.relauncher.ServerLaunchWrapper",
            ]
        );
        assert_eq!(arguments.windows[1].matches(';').count(), 3);
        let mut named = Vec::new();
        let command = arguments
            .command(
                std::path::Path::new("/m"),
                std::path::Path::new("/s/server.jar"),
                &mut |rest: &str| named.push(rest.to_owned()),
            )
            .unwrap();
        assert_eq!(named.len(), 3);
        let separator = if cfg!(windows) { ';' } else { ':' };
        assert!(command[1].ends_with(&format!("{separator}/s/server.jar")));

        // A class path outside `libraries/` or a strange main class refuses
        // the installer.
        for (class_path, main) in [
            ("../evil.jar", "a.Main"),
            ("/etc/evil.jar", "a.Main"),
            ("libraries/../evil.jar", "a.Main"),
            ("minecraft_server.1.16.5.jar", "a.Main"),
            ("libraries/a.jar", "a Main"),
            ("libraries/a.jar", "-javaagent:x"),
            ("libraries/a.jar", ""),
        ] {
            let manifest = format!("Class-Path: {class_path}\nMain-Class: {main}\n");
            let jar = jar_of(&[("META-INF/MANIFEST.MF", &manifest)]);
            assert!(
                server_of(&forge_installer(path, &jar)).is_err(),
                "{class_path} {main}"
            );
        }
        assert!(server_of(&forge_installer(path, b"not a jar")).is_err());
    }

    #[test]
    fn forge_s_shim_is_replaced_by_the_bootstrap_it_starts() {
        let jar = jar_of(&[
            (
                "META-INF/MANIFEST.MF",
                "Class-Path: libraries/a/a/1/a-1.jar libraries/b/b/1/b-1.jar\nMain-Class: net.minecraftforge.bootstrap.shim.Main\n",
            ),
            (
                "bootstrap-shim.properties",
                "Arguments=--launchTarget forge_server\nJava-Version=25\nMain-Class=net.minecraftforge.bootstrap.ForgeBootstrap\n",
            ),
            (
                "bootstrap-shim.list",
                "00\tb:b:1\tb/b/1/b-1.jar\n00\tc:c:1\tc/c/1/c-1.jar\n",
            ),
        ]);
        let path = "net.minecraftforge:forge:26.3-66.1.0:shim";
        let arguments = server_of(&forge_installer(path, &jar)).unwrap();
        assert_eq!(
            arguments.unix,
            [
                "-cp",
                "libraries/a/a/1/a-1.jar:libraries/b/b/1/b-1.jar:libraries/c/c/1/c-1.jar",
                "net.minecraftforge.bootstrap.ForgeBootstrap",
                "--launchTarget",
                "forge_server",
            ]
        );
        let bad = jar_of(&[
            ("META-INF/MANIFEST.MF", "Main-Class: x.Main\n"),
            ("bootstrap-shim.properties", "Main-Class=a.B\n"),
            ("bootstrap-shim.list", "00\tc:c:1\t../../c-1.jar\n"),
        ]);
        assert!(server_of(&forge_installer(path, &bad)).is_err());
        let agent = jar_of(&[
            ("META-INF/MANIFEST.MF", "Main-Class: x.Main\n"),
            (
                "bootstrap-shim.properties",
                "Main-Class=a.B\nArguments=-javaagent:x.jar\n",
            ),
            ("bootstrap-shim.list", ""),
        ]);
        assert!(server_of(&forge_installer(path, &agent)).is_err());
    }

    /// Serves one meta service answer; anything else is offline.
    struct Meta(String, Value);

    impl Fetch for Meta {
        fn fetch<'a>(
            &'a self,
            url: &'a str,
            _etag: Option<&'a str>,
            _last_modified: Option<&'a str>,
            _max_bytes: usize,
        ) -> crate::catalog::source::FetchFuture<'a> {
            Box::pin(async move {
                if url != self.0 {
                    return Err(LauncherError::new(ErrorCode::NetworkError, "offline"));
                }
                Ok(crate::catalog::source::Fetched {
                    not_modified: false,
                    etag: None,
                    last_modified: None,
                    body: self.1.to_string().into_bytes(),
                })
            })
        }
    }

    #[tokio::test]
    async fn a_loader_server_comes_from_the_meta_services_server_profile() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let url = "https://meta.fabricmc.net/v2/versions/loader/1.21.1/0.17.2/server/json";
        let profile = serde_json::json!({
            "id": "fabric-loader-0.17.2-1.21.1",
            "inheritsFrom": "1.21.1",
            "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotServer",
            "arguments": {"game": []},
            "libraries": [{
                "name": "org.ow2.asm:asm:9.8",
                "url": "https://maven.fabricmc.net/",
                "sha1": "dc19ecb3f7889b7860697215cae99c0f9b6f6b4b",
                "size": 126_113
            }]
        });
        let meta = Meta(url.to_owned(), profile.clone());
        let resolver = Resolver {
            loaders: &meta,
            mojang: &meta,
            optifine: None,
            root: &root,
        };
        let fabric = LoaderChoice {
            kind: LoaderKind::Fabric,
            version: "0.17.2".into(),
        };
        let (manifest, sha1) = resolver.resolve_server(&fabric, "1.21.1").await.unwrap();
        assert_eq!(
            manifest.main_class,
            "net.fabricmc.loader.impl.launch.knot.KnotServer"
        );
        assert_eq!(manifest.source, url);
        assert_eq!(
            manifest.libraries[0].url,
            "https://maven.fabricmc.net/org/ow2/asm/asm/9.8/asm-9.8.jar"
        );
        assert_eq!(load(&root, &sha1), Some(manifest));

        // Another game version's profile, or a loader with an installer, is refused.
        assert!(resolver.resolve_server(&fabric, "1.20.1").await.is_err());
        let forge = LoaderChoice {
            kind: LoaderKind::Forge,
            version: "1.21.1-52.1.0".into(),
        };
        assert!(resolver.resolve_server(&forge, "1.21.1").await.is_err());
        let mut wrong = profile;
        wrong["inheritsFrom"] = "1.20.1".into();
        let meta = Meta(url.to_owned(), wrong);
        let resolver = Resolver {
            loaders: &meta,
            mojang: &meta,
            optifine: None,
            root: &root,
        };
        assert!(resolver.resolve_server(&fabric, "1.21.1").await.is_err());
    }

    #[tokio::test]
    async fn ornithe_profiles_name_mojangs_game_and_take_their_loader_from_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        for (kind, loader, main) in [
            (
                LoaderKind::Ornithe,
                "fabric-loader",
                "net.fabricmc.loader.impl.launch.knot.KnotClient",
            ),
            (
                LoaderKind::OrnitheQuilt,
                "quilt-loader",
                "org.quiltmc.loader.impl.launch.knot.KnotClient",
            ),
        ] {
            let url = format!(
                "https://meta.ornithemc.net/v3/versions/{loader}/b1.7.3/0.20.1/profile/json"
            );
            let profile = serde_json::json!({
                "id": "fabric-loader-0.20.1-b1.7.3-ornithe-gen2",
                "inheritsFrom": "b1.7.3-vanilla",
                "mainClass": main,
                "arguments": {"jvm": ["-Dfabric.gameVersion=b1.7.3"], "game": []},
                "libraries": [{
                    "name": "net.ornithemc:calamus-intermediary-gen2:b1.7.3",
                    "url": "https://maven.ornithemc.net/releases/",
                    "sha1": "7f93c8e2d58fed1eb4f02ec334807dc647853b9b",
                    "size": 10
                }]
            });
            let meta = Meta(url.clone(), profile.clone());
            let resolver = Resolver {
                loaders: &meta,
                mojang: &meta,
                optifine: None,
                root: &root,
            };
            let choice = LoaderChoice {
                kind,
                version: "0.20.1".into(),
            };
            let (manifest, _) = resolver.resolve(&choice, "b1.7.3").await.unwrap();
            assert_eq!(manifest.kind, kind);
            assert_eq!(manifest.main_class, main);
            assert_eq!(manifest.source, url);
            assert_eq!(manifest.game_version, "b1.7.3");
            assert_eq!(
                manifest.libraries[0].url,
                "https://maven.ornithemc.net/releases/net/ornithemc/calamus-intermediary-gen2/b1.7.3/calamus-intermediary-gen2-b1.7.3.jar"
            );
            // Only its own game's `-vanilla` is Mojang's; another game is refused.
            let mut other = profile;
            other["inheritsFrom"] = "b1.7.2-vanilla".into();
            let meta = Meta(url, other);
            let resolver = Resolver {
                loaders: &meta,
                mojang: &meta,
                optifine: None,
                root: &root,
            };
            assert!(resolver.resolve(&choice, "b1.7.3").await.is_err());
        }
    }

    #[tokio::test]
    async fn babric_keeps_its_one_jvm_option_and_its_reviewed_lwjgl() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let url =
            "https://meta.babric.glass-launcher.net/v2/versions/loader/b1.7.3/0.20.1/profile/json";
        let lwjgl = |sha1: &str| {
            serde_json::json!({
                "name": "org.lwjgl.lwjgl:lwjgl:2.9.4-babric.1",
                "url": "https://maven.glass-launcher.net/babric/",
                "downloads": {"artifact": {
                    "path": "org/lwjgl/lwjgl/lwjgl/2.9.4-babric.1/lwjgl-2.9.4-babric.1.jar",
                    "url": "https://maven.glass-launcher.net/babric/org/lwjgl/lwjgl/lwjgl/2.9.4-babric.1/lwjgl-2.9.4-babric.1.jar",
                    "size": 1077723,
                    "sha1": sha1
                }}
            })
        };
        let profile = serde_json::json!({
            "id": "fabric-loader-0.20.1-b1.7.3",
            "inheritsFrom": "b1.7.3",
            "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
            "arguments": {
                "game": ["${auth_player_name}", "${auth_session}", "--gameDir",
                    "${game_directory}", "--assetsDir", "${game_assets}"],
                "jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main ", "-cp",
                    "${classpath}", "-Djava.library.path=${natives_directory}"]
            },
            "libraries": [
                {
                    "name": "net.minecrell:terminalconsoleappender:1.2.0",
                    "url": "https://repo1.maven.org/maven2/",
                    "sha1": "7f93c8e2d58fed1eb4f02ec334807dc647853b9b",
                    "size": 10
                },
                lwjgl("3cf0e66ef512a7320eb25d34dd87b402f6c068e5"),
                {
                    "name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-babric.1",
                    "url": "https://maven.glass-launcher.net/babric/",
                    "natives": {"linux": "natives-linux", "windows": "natives-windows"},
                    "downloads": {"classifiers": {
                        "natives-linux": {
                            "url": "https://maven.glass-launcher.net/babric/org/lwjgl/lwjgl/lwjgl-platform/2.9.4-babric.1/lwjgl-platform-2.9.4-babric.1-natives-linux.jar",
                            "size": 599680,
                            "sha1": "d64be007d5446346187bf11d28845b83f6f6ceb9"
                        },
                        "natives-windows": {
                            "url": "https://maven.glass-launcher.net/babric/org/lwjgl/lwjgl/lwjgl-platform/2.9.4-babric.1/lwjgl-platform-2.9.4-babric.1-natives-windows.jar",
                            "size": 674816,
                            "sha1": "e4f0bfdb3d0c436c53cac5ac1fdf61ac5e7d8f45"
                        }
                    }}
                }
            ]
        });
        let resolve = |profile: Value| {
            let root = &root;
            async move {
                let meta = Meta(url.to_owned(), profile);
                let resolver = Resolver {
                    loaders: &meta,
                    mojang: &meta,
                    optifine: None,
                    root,
                };
                let choice = LoaderChoice {
                    kind: LoaderKind::Babric,
                    version: "0.20.1".into(),
                };
                resolver.resolve(&choice, "b1.7.3").await
            }
        };
        let (manifest, _) = resolve(profile.clone()).await.unwrap();
        assert_eq!(
            manifest.jvm_arguments,
            vec![Value::from(
                "-DFabricMcEmu= net.minecraft.client.main.Main "
            )]
        );
        assert!(manifest.game_arguments.is_empty());
        assert!(manifest.minecraft_arguments.is_none());
        // Each OS's native jar, with the hash its profile gives.
        let natives: Vec<_> = manifest
            .libraries
            .iter()
            .filter(|l| l.name.contains("lwjgl-platform"))
            .map(|l| l.sha1.as_ref().map(|s| s.as_str().to_owned()))
            .collect();
        assert_eq!(natives.len(), 2);
        assert!(natives.iter().all(Option::is_some));
        assert_eq!(
            manifest.libraries[0].url,
            "https://repo.maven.apache.org/maven2/net/minecrell/terminalconsoleappender/1.2.0/terminalconsoleappender-1.2.0.jar"
        );
        // Another JVM option, other game arguments or an LWJGL build nobody
        // reviewed are refused.
        let mut other = profile.clone();
        other["arguments"]["jvm"][0] = "-javaagent:x.jar".into();
        assert!(resolve(other).await.is_err());
        let mut other = profile.clone();
        other["arguments"]["jvm"][0] = "-DFabricMcEmu=evil.Main".into();
        assert!(resolve(other).await.is_err());
        let mut other = profile.clone();
        other["arguments"]["game"][1] = "--server".into();
        assert!(resolve(other).await.is_err());
        let mut other = profile;
        other["libraries"][1] = lwjgl("0000000000000000000000000000000000000000");
        assert!(resolve(other).await.is_err());
    }

    #[test]
    fn neoforge_1_20_1_accepts_short_47_1_versions() {
        let (url, path) = installer_location(LoaderKind::NeoForge, "1.20.1", "47.1.106").unwrap();
        assert_eq!(
            url,
            "https://maven.neoforged.net/releases/net/neoforged/forge/1.20.1-47.1.106/forge-1.20.1-47.1.106-installer.jar"
        );
        assert_eq!(
            path,
            "net/neoforged/forge/1.20.1-47.1.106/forge-1.20.1-47.1.106-installer.jar"
        );
        let wrong = installer_location(LoaderKind::NeoForge, "1.20.1", "21.1.0").unwrap_err();
        assert_eq!(wrong.code, ErrorCode::InvalidInput);
    }

    #[tokio::test]
    async fn forge_installer_resolves_maven_branch_suffix_when_unsuffixed_404s() {
        use std::collections::HashMap;

        struct MapFetch(HashMap<String, Vec<u8>>);
        impl Fetch for MapFetch {
            fn fetch<'a>(
                &'a self,
                url: &'a str,
                _etag: Option<&'a str>,
                _last_modified: Option<&'a str>,
                _max_bytes: usize,
            ) -> crate::catalog::source::FetchFuture<'a> {
                Box::pin(async move {
                    match self.0.get(url) {
                        Some(body) => Ok(crate::catalog::source::Fetched {
                            not_modified: false,
                            etag: None,
                            last_modified: None,
                            body: body.clone(),
                        }),
                        None => Err(LauncherError::new(
                            ErrorCode::UnsupportedVersionMetadata,
                            "A metadata file is larger than the launcher allows.",
                        )),
                    }
                })
            }
        }

        use std::io::Write as _;

        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let profile = serde_json::json!({
            "install": {
                "path": "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10",
                "filePath": "forge-1.7.10-10.13.4.1614-1.7.10-universal.jar",
                "minecraft": "1.7.10",
                "logo": "/big_logo.png",
            },
            "versionInfo": {
                "id": "1.7.10-Forge10.13.4.1614-1.7.10",
                "inheritsFrom": "1.7.10",
                "jar": "1.7.10",
                "mainClass": "net.minecraft.launchwrapper.Launch",
                "minecraftArguments": "--username ${auth_player_name} --tweakClass cpw.mods.fml.common.launcher.FMLTweaker",
                "libraries": [
                    {"name": "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10", "url": "https://maven.minecraftforge.net/"},
                    {"name": "net.minecraft:launchwrapper:1.12", "serverreq": true}
                ]
            }
        });
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("install_profile.json", options).unwrap();
        zip.write_all(profile.to_string().as_bytes()).unwrap();
        zip.start_file("forge-1.7.10-10.13.4.1614-1.7.10-universal.jar", options)
            .unwrap();
        zip.write_all(b"universal").unwrap();
        let installer = zip.finish().unwrap().into_inner();
        let installer_sha1 = sha1_hex(&installer);
        let lw_jar = b"launchwrapper".to_vec();
        let lw_sha1 = sha1_hex(&lw_jar);

        let mut files = HashMap::new();
        files.insert(
            "https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json"
                .to_owned(),
            br#"{"1.7.10":["1.7.10-10.13.4.1614-1.7.10"]}"#.to_vec(),
        );
        let suffixed_url = "https://maven.minecraftforge.net/net/minecraftforge/forge/1.7.10-10.13.4.1614-1.7.10/forge-1.7.10-10.13.4.1614-1.7.10-installer.jar";
        files.insert(format!("{suffixed_url}.sha1"), installer_sha1.into_bytes());
        files.insert(suffixed_url.to_owned(), installer);
        let lw_url = "https://libraries.minecraft.net/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar";
        files.insert(format!("{lw_url}.sha1"), lw_sha1.into_bytes());
        files.insert(lw_url.to_owned(), lw_jar);

        let fetch = MapFetch(files);
        let resolver = Resolver {
            loaders: &fetch,
            mojang: &fetch,
            optifine: None,
            root: &root,
        };
        let choice = LoaderChoice {
            kind: LoaderKind::Forge,
            version: "1.7.10-10.13.4.1614".into(),
        };
        let (manifest, _) = resolver.resolve(&choice, "1.7.10").await.unwrap();
        // Preserves the requested choice version so InstallLock matches on subsequent launches.
        assert_eq!(manifest.version, "1.7.10-10.13.4.1614");
        assert_eq!(
            manifest.installer.as_ref().unwrap().path,
            "net/minecraftforge/forge/1.7.10-10.13.4.1614-1.7.10/forge-1.7.10-10.13.4.1614-1.7.10-installer.jar"
        );
    }

    #[tokio::test]
    async fn forge_recommended_and_latest_aliases_resolve_to_concrete_builds() {
        use std::collections::HashMap;

        struct MapFetch(HashMap<String, Vec<u8>>);
        impl Fetch for MapFetch {
            fn fetch<'a>(
                &'a self,
                url: &'a str,
                _etag: Option<&'a str>,
                _last_modified: Option<&'a str>,
                _max_bytes: usize,
            ) -> crate::catalog::source::FetchFuture<'a> {
                Box::pin(async move {
                    match self.0.get(url) {
                        Some(body) => Ok(crate::catalog::source::Fetched {
                            not_modified: false,
                            etag: None,
                            last_modified: None,
                            body: body.clone(),
                        }),
                        None => Err(LauncherError::new(
                            ErrorCode::UnsupportedVersionMetadata,
                            "Missing mock metadata file.",
                        )),
                    }
                })
            }
        }

        let temp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
        let rec_zip = b"forge-1.4.7-rec".to_vec();
        let rec_sha1 = sha1_hex(&rec_zip);
        let lat_zip = b"forge-1.4.7-latest".to_vec();
        let lat_sha1 = sha1_hex(&lat_zip);

        let mut files = HashMap::new();
        files.insert(
            "https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json"
                .to_owned(),
            br#"{"1.4.7":["1.4.7-6.6.2.534","1.4.7-6.6.2.535"]}"#.to_vec(),
        );
        files.insert(
            "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json"
                .to_owned(),
            br#"{"promos":{"1.4.7-recommended":"6.6.2.534","1.4.7-latest":"6.6.2.535"}}"#.to_vec(),
        );
        let rec_url = "https://maven.minecraftforge.net/net/minecraftforge/forge/1.4.7-6.6.2.534/forge-1.4.7-6.6.2.534-universal.zip";
        files.insert(format!("{rec_url}.sha1"), rec_sha1.into_bytes());
        files.insert(rec_url.to_owned(), rec_zip);
        let lat_url = "https://maven.minecraftforge.net/net/minecraftforge/forge/1.4.7-6.6.2.535/forge-1.4.7-6.6.2.535-universal.zip";
        files.insert(format!("{lat_url}.sha1"), lat_sha1.into_bytes());
        files.insert(lat_url.to_owned(), lat_zip);

        let fetch = MapFetch(files);
        let resolver = Resolver {
            loaders: &fetch,
            mojang: &fetch,
            optifine: None,
            root: &root,
        };

        let rec = LoaderChoice {
            kind: LoaderKind::Forge,
            version: "1.4.7-recommended".into(),
        };
        let (manifest, _) = resolver.resolve(&rec, "1.4.7").await.unwrap();
        assert_eq!(manifest.version, "1.4.7-6.6.2.534");
        assert_eq!(manifest.jar_mods.len(), 1);
        assert_eq!(
            manifest.jar_mods[0].path,
            "net/minecraftforge/forge/1.4.7-6.6.2.534/forge-1.4.7-6.6.2.534-universal.zip"
        );

        let lat = LoaderChoice {
            kind: LoaderKind::Forge,
            version: "latest".into(),
        };
        let (manifest, _) = resolver.resolve(&lat, "1.4.7").await.unwrap();
        assert_eq!(manifest.version, "1.4.7-6.6.2.535");
    }
}
