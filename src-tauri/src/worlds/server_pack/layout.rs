//! Where the files of a loader's server go in a pack: the layout its
//! official installer leaves, so a hosting panel finds what it expects.
//!
//! ```text
//! no loader         server.jar
//! Fabric, Quilt     fabric-server-launch.jar (quilt-…), server.jar,
//!                   fabric-server-launcher.properties, libraries/
//! Forge, NeoForge   libraries/ with the installer's argument files,
//!   from 1.17       run.sh, run.bat, user_jvm_args.txt
//! Forge before 1.17 forge-<version>.jar, minecraft_server.<game>.jar,
//!                   libraries/
//! ```
//!
//! Every file comes from what the launcher downloaded and checked by its
//! hash; no installer runs. A launch jar is a manifest only: its main class
//! and its class path of files in `libraries/`.

use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};

use super::texts::{self, Start};
use crate::error::{LauncherError, LauncherResult};
use crate::loader::{LoaderChoice, LoaderKind};
use crate::worlds::install::LoaderFiles;

/// One file of a pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// Copied from this computer: a file the launcher checked by its hash.
    File(PathBuf),
    /// Written by the launcher.
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the pack's root, with `/`.
    pub path: String,
    pub body: Body,
    /// A start script.
    pub executable: bool,
}

impl Entry {
    pub fn file(path: impl Into<String>, from: PathBuf) -> Self {
        Self {
            path: path.into(),
            body: Body::File(from),
            executable: false,
        }
    }

    pub fn bytes(path: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            path: path.into(),
            body: Body::Bytes(bytes.into()),
            executable: false,
        }
    }

    pub fn script(path: impl Into<String>, text: String) -> Self {
        Self {
            path: path.into(),
            body: Body::Bytes(text.into_bytes()),
            executable: true,
        }
    }
}

/// The server's own files and how it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerFiles {
    pub entries: Vec<Entry>,
    pub start: Start,
    /// `run.sh` and `run.bat` beside the start scripts, as a Forge-style
    /// installer leaves them.
    pub run_scripts: Option<(String, String)>,
}

/// Mojang's server JAR in the pack.
pub const SERVER_JAR: &str = "server.jar";
/// Where the files of the Maven tree go.
const LIBRARIES: &str = "libraries";
/// The element of a Forge-style command that stands for Mojang's JAR.
const GAME_JAR: &str = "{MINECRAFT_JAR}";
/// Bound for a loader jar read for its launcher class.
const MAX_JAR_ENTRIES: usize = 20_000;

fn unexpected() -> LauncherError {
    LauncherError::internal("The mod loader’s server files aren’t laid out as expected.")
}

/// Whether a path may name a file in a pack: relative, `/`-separated, no
/// empty, `.` or `..` part, no `\`, `:` or control character.
pub fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path.starts_with('/')
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

/// The server files of `minecraft`, with `loader` and its files when it has
/// one. `server_jar` is Mojang's JAR on this computer.
pub fn server(
    minecraft: &str,
    server_jar: &Path,
    loader: Option<(&LoaderChoice, &LoaderFiles)>,
) -> LauncherResult<ServerFiles> {
    let Some((choice, files)) = loader else {
        return Ok(ServerFiles {
            entries: vec![Entry::file(SERVER_JAR, server_jar.to_path_buf())],
            start: Start::Jar(SERVER_JAR.to_owned()),
            run_scripts: None,
        });
    };
    let mut entries: Vec<Entry> = Vec::with_capacity(files.files.len() + 4);
    for (rest, full, _) in &files.files {
        let path = format!("{LIBRARIES}/{rest}");
        if !texts::script_name(&path) {
            return Err(unexpected());
        }
        entries.push(Entry::file(path, full.clone()));
    }
    match choice.kind {
        LoaderKind::Fabric | LoaderKind::Quilt => {
            fabric_style(choice.kind, server_jar, files, entries)
        }
        LoaderKind::Forge | LoaderKind::NeoForge => {
            forge_style(minecraft, choice, server_jar, files, entries)
        }
        _ => Err(LauncherError::invalid_input(
            "A server pack needs Fabric, Quilt, Forge or NeoForge.",
        )),
    }
}

/// Fabric and Quilt: the loader's server launcher, which reads Mojang's JAR's
/// name from a file beside it, then starts the loader's main class.
fn fabric_style(
    kind: LoaderKind,
    server_jar: &Path,
    files: &LoaderFiles,
    mut entries: Vec<Entry>,
) -> LauncherResult<ServerFiles> {
    let (prefix, launchers): (&str, &[&str]) = match kind {
        LoaderKind::Quilt => (
            "quilt",
            &["org.quiltmc.loader.impl.launch.server.QuiltServerLauncher"],
        ),
        _ => (
            "fabric",
            &[
                "net.fabricmc.loader.impl.launch.server.FabricServerLauncher",
                "net.fabricmc.loader.launch.server.FabricServerLauncher",
            ],
        ),
    };
    let launcher = launchers
        .iter()
        .find(|class| {
            files
                .files
                .iter()
                .any(|(_, full, _)| holds_class(full, class))
        })
        .ok_or_else(unexpected)?;
    let classpath: Vec<String> = files
        .files
        .iter()
        .map(|(rest, _, _)| format!("{LIBRARIES}/{rest}"))
        .collect();
    let main_class = &files.manifest.main_class;
    let jar_name = format!("{prefix}-server-launch.jar");
    let properties = format!("launch.mainClass={main_class}\n");
    entries.push(Entry::bytes(
        jar_name.clone(),
        launch_jar(
            launcher,
            &classpath,
            &[(
                &format!("{prefix}-server-launch.properties"),
                properties.as_bytes(),
            )],
        )?,
    ));
    entries.push(Entry::file(SERVER_JAR, server_jar.to_path_buf()));
    entries.push(Entry::bytes(
        format!("{prefix}-server-launcher.properties"),
        format!("serverJar={SERVER_JAR}\n"),
    ));
    Ok(ServerFiles {
        entries,
        start: Start::Jar(jar_name),
        run_scripts: None,
    })
}

/// Whether a jar holds a class, by its entry.
fn holds_class(jar: &Path, class: &str) -> bool {
    let Ok(file) = std::fs::File::open(jar) else {
        return false;
    };
    let Ok(mut zip) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return false;
    };
    zip.len() <= MAX_JAR_ENTRIES
        && zip
            .by_name(&format!("{}.class", class.replace('.', "/")))
            .is_ok()
}

/// The folder of a Forge-style loader's own files, where its installer puts
/// the argument files: NeoForge for 1.20.1 kept Forge's artifact name.
fn loader_folder(choice: &LoaderChoice) -> String {
    let v = &choice.version;
    match choice.kind {
        LoaderKind::NeoForge if v.starts_with("1.20.1-") => format!("net/neoforged/forge/{v}"),
        LoaderKind::NeoForge => format!("net/neoforged/neoforge/{v}"),
        _ => format!("net/minecraftforge/forge/{v}"),
    }
}

/// Forge and NeoForge: a plain class path and main class becomes a launch
/// jar in the root (Forge before 1.17, the way its installer leaves its
/// universal jar); anything else goes in the installer's argument files.
fn forge_style(
    minecraft: &str,
    choice: &LoaderChoice,
    server_jar: &Path,
    files: &LoaderFiles,
    mut entries: Vec<Entry>,
) -> LauncherResult<ServerFiles> {
    let arguments = files
        .manifest
        .server_arguments
        .as_ref()
        .ok_or_else(unexpected)?;
    let game_jar = format!("minecraft_server.{minecraft}.jar");
    if !texts::script_name(&game_jar) {
        return Err(unexpected());
    }
    let mut needs_game = false;
    let mut place = |token: &str| -> String {
        token
            .split([':', ';'])
            .any(|e| e == GAME_JAR)
            .then(|| needs_game = true);
        token.replace(GAME_JAR, &game_jar)
    };
    let unix: Vec<String> = arguments.unix.iter().map(|t| place(t)).collect();
    let windows: Vec<String> = arguments.windows.iter().map(|t| place(t)).collect();
    if needs_game {
        entries.push(Entry::file(game_jar.clone(), server_jar.to_path_buf()));
    }
    let prefix = match choice.kind {
        LoaderKind::NeoForge => "neoforge",
        _ => "forge",
    };
    if let [flag, classpath, main] = unix.as_slice()
        && (flag == "-cp" || flag == "-classpath")
    {
        let elements: Vec<String> = classpath.split(':').map(str::to_owned).collect();
        if !elements.iter().all(|e| texts::script_name(e)) {
            return Err(unexpected());
        }
        let jar_name = format!("{prefix}-{}.jar", choice.version);
        if !texts::script_name(&jar_name) {
            return Err(unexpected());
        }
        entries.push(Entry::bytes(
            jar_name.clone(),
            launch_jar(main, &elements, &[])?,
        ));
        return Ok(ServerFiles {
            entries,
            start: Start::Jar(jar_name),
            run_scripts: None,
        });
    }
    let folder = format!("{LIBRARIES}/{}", loader_folder(choice));
    let (unix_path, windows_path) = (
        format!("{folder}/unix_args.txt"),
        format!("{folder}/win_args.txt"),
    );
    if !texts::script_name(&unix_path) {
        return Err(unexpected());
    }
    entries.retain(|e| e.path != unix_path && e.path != windows_path);
    entries.push(Entry::bytes(unix_path.clone(), unix.join("\n") + "\n"));
    entries.push(Entry::bytes(
        windows_path.clone(),
        (windows.join("\r\n") + "\r\n").into_bytes(),
    ));
    let run = texts::run_scripts(&unix_path, &windows_path)?;
    Ok(ServerFiles {
        entries,
        start: Start::ArgFiles {
            unix: unix_path,
            windows: windows_path,
        },
        run_scripts: Some(run),
    })
}

/// Bytes a manifest line holds at most, its line end aside.
const MANIFEST_LINE: usize = 72;

/// A manifest attribute, continued on lines that start with a space.
fn manifest_attribute(out: &mut String, name: &str, value: &str) {
    let line = format!("{name}: {value}");
    let bytes = line.as_bytes();
    let mut start = 0;
    let mut first = true;
    while start < bytes.len() {
        let room = if first {
            MANIFEST_LINE
        } else {
            MANIFEST_LINE - 1
        };
        let end = (start + room).min(bytes.len());
        if !first {
            out.push(' ');
        }
        // The text is ASCII: any byte is a boundary.
        out.push_str(&line[start..end]);
        out.push_str("\r\n");
        start = end;
        first = false;
    }
}

/// A class-path element as a manifest names it: a relative URL.
fn url_path(element: &str) -> String {
    let mut out = String::with_capacity(element.len());
    for b in element.bytes() {
        if b.is_ascii_alphanumeric() || b"/._-".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A jar of a manifest only, which starts `main_class` with `classpath`
/// (relative to the jar), and `extra` files.
pub fn launch_jar(
    main_class: &str,
    classpath: &[String],
    extra: &[(&str, &[u8])],
) -> LauncherResult<Vec<u8>> {
    let fine_class = !main_class.is_empty()
        && main_class.len() <= 256
        && main_class
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._$".contains(&b));
    if !fine_class || !classpath.iter().all(|e| texts::script_name(e)) {
        return Err(unexpected());
    }
    let mut manifest = String::new();
    manifest_attribute(&mut manifest, "Manifest-Version", "1.0");
    manifest_attribute(&mut manifest, "Main-Class", main_class);
    let urls: Vec<String> = classpath.iter().map(|e| url_path(e)).collect();
    manifest_attribute(&mut manifest, "Class-Path", &urls.join(" "));
    manifest.push_str("\r\n");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    let zipped = |_: zip::result::ZipError| unexpected();
    zip.add_directory("META-INF/", options).map_err(zipped)?;
    zip.start_file("META-INF/MANIFEST.MF", options)
        .map_err(zipped)?;
    zip.write_all(manifest.as_bytes())
        .map_err(|_| unexpected())?;
    for (name, bytes) in extra {
        zip.start_file(*name, options).map_err(zipped)?;
        zip.write_all(bytes).map_err(|_| unexpected())?;
    }
    Ok(zip.finish().map_err(zipped)?.into_inner())
}

/// The main attributes of a launch jar's manifest, for tests.
#[cfg(test)]
pub fn read_manifest(jar: &[u8]) -> Vec<(String, String)> {
    use std::io::Read as _;
    let mut zip = zip::ZipArchive::new(Cursor::new(jar)).unwrap();
    let mut text = String::new();
    zip.by_name("META-INF/MANIFEST.MF")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let mut lines: Vec<String> = Vec::new();
    for line in text.split("\r\n") {
        if line.is_empty() {
            break;
        }
        match (line.strip_prefix(' '), lines.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(line.to_owned()),
        }
    }
    lines
        .iter()
        .filter_map(|l| l.split_once(": "))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}
