//! The mod sandbox: the game sees its own installation, its Java, the shared
//! game files and the system, and nothing else of the computer: not the home folder,
//! other installations, the launcher's data or the secret store.
//!
//! - Linux: Landlock (`game-sandbox`), taken by the game's process before `exec`. Files
//!   from 5.13, TCP for "No network" from 6.7.
//! - macOS: a `sandbox-exec` profile.
//! - Windows: the game runs as a hidden account of the player's own, which cannot open the
//!   player's files (`game-sandbox`'s `windows`). An administrator makes the accounts once,
//!   when the first game needs them; "No network" is Windows' firewall closed for one of
//!   them.
//! - Phones: no sandbox; the long tokens stay out of the game's process.
//!
//! Off by default: only the player turns it on, with the installation's
//! switch, and off again there or with the crash helper's button; never the launcher, a
//! pack or a server. A world the launcher hosts has its own switch, off too. Its
//! exceptions (sound, the graphics card, the player's own world on this computer) are
//! built in here: data from the server may only narrow them. Where the system cannot
//! close the game in, the game starts as before and the console says so in fixed words.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// An installation's sandbox: off, and with the network once on, unless the player chose
/// otherwise; only those choices are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// The player turned the sandbox on. (A record of the days it was on by default
    /// says `off`, which is read as nothing: such an installation is off too.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    /// "No network": TCP closed, for single-player. Applies only in the sandbox.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub offline: bool,
}

impl Record {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What this computer's sandbox closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// Files and the network.
    Full,
    /// Files only: "No network" cannot be had.
    Files,
    /// Nothing: the game starts as before.
    None,
}

/// What the interface shows of an installation's sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub on: bool,
    pub offline: bool,
    pub support: Support,
}

/// Whether installations have the switch at all: computers only.
pub const OFFERED: bool = !crate::smooth::PHONE;

/// The view of `record`; `None` where there is no sandbox to switch (a phone).
pub fn view(record: Record) -> Option<View> {
    OFFERED.then(|| View {
        on: record.on,
        offline: record.offline,
        support: support(),
    })
}

/// What this computer can close, asked once.
pub fn support() -> Support {
    #[cfg(windows)]
    if imp::failed() {
        return Support::None;
    }
    static SUPPORT: std::sync::OnceLock<Support> = std::sync::OnceLock::new();
    *SUPPORT.get_or_init(probe_support)
}

#[cfg(target_os = "linux")]
fn probe_support() -> Support {
    match game_sandbox::landlock::abi() {
        Some(abi) if abi >= 4 => Support::Full,
        Some(_) => Support::Files,
        None => Support::None,
    }
}

#[cfg(target_os = "macos")]
fn probe_support() -> Support {
    if Path::new(SANDBOX_EXEC).is_file() {
        Support::Full
    } else {
        Support::None
    }
}

/// Windows: the accounts are made at the first game that needs them; "No network" holds
/// while Windows' firewall is on.
#[cfg(windows)]
fn probe_support() -> Support {
    Support::Full
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn probe_support() -> Support {
    Support::None
}

#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Where the launcher keeps what games share: the data folder, and inside it the folders
/// a game may read (libraries, assets, client jars, agents, Java runtimes).
#[derive(Debug, Clone, Default)]
pub struct Roots {
    pub data: PathBuf,
    pub shared: Vec<PathBuf>,
}

impl Roots {
    pub fn of(root: &crate::storage::paths::DataRoot) -> Self {
        Self {
            data: root.path().to_path_buf(),
            shared: vec![root.path().join("shared"), root.runtimes_dir()],
        }
    }
}

/// The folders one game may use.
#[derive(Debug, Clone, Default)]
pub struct Folders {
    /// Read and write: the installation's game folder, this run's folder.
    pub own: Vec<PathBuf>,
    /// Read only: Java, libraries, assets, the launcher's mods and agents; folders, or a
    /// single file of the data folder an argument names (the trust store).
    pub shared: Vec<PathBuf>,
    /// The game's own folder, the only one a folder from the game may open in.
    pub game_dir: PathBuf,
    /// This run's folder: the links the game asks for wait there.
    pub run_dir: PathBuf,
    /// The launcher's data folder, closed to the game but for the above.
    pub data: PathBuf,
    /// The game's Java itself, also when a wrapper starts it: on macOS only it
    /// and its home may be started from the sandbox.
    pub java: PathBuf,
    /// A hosted world's server: on Windows it runs as the servers' own account, never
    /// as a game's.
    pub server: bool,
}

/// The shared stores a game may read whole, by name: public game files and the
/// launcher's own agents (Forge's loaders walk the libraries from their own jar to the
/// server's they built). Other stores, such as friends' or import data, stay closed.
const WHOLE_STORES: &[&str] = &[
    "maven",
    "libraries",
    "assets",
    "clients",
    "game-files",
    "log-configs",
    "mappings",
    "modloader",
    "liteloader",
    "compat-mesa",
    "launcher",
    "fenekskins",
];

/// What of a shared root `path` (inside one of `roots`) opens: a whole store of
/// [`WHOLE_STORES`] or a runtime, a server's own folder, or nothing.
fn shared_place(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    use std::ffi::OsStr;
    let root = roots.iter().find(|r| path.starts_with(r))?;
    let mut parts = path.strip_prefix(root).ok()?.components();
    let store = parts.next()?.as_os_str();
    // The runtimes' root: one runtime whole.
    if root.file_name() != Some(OsStr::new("shared")) {
        return Some(root.join(store));
    }
    if WHOLE_STORES.iter().any(|s| store == OsStr::new(s)) {
        return Some(root.join(store));
    }
    // A world's server JAR: its own folder.
    if store == OsStr::new("servers") {
        let folder = parts.next()?.as_os_str();
        parts.next()?;
        return Some(root.join(store).join(folder));
    }
    None
}

fn real(path: &Path) -> PathBuf {
    let found = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // Windows gives `\\?\C:\…`: the plain form, so that it compares with paths made
    // without it.
    if cfg!(windows)
        && let Some(rest) = found.to_str().and_then(|t| t.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return PathBuf::from(rest);
    }
    found
}

impl Folders {
    /// The folders of a game in `game_dir` with this run's folder `run_dir`, its Java
    /// `java` and the files its arguments (JVM and game) name.
    ///
    /// Only the launcher's own places count: a link in the game's folder is never
    /// followed (the game or a mod could have made it, to reach the player's files), and
    /// an argument's file counts only inside the data folder: a whole folder of the
    /// shared roots, or that one file elsewhere in it, never another installation's.
    pub fn for_game(
        game_dir: &Path,
        run_dir: &Path,
        java: &Path,
        args: &[String],
        roots: &Roots,
    ) -> Self {
        let own = vec![game_dir.to_path_buf(), run_dir.to_path_buf()];
        let data = real(&roots.data);
        let shared_roots: Vec<PathBuf> = roots.shared.iter().map(|p| real(p)).collect();
        let (game, run) = (real(game_dir), real(run_dir));
        let mut shared = Vec::new();
        let mut add = |path: PathBuf| {
            if !shared.contains(&path) {
                shared.push(path);
            }
        };
        // Java's home, the folder above `bin`: the launcher's runtime or the player's own
        // Java, unless it holds the game's or the player's own folders. A `java` that is
        // a link (`~/.local/bin/java`, an alternatives entry) also opens the home of the
        // Java it leads to.
        for java in [java.to_path_buf(), real(java)] {
            if let Some(home) = java.parent().and_then(Path::parent).map(real)
                && !holds_own(&home, &[&data, &game, &run])
                && home.parent().is_some_and(|p| p.parent().is_some())
            {
                add(home);
            }
        }
        for arg in args {
            for path in arg_paths(arg).into_iter().map(|p| real(&p)) {
                if path.starts_with(&game) || path.starts_with(&run) {
                    continue;
                }
                if let Some(place) = shared_place(&path, &shared_roots) {
                    add(place);
                } else if path.parent() == Some(data.as_path())
                    && path.file_name() == Some(std::ffi::OsStr::new(crate::launch::trust::FILE))
                    && path.is_file()
                {
                    // The launcher's own store of trusted certificates.
                    add(path);
                }
            }
        }
        Self {
            own,
            shared,
            game_dir: game_dir.to_path_buf(),
            run_dir: run_dir.to_path_buf(),
            data: roots.data.clone(),
            java: java.to_path_buf(),
            server: false,
        }
    }
}

/// Where a JVM's own library lies in a Java home, on macOS and Linux, Java 8 and later.
#[cfg_attr(not(any(all(test, unix), target_os = "macos")), allow(dead_code))]
const JVM_LIBRARIES: &[&str] = &[
    "lib/server/libjvm.dylib",
    "jre/lib/server/libjvm.dylib",
    "lib/server/libjvm.so",
    "lib/amd64/server/libjvm.so",
    "jre/lib/amd64/server/libjvm.so",
];

/// System folders never opened whole, even when a Java home seems to be one of them.
#[cfg_attr(not(any(all(test, unix), target_os = "macos")), allow(dead_code))]
const SYSTEM_ROOTS: &[&str] = &[
    "/",
    "/bin",
    "/sbin",
    "/usr",
    "/usr/bin",
    "/usr/local",
    "/usr/local/bin",
    "/opt",
    "/opt/homebrew",
    "/opt/local",
    "/private",
    "/System",
    "/Library",
    "/Applications",
];

/// The Java home whose programs a game in the sandbox may start (macOS): the folder above
/// the real Java's `bin`, only when it holds a JVM, is no system folder and holds none of
/// the game's or the player's own folders. So a wrapper such as `/usr/bin/env`, or a Java
/// linked into `/usr/local/bin`, never opens all of `/usr`.
#[cfg_attr(not(any(all(test, unix), target_os = "macos")), allow(dead_code))]
fn java_home_to_run(java: &Path, own: &[PathBuf]) -> Option<PathBuf> {
    let java = real(java);
    let home = real(
        java.parent()
            .filter(|bin| bin.file_name().is_some_and(|n| n == "bin"))?
            .parent()?,
    );
    let home = home.as_path();
    if SYSTEM_ROOTS.iter().any(|r| home == Path::new(r)) || home.parent().is_none() {
        return None;
    }
    let own: Vec<PathBuf> = own.iter().map(|p| real(p)).collect();
    if holds_own(home, &own.iter().collect::<Vec<_>>()) {
        return None;
    }
    JVM_LIBRARIES
        .iter()
        .any(|lib| home.join(lib).is_file())
        .then(|| home.to_path_buf())
}

/// Whether `folder` holds one of `own` or the player's home folder.
fn holds_own(folder: &Path, own: &[&PathBuf]) -> bool {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(|h| real(Path::new(&h)));
    own.iter().any(|o| o.starts_with(folder)) || home.is_some_and(|h| h.starts_with(folder))
}

/// The absolute paths an argument names: a class path, a `-D…=path`, an agent jar.
fn arg_paths(arg: &str) -> Vec<PathBuf> {
    let value = arg
        .strip_prefix("-javaagent:")
        .map(|v| v.split('=').next().unwrap_or(v))
        .or_else(|| arg.split_once('=').map(|(_, v)| v))
        .unwrap_or(arg);
    let separator = if cfg!(windows) { ';' } else { ':' };
    value
        .split(separator)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.exists())
        .collect()
}

/// The sandbox of one game, made before its start.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub record: Record,
    pub folders: Folders,
    /// The installation has a friend's file still being checked: the game
    /// starts only closed in with the network closed too (`mods::held`).
    pub held: bool,
}

/// What happened to one game's start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The player turned it off for this installation.
    Off,
    /// The game is closed in; `offline` when its TCP is closed too.
    Closed { offline: bool },
    /// Linux: the game's files are closed, but this system keeps it from its own `/run`
    /// and `/tmp`, so sockets with a path there (the session bus) stay reachable.
    FilesOnly { offline: bool },
    /// The system cannot: the game starts as before.
    Unavailable,
    /// Windows: a game of another installation runs in the sandbox now, as the same
    /// account; this one does not start.
    Busy,
    /// A step before the start that the game's own files can break failed (a shared
    /// file not copied, the folders not closed in): the game does not start, never
    /// without the sandbox the player chose.
    Refused,
}

impl Applied {
    /// Whether the game's files are closed.
    pub fn closed(&self) -> bool {
        matches!(self, Self::Closed { .. } | Self::FilesOnly { .. })
    }

    /// Whether the child may be the walls' stand-in (Linux), the game's Java
    /// then the first process below it.
    pub fn stands_in(&self) -> bool {
        cfg!(target_os = "linux") && self.closed()
    }

    /// Closed in with "No network".
    pub fn offline(&self) -> bool {
        matches!(
            self,
            Self::Closed { offline: true } | Self::FilesOnly { offline: true }
        )
    }

    /// The console's fixed words.
    pub fn words(&self) -> &'static str {
        match self {
            Self::Off => "Sandbox: off for this installation",
            Self::Closed { offline: true } => "Sandbox: on, without network",
            Self::Closed { offline: false } => "Sandbox: on",
            Self::FilesOnly { .. } => {
                "Sandbox: on for files only; this system keeps the game's sockets open"
            }
            Self::Unavailable => "Sandbox: this system cannot have it; the game starts without",
            Self::Busy => "Sandbox: another installation's game runs in it; close that one first",
            Self::Refused => {
                "Sandbox: this installation's files could not be prepared; the game does not start"
            }
        }
    }
}

/// Folders of a game folder where the launcher may put a file under several names (hard
/// links): the mod store's (`mods::depot`), a copied installation's (`duplicate`), the
/// old games' assets (`launch::legacy`); and each world's `datapacks`. A game must not
/// write such a file: the other names are other installations' and the store's.
pub const LINKED_FOLDERS: &[&str] = &["mods", "resourcepacks", "shaderpacks", "resources"];
/// At most this many files of a place are looked at, this deep.
/// Smaller in tests, which fill a place past each bound.
const MAX_LINKED_FILES: usize = if cfg!(test) { 1_000 } else { 100_000 };
const MAX_LINKED_DEPTH: usize = 24;
/// At most this many entries, files and folders, are read: a game's empty folders cost
/// a walk as much as its files.
const MAX_LINKED_ENTRIES: usize = if cfg!(test) { 3_000 } else { 300_000 };

/// Whether the launcher may give a game folder a hard link to a file another
/// installation or the store has. On Windows the start denies the game writes to such a
/// file ([`LINKED_FOLDERS`]); elsewhere the sandbox's rules are by path, so files are
/// copied instead (APFS clones them; Linux's `copy_file_range` shares the blocks where
/// the disk can).
pub const LINKS_SHARED: bool = cfg!(windows) || !OFFERED;

/// The files of `place`'s [`LINKED_FOLDERS`] and its worlds' `datapacks`; links to
/// folders are not followed, a linked root or a linked folder on its way included.
/// `None` when the place holds more than can be looked at (more files than
/// [`MAX_LINKED_FILES`], more entries than [`MAX_LINKED_ENTRIES`], or folders deeper
/// than [`MAX_LINKED_DEPTH`]): a game could
/// otherwise pad its worlds until a shared file is never reached, so the caller treats
/// that as a check that failed.
pub fn linked_files(place: &Path) -> Option<Vec<PathBuf>> {
    let (found, whole) = walk_linked(place);
    whole.then_some(found)
}

/// [`linked_files`] as far as it got, and whether that was the whole place. The
/// launcher's own folders come first, the worlds' last, breadth first.
fn walk_linked(place: &Path) -> (Vec<PathBuf>, bool) {
    let mut roots: Vec<PathBuf> = LINKED_FOLDERS.iter().map(PathBuf::from).collect();
    if plain_way(place, Path::new("saves/x"))
        && let Ok(worlds) = std::fs::read_dir(place.join("saves"))
    {
        roots.extend(
            worlds
                .flatten()
                .map(|w| Path::new("saves").join(w.file_name()).join("datapacks")),
        );
    }
    let mut found = Vec::new();
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = roots
        .into_iter()
        .filter(|r| plain_way(place, &r.join("x")))
        .map(|r| (place.join(r), 0))
        .collect();
    let mut seen = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_LINKED_ENTRIES {
                return (found, false);
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_file() {
                if found.len() >= MAX_LINKED_FILES {
                    return (found, false);
                }
                found.push(entry.path());
            } else if kind.is_dir() {
                if depth >= MAX_LINKED_DEPTH {
                    return (found, false);
                }
                queue.push_back((entry.path(), depth + 1));
            }
        }
    }
    (found, true)
}

/// Gives each file of `places` that has another name (a hard link) a copy of its own,
/// so the game writes no other installation's file. False when one could not be made,
/// or a place holds more than can be looked at ([`linked_files`]).
#[cfg(unix)]
fn unshare(places: &[PathBuf]) -> bool {
    use std::os::unix::fs::MetadataExt;
    for place in places {
        let Some(files) = linked_files(place) else {
            return false;
        };
        for file in files {
            let shared =
                std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && m.nlink() > 1);
            if !shared {
                continue;
            }
            // Of fixed length: a name the game chose never makes the copy's too long.
            let mut temp_name = std::ffi::OsString::from(".unshared-");
            temp_name.push(uuid::Uuid::new_v4().simple().to_string());
            let temp = file.with_file_name(temp_name);
            if std::fs::copy(&file, &temp).is_err() || std::fs::rename(&temp, &file).is_err() {
                let _ = std::fs::remove_file(&temp);
                return false;
            }
        }
    }
    true
}

/// Closes `command` in. `record` is the installation's choice.
/// The steps of the last [`apply`] that failed, in fixed words and in order.
static FAILURE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// At most this many steps are kept.
const MAX_FAILURE_STEPS: usize = 4;

/// Why the sandbox could not close a game in, on the launcher's standard error in fixed
/// words (the Game test machine reads it) and for the console ([`failure`]).
#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
fn why(words: impl Into<String>) {
    let words = words.into();
    eprintln!("sandbox: {words}");
    let mut steps = FAILURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if steps.len() < MAX_FAILURE_STEPS && !steps.contains(&words) {
        steps.push(words);
    }
}

/// What failed during the last [`apply`], in fixed words, for the console; none when
/// nothing did. A start that closed the game in after a step failed (an account made
/// again) has some too.
pub fn failure() -> Option<String> {
    let steps = FAILURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    (!steps.is_empty()).then(|| steps.join("; "))
}

/// The start whose command [`apply`] closed in on this thread did not come to be: what it
/// keeps from other installations' games goes at once.
pub fn start_failed() {
    #[cfg(windows)]
    imp::start_failed();
}

pub fn apply(
    command: std::process::Command,
    record: Record,
    folders: &Folders,
) -> (std::process::Command, Applied) {
    FAILURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    if !record.on || !OFFERED {
        return (command, Applied::Off);
    }
    // The game's own files can make this fail: never a start without the sandbox then.
    #[cfg(unix)]
    if !unshare(&folders.own) {
        why("a shared file could not be copied");
        return (command, Applied::Refused);
    }
    #[cfg_attr(not(unix), allow(unused_mut))]
    let (mut command, applied) = imp::apply(command, record.offline, folders);
    // A browser or file manager started from the sandbox would be closed in with it (or,
    // on macOS, out of it): the game's links and folders go to the launcher instead.
    #[cfg(unix)]
    if applied.closed()
        && let Ok(bin) = links::shim(&folders.run_dir)
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut joined = bin.into_os_string();
        joined.push(":");
        joined.push(path);
        command.env("PATH", joined);
        command.env(links::DIR_VARIABLE, links::requests_dir(&folders.run_dir));
    }
    (command, applied)
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use game_sandbox::{Access, Rules};

    /// The system: programs and libraries, settings, fonts, the graphics card and sound.
    const SYSTEM_READ: &[&str] = &[
        "/usr",
        "/lib",
        "/lib32",
        "/lib64",
        "/bin",
        "/sbin",
        "/etc",
        "/opt",
        "/nix/store",
        "/gnu/store",
        "/snap",
        "/var/lib/flatpak",
        "/app",
        "/run/flatpak",
        "/var/cache/fontconfig",
        "/proc",
        "/sys",
        // systemd-resolved's resolv.conf, which /etc/resolv.conf often links to (other
        // resolvers' files: `walls::resolv_conf`).
        "/run/systemd/resolve",
        // The device database: graphics cards for Mesa and Vulkan, gamepads.
        "/run/udev",
        // A Flatpak's view of the system's and the player's fonts.
        "/run/host/fonts",
        "/run/host/user-fonts",
        // D-Bus' machine id where /etc has none (OpenRC, runit).
        "/var/lib/dbus/machine-id",
    ];

    /// Under the home folder, read only: sound's cookie and settings, the player's fonts.
    const HOME_READ: &[&str] = &[
        ".config/pulse",
        ".asoundrc",
        ".fonts",
        ".local/share/fonts",
        ".cache/fontconfig",
        ".Xauthority",
        ".icons",
    ];

    /// `tmp` is the folder that becomes the game's `/tmp`. Landlock binds a rule to the
    /// folder it was opened at, and the walk up from a file under a mount ends at the
    /// mount's own root: neither the real `/tmp` nor the run's folder that holds `tmp`
    /// reaches a file in the game's `/tmp`, so `tmp` takes a rule of its own.
    /// `shm`, the same for the game's `/dev/shm`.
    pub(super) fn rules(
        offline: bool,
        folders: &Folders,
        tmp: Option<&Path>,
        shm: Option<&Path>,
    ) -> Rules {
        let mut paths: Vec<(PathBuf, Access)> = SYSTEM_READ
            .iter()
            .map(|p| (PathBuf::from(p), Access::ReadExec))
            .collect();
        paths.extend(game_sandbox::walls::resolv_conf().map(|p| (p, Access::Read)));
        paths.push(("/dev".into(), Access::Device));
        // Shared memory (`shm_open` makes and removes files there): the game's own folder
        // inside the walls, the system's where they cannot be made.
        paths.push(("/dev/shm".into(), Access::ReadWrite));
        paths.extend(shm.map(|s| (s.to_path_buf(), Access::ReadWrite)));
        // The Java attach socket, hsperfdata and X11's socket folder: the game's own
        // /tmp, and the real one where the walls cannot be made.
        paths.push(("/tmp".into(), Access::ReadWrite));
        paths.extend(tmp.map(|t| (t.to_path_buf(), Access::ReadWrite)));
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            paths.extend(HOME_READ.iter().map(|p| (home.join(p), Access::Read)));
        }
        if let Some(auth) = std::env::var_os("XAUTHORITY") {
            paths.push((PathBuf::from(auth), Access::Read));
        }
        paths.extend(folders.shared.iter().map(|p| (p.clone(), Access::ReadExec)));
        paths.extend(folders.own.iter().map(|p| (p.clone(), Access::ReadWrite)));
        Rules {
            paths,
            network: !offline,
        }
    }

    /// Removes the game's last /tmp, also when the game took the rights to its own
    /// folders there away; links in it are removed, never followed.
    pub(super) fn clear_tmp(tmp: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::symlink_metadata(tmp) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
            // A file or a link the game left in its place.
            Ok(meta) if !meta.is_dir() => return std::fs::remove_file(tmp).is_ok(),
            _ => {}
        }
        if std::fs::remove_dir_all(tmp).is_ok() {
            return true;
        }
        use rustix::fs::{Mode, OFlags};
        use std::os::fd::{AsRawFd, OwnedFd};
        use std::sync::Arc;
        // Each folder is opened from the one above it, held, without following a link:
        // a folder the game swaps for a link while this runs fails to open and is passed
        // by, so the walk never leaves `tmp` and no rights outside it change. A folder
        // without rights cannot be read open, so it is opened as a path handle, its
        // rights changed through that, and only then read through the same handle.
        const HELD: OFlags = OFlags::PATH
            .union(OFlags::DIRECTORY)
            .union(OFlags::NOFOLLOW)
            .union(OFlags::CLOEXEC);
        let Ok(root) = rustix::fs::open(tmp, HELD, Mode::empty()) else {
            return false;
        };
        let mut stack: Vec<(Option<Arc<OwnedFd>>, std::ffi::OsString)> =
            vec![(None, std::ffi::OsString::new())];
        let mut root = Some(root);
        let mut seen = 0;
        while let Some((parent, name)) = stack.pop() {
            seen += 1;
            if seen > 100_000 {
                return false;
            }
            let opened = match parent {
                None => match root.take() {
                    Some(root) => root,
                    None => continue,
                },
                Some(parent) => {
                    match rustix::fs::openat(&*parent, name.as_os_str(), HELD, Mode::empty()) {
                        Ok(opened) => opened,
                        Err(_) => continue,
                    }
                }
            };
            let held = format!("/proc/self/fd/{}", opened.as_raw_fd());
            let _ = std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o700));
            // Through the handle, never the path: the same folder, wherever it is now.
            let Ok(readable) = rustix::fs::open(
                held.as_str(),
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            ) else {
                continue;
            };
            let Ok(entries) = rustix::fs::Dir::read_from(&readable) else {
                continue;
            };
            let opened = Arc::new(opened);
            for entry in entries.flatten() {
                let name = entry.file_name().to_bytes();
                if name == b"." || name == b".." {
                    continue;
                }
                if entry.file_type() == rustix::fs::FileType::Directory
                    || entry.file_type() == rustix::fs::FileType::Unknown
                {
                    use std::os::unix::ffi::OsStrExt;
                    stack.push((
                        Some(Arc::clone(&opened)),
                        std::ffi::OsStr::from_bytes(name).to_owned(),
                    ));
                }
            }
        }
        std::fs::remove_dir_all(tmp).is_ok()
    }

    pub(super) fn apply(
        mut command: std::process::Command,
        offline: bool,
        folders: &Folders,
    ) -> (std::process::Command, Applied) {
        // The run's own folder is the game's /tmp, writable under Landlock; made anew for
        // each start, so nothing a game left there (a link) is followed. Made before the
        // rules, which open it.
        let tmp = folders.run_dir.join("tmp");
        let shm = folders.run_dir.join("shm");
        let fresh = clear_tmp(&tmp)
            && std::fs::create_dir(&tmp).is_ok()
            && clear_tmp(&shm)
            && std::fs::create_dir(&shm).is_ok();
        // A game that can break the next start's /tmp (a hosted world's server keeps its
        // folder) gets no start rather than one with fewer walls.
        if !fresh && game_sandbox::walls::work() {
            why("the game's /tmp could not be made anew");
            return (command, Applied::Refused);
        }
        let own_tmp = fresh.then_some(tmp.as_path());
        let own_shm = fresh.then_some(shm.as_path());
        match game_sandbox::landlock::prepare(&rules(offline, folders, own_tmp, own_shm)) {
            Ok(Some(prepared)) => {
                let offline = prepared.network_closed();
                // First its own /run and /tmp (Landlock keeps a closed process from
                // mounting), then the files.
                use game_sandbox::walls;
                let (uid, gid) = walls::ids();
                // The game's own places too, where they lie under /run or /tmp (a drive
                // the system mounts in /run/media, say).
                let mut places = walls::places(uid);
                places.extend(
                    folders
                        .own
                        .iter()
                        .chain(&folders.shared)
                        .filter(|p| p.starts_with("/run") || p.starts_with("/tmp"))
                        .cloned(),
                );
                // Without the network, nothing reaches out through the resolver either.
                if offline {
                    places.retain(|p| !p.starts_with(walls::RESOLVER));
                }
                let walled = walls::work()
                    && (!offline || walls::work_offline())
                    && own_tmp.is_some()
                    && walls::prepare(uid, gid, &places, own_tmp)
                        .and_then(|w| match command.get_current_dir() {
                            Some(dir) => w.stand_in(dir),
                            None => Ok(w),
                        })
                        .and_then(|w| match own_shm {
                            Some(shm) => w.own_shm(shm),
                            None => Ok(w),
                        })
                        .map(|w| if offline { w.offline() } else { w })
                        .map(|w| walls::install(&mut command, std::sync::Arc::new(w)))
                        .is_ok();
                prepared.apply_to(&mut command);
                // The secret store answers on the session bus: the game is not told
                // where it is. A bus on an abstract address stays reachable (it is listed
                // in /proc/net/unix, and Landlock's scope would break X11), so such a
                // session is files only.
                let bus_abstract = std::env::var_os("DBUS_SESSION_BUS_ADDRESS")
                    .is_some_and(|a| a.to_string_lossy().contains("abstract="));
                command.env_remove("DBUS_SESSION_BUS_ADDRESS");
                // Nor where the agents and the container daemon answer.
                for agent in ["SSH_AUTH_SOCK", "GPG_AGENT_INFO", "DOCKER_HOST"] {
                    command.env_remove(agent);
                }
                let applied = if walled && !bus_abstract {
                    Applied::Closed { offline }
                } else {
                    Applied::FilesOnly { offline }
                };
                (command, applied)
            }
            Ok(None) | Err(_) => (command, Applied::Unavailable),
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    /// Under the home folder, read only: the player's fonts and sound settings.
    const HOME_READ: &[&str] = &[
        "Library/Fonts",
        "Library/Audio",
        "Library/Preferences/com.apple.HIToolbox.plist",
    ];

    /// The temporary folders `tauri-plugin-updater` 2.14.1 unpacks an update into and
    /// keeps the old application in (`install_inner`, macOS), as a pattern.
    /// `the_updaters_folders_are_the_ones_read` holds the version to the one read.
    const UPDATE_FOLDERS: &str = "tauri_(updated|current)_app";

    /// A string in the profile's language: `\` and `"` escaped.
    fn quoted(path: &Path) -> String {
        let text = path.to_string_lossy();
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    }

    fn real(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    /// The profile: everything as usual but the home folder, the disks and writes, which
    /// are closed except for the game's own folders, and programs: only `program` (Java
    /// or its wrapper), the game's Java and what its Java home holds, the shell and this
    /// run's own (the links of ours). So `open`, `osascript` or `launchctl`, which reach outside through the
    /// system's services, cannot be started, nor can LaunchServices be asked directly. The last rule that matches wins.
    pub(super) fn profile(
        offline: bool,
        folders: &Folders,
        home: Option<&Path>,
        program: &Path,
    ) -> String {
        let mut out = String::from("(version 1)\n(allow default)\n");
        out.push_str("(deny file-write* (subpath \"/\"))\n");
        out.push_str("(deny file-read* (subpath \"/Volumes\") (subpath \"/Users\"))\n");
        if let Some(home) = home {
            out.push_str(&format!(
                "(deny file-read* (subpath {}))\n",
                quoted(&real(home))
            ));
            for p in HOME_READ {
                out.push_str(&format!(
                    "(allow file-read* (subpath {}))\n",
                    quoted(&real(&home.join(p)))
                ));
            }
        }
        // The secret store (Keychain) answers through this service.
        out.push_str("(deny mach-lookup (global-name \"com.apple.SecurityServer\"))\n");
        // Temporary files, devices.
        out.push_str(
            "(allow file-write* (subpath \"/private/tmp\") (subpath \"/private/var/folders\") \
             (subpath \"/dev\"))\n",
        );
        // A launcher update being unpacked there is the launcher's alone.
        out.push_str(&format!(
            "(deny file-write* (regex #\"/{UPDATE_FOLDERS}[^/]*(/|$)\"))\n"
        ));
        for p in &folders.shared {
            out.push_str(&format!(
                "(allow file-read* (subpath {}))\n",
                quoted(&real(p))
            ));
        }
        for p in &folders.own {
            out.push_str(&format!(
                "(allow file-read* file-write* (subpath {}))\n",
                quoted(&real(p))
            ));
        }
        // Never the own folders themselves removed or made again: a link left in their
        // place would be followed into the next start's rules.
        if !folders.own.is_empty() {
            out.push_str(&format!(
                "(deny file-write-unlink file-write-create {})\n",
                folders
                    .own
                    .iter()
                    .map(|p| format!("(literal {})", quoted(&real(p))))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        // The folders above each place it may read, as names only (their own metadata,
        // never what they hold): Java finds its home with `realpath`, which looks at each
        // folder on the way, and dies at once without them when its runtime is in the
        // closed home folder, as the launcher's are (macOS players).
        let mut above: Vec<PathBuf> = Vec::new();
        let readable = folders
            .shared
            .iter()
            .chain(&folders.own)
            .map(|p| real(p))
            .chain(
                home.into_iter()
                    .flat_map(|h| HOME_READ.iter().map(move |p| real(&h.join(p)))),
            )
            .chain([real(program), real(&folders.java)]);
        for place in readable {
            for folder in place.ancestors().skip(1) {
                if folder.parent().is_some() && !above.iter().any(|f| f == folder) {
                    above.push(folder.to_path_buf());
                }
            }
        }
        above.sort();
        if !above.is_empty() {
            out.push_str(&format!(
                "(allow file-read-metadata {})\n",
                above
                    .iter()
                    .map(|f| format!("(literal {})", quoted(f)))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        // No hard links: one in the game's folder to a library or another installation's
        // file would let the game write that file, which the player owns.
        out.push_str("(deny file-link)\n");
        out.push_str("(deny process-exec)\n");
        // The system's basic tools in /bin (its /bin/sh runs /bin/bash or another shell),
        // but not `launchctl`, which starts programs outside the sandbox.
        // A wrapper is `program`, and Java is started by it: Java itself is
        // allowed by its own path, never by the wrapper's folder.
        let mut programs = vec![
            quoted(program),
            quoted(&real(program)),
            quoted(&folders.java),
            quoted(&real(&folders.java)),
        ];
        // Of the game's own folders, only our shim (`links::shim`), which the game can
        // neither rewrite nor move: anything it wrote there itself, a copy of
        // `launchctl` included, never starts.
        let bin = real(&folders.run_dir).join(super::links::BIN);
        programs.extend(
            super::links::NAMES
                .iter()
                .map(|name| quoted(&bin.join(name))),
        );
        let mut folders_run = vec![quoted(Path::new("/bin"))];
        if let Some(java_home) = java_home_to_run(&folders.java, &folders.own) {
            folders_run.push(quoted(&java_home));
        }
        programs.sort();
        programs.dedup();
        out.push_str(&format!(
            "(allow process-exec {} {})\n",
            programs
                .iter()
                .map(|p| format!("(literal {p})"))
                .collect::<Vec<_>>()
                .join(" "),
            folders_run
                .iter()
                .map(|p| format!("(subpath {p})"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        out.push_str("(deny process-exec (literal \"/bin/launchctl\"))\n");
        out.push_str(&format!("(deny file-write* (subpath {}))\n", quoted(&bin)));
        // Nor does launchd take a job from the game (`launchctl submit` or `bootstrap`
        // through a library of its own): it would run outside the sandbox.
        out.push_str("(deny job-creation)\n");
        // Apple events would let the game drive other apps (Terminal, Finder).
        out.push_str("(deny appleevent-send)\n");
        out.push_str("(deny mach-lookup (global-name \"com.apple.coreservices.appleevents\"))\n");
        // LaunchServices opens an app or a document without an exec of ours: its daemon,
        // outside the sandbox, has launchd start it (`LSOpenCFURLRef` or `NSWorkspace`
        // through JNA or a mod's own library).
        out.push_str("(deny lsopen)\n");
        if offline {
            out.push_str("(deny network-outbound (remote ip))\n(deny network-bind (local ip))\n");
        }
        out
    }

    pub(super) fn apply(
        command: std::process::Command,
        offline: bool,
        folders: &Folders,
    ) -> (std::process::Command, Applied) {
        if support() == Support::None {
            return (command, Applied::Unavailable);
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut wrapped = std::process::Command::new(SANDBOX_EXEC);
        wrapped.arg("-p").arg(profile(
            offline,
            folders,
            home.as_deref(),
            Path::new(command.get_program()),
        ));
        wrapped.arg(command.get_program());
        wrapped.args(command.get_args());
        if let Some(dir) = command.get_current_dir() {
            wrapped.current_dir(dir);
        }
        for (name, value) in command.get_envs() {
            match value {
                Some(value) => wrapped.env(name, value),
                None => wrapped.env_remove(name),
            };
        }
        (wrapped, Applied::Closed { offline })
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::auth::vault::{KeyringStore, SecretStore};
    use crate::secrets::SecretString;
    use game_sandbox::grants;
    use game_sandbox::windows as win;
    use std::time::Duration;

    /// The Game test's harness is not the launcher's program: it names the starter
    /// (`game-sandbox`'s `game-start`) in this variable, read only in debug builds.
    const STARTER_VARIABLE: &str = "LAUNCHER_GAME_STARTER";
    /// The passwords' names in the player's credential store.
    const VAULT_PREFIX: &str = "game-sandbox:";

    fn vault_key(name: &str) -> String {
        format!("{VAULT_PREFIX}{name}")
    }

    fn password(name: &str) -> Option<SecretString> {
        KeyringStore
            .get(&vault_key(name))
            .ok()
            .flatten()
            .filter(|p| win::valid_password(p.expose()))
    }

    fn new_password() -> Option<String> {
        const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let mut bytes = [0u8; win::PASSWORD_LEN * 2];
        getrandom::fill(&mut bytes).ok()?;
        // 62 letters: bytes from 248 up are left out, so each letter is as likely.
        let text: String = bytes
            .iter()
            .filter(|b| **b < 248)
            .take(win::PASSWORD_LEN)
            .map(|b| LETTERS[usize::from(*b) % LETTERS.len()] as char)
            .collect();
        (text.len() == win::PASSWORD_LEN).then_some(text)
    }

    /// The account `name` and its password, ready to start a game; made with the rest of
    /// `set` (the player's pair, or the servers' account alone) when one is missing.
    /// Windows asks an administrator at most once a launcher run for each set.
    fn ready(set: &[&str], name: &str) -> Option<(String, SecretString)> {
        let found = || {
            let Some(secret) = password(name) else {
                why("no password in the vault");
                return None;
            };
            if !win::signs_in(name, secret.expose()) {
                why("the account does not sign in");
                return None;
            }
            let Some(sid) = win::sid_of(name) else {
                why("no SID for the account");
                return None;
            };
            Some((sid, secret))
        };
        if let Some(found) = found() {
            return Some(found);
        }
        static ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let mut asked = ASKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(found) = found() {
            return Some(found);
        }
        if asked.iter().any(|a| a == set[0]) {
            return None;
        }
        asked.push(set[0].to_owned());
        let exe = starter()?;
        let passwords: Vec<String> = set.iter().map(|_| new_password()).collect::<Option<_>>()?;
        let file = std::env::temp_dir().join(format!("launcher-{}.tmp", uuid::Uuid::new_v4()));
        let text: String = set
            .iter()
            .zip(&passwords)
            .map(|(account, password)| format!("{account} {password}\n"))
            .collect();
        if !win::write_passwords_file(&file, &text) {
            let _ = std::fs::remove_file(&file);
            why("the accounts' file could not be written");
            return None;
        }
        let mut arguments: Vec<u16> = format!("{} make ", win::ACCOUNTS_ARG)
            .encode_utf16()
            .collect();
        game_sandbox::winargs::quote(
            &file
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .collect::<Vec<_>>(),
            &mut arguments,
        );
        let made = win::run_as_admin(
            &exe,
            &String::from_utf16_lossy(&arguments),
            Duration::from_secs(180),
        );
        let _ = std::fs::remove_file(&file);
        match made {
            Ok(()) => {}
            Err(win::Elevation::Exited(code)) => {
                // A fixed word and the run's own exit code only.
                eprintln!("sandbox: making the accounts ended with code {code}");
                return None;
            }
            Err(_) => {
                why("making the accounts failed");
                return None;
            }
        }
        for (account, secret) in set.iter().zip(passwords) {
            if KeyringStore
                .put(&vault_key(account), &SecretString::new(secret))
                .is_err()
            {
                why("the vault refused a password");
                return None;
            }
        }
        found()
    }

    /// A folder the account must never have, as its rights stay: a drive, the player's
    /// own folder or one that holds it, or one that holds the game's (and so the other
    /// installations and the launcher's data). A file an argument names there stays
    /// closed to the game.
    pub(super) fn too_wide(path: &Path, folders: &Folders) -> bool {
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let path = real(path);
        let profile = std::env::var_os("USERPROFILE").map(|p| real(Path::new(&p)));
        path.parent().is_none_or(|p| p.parent().is_none())
            || profile.is_some_and(|home| home.starts_with(&path))
            || [&folders.game_dir, &folders.run_dir]
                .iter()
                .any(|own| real(own) != path && real(own).starts_with(&path))
    }

    /// Set when a game could not be closed in: the installation's switch then says the
    /// sandbox does not work on this computer, rather than the game starting without it
    /// unseen. The console says so too, and the start is counted (`unavailable_windows`).
    static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    pub(super) fn failed() -> bool {
        FAILED.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Why a game is not closed in.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Shut {
        /// A game of another installation runs in the sandbox now (the player
        /// closes it first).
        Busy,
        /// This computer could not close it in.
        Failed,
    }

    const BESIDE_ANOTHER: &str = "another installation's game runs as the account";

    /// Gives the account its folders and closes the rest of the launcher's to it, then
    /// asks Windows whether that holds for the account's own sign-in:
    ///
    /// - the game's and this run's folders: write, labelled low for a low game;
    /// - Java, libraries, assets and the files arguments name: read;
    /// - the data folder: nothing (explicit entries on the folders above come first),
    ///   whatever its drive gives Authenticated Users;
    /// - the program itself: read and run (the second stage); its folder: no writes.
    ///
    /// The grants are recorded first and those of ended starts taken back ([`sweep`]).
    /// The hold file this start keeps open, or why the game is not closed in.
    fn closed_in(
        exe: &Path,
        sid: &str,
        secret: &SecretString,
        name: &str,
        folders: &Folders,
    ) -> Result<PathBuf, Shut> {
        let exe = &real(exe);
        let program_dir = exe.parent().ok_or(Shut::Failed)?;
        // Every path in one form (`real`, without `\\?\`), so that they compare.
        let data = real(&folders.data);
        let mut steps: Vec<(PathBuf, win::Entry)> = Vec::new();
        steps.extend(folders.own.iter().map(|p| (real(p), win::Entry::Write)));
        // What lies in the game's own folders (a Java there) has the write entry already.
        steps.retain(|(path, _)| !too_wide(path, folders));
        // The one list of the game's places every step below works through.
        let own: Vec<PathBuf> = steps.iter().map(|(path, _)| path.clone()).collect();
        if own.len() != folders.own.len() {
            why("a folder of the game's is too wide");
            return Err(Shut::Failed);
        }
        let shared = folders.shared.iter().map(|p| real(p));
        steps.extend(
            shared
                .filter(|path| !own.iter().any(|own| path.starts_with(own)))
                .map(|path| (path, win::Entry::Read)),
        );
        steps.retain(|(path, _)| !too_wide(path, folders));
        // Each folder above a granted place in the data folder may be listed, itself only:
        // Java's `toRealPath` looks every folder of a path up in the one above it. Names
        // there show, nothing in them opens.
        // The same for the folders of the player's own folder above the data folder
        // (`%LOCALAPPDATA%`): other accounts cannot list a player's folder.
        let profile = std::env::var_os("USERPROFILE").map(|p| real(Path::new(&p)));
        let in_profile = profile_above(&data);
        let listed =
            |folder: &Path| folder.starts_with(&data) || in_profile.iter().any(|f| f == folder);
        let mut above: Vec<PathBuf> = Vec::new();
        for (place, _) in &steps {
            for folder in place.ancestors().skip(1) {
                if !listed(folder) {
                    break;
                }
                if !above.iter().any(|a| a == folder) {
                    above.push(folder.to_path_buf());
                }
            }
        }
        let mut listed_steps = steps.clone();
        listed_steps.extend(above.iter().map(|p| (p.clone(), win::Entry::List)));
        // `server.properties` holds the run's RCON password and is written private
        // (`atomic::write_private`), so the folder's grant does not reach it: the servers'
        // account gets its own entry, which lets it rewrite the file at start. Not in
        // `steps`, where the server folder would count as a folder above a place.
        if folders.server {
            let properties = real(&folders.game_dir).join("server.properties");
            if properties.is_file() {
                listed_steps.push((properties, win::Entry::Write));
            }
        }
        // An installation is its game folder: two may share the folder above it.
        let installation = real(&folders.game_dir);
        let (hold_file, hold, running) = match sweep(&data, sid, &listed_steps, &installation) {
            Ok(found) => found,
            Err(reason) => {
                why(reason);
                return Err(if reason == BESIDE_ANOTHER {
                    Shut::Busy
                } else {
                    Shut::Failed
                });
            }
        };
        // What the rights check also asks: each such folder stays unwritable, and a few of
        // its other entries (another installation, a data file) stay shut; the running
        // game's own places (this installation's, shared reads) are not asked.
        let places: Vec<&Path> = steps
            .iter()
            .map(|(p, _)| p.as_path())
            .chain(running.iter().map(PathBuf::as_path))
            .collect();
        let mut others: Vec<PathBuf> = Vec::new();
        // Only in the data folder: elsewhere other programs set their own rights.
        for folder in above.iter().filter(|f| f.starts_with(&data)) {
            let Ok(entries) = std::fs::read_dir(folder) else {
                continue;
            };
            others.extend(
                entries
                    .flatten()
                    .map(|e| real(&e.path()))
                    .filter(|p| !above.contains(p) && !places.contains(&p.as_path()))
                    .take(MAX_OTHERS),
            );
        }
        // Where the player's own folders are listed: what lies in them stays shut.
        if let Some(home) = profile.as_ref().filter(|home| above.contains(*home)) {
            others.extend(
                [
                    "Desktop",
                    "Documents",
                    "NTUSER.DAT",
                    "AppData\\Roaming",
                    "AppData\\Local\\Temp",
                ]
                .iter()
                .map(|name| home.join(name))
                .filter(|p| p.exists()),
            );
            if let Ok(entries) = std::fs::read_dir(home) {
                others.extend(
                    entries
                        .flatten()
                        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                        .map(|e| e.path())
                        .take(MAX_OTHERS),
                );
            }
        }
        let unwritable = above.clone();
        steps = listed_steps;
        steps.push((data.clone(), win::Entry::DenyHere));
        steps.push((data.clone(), win::Entry::DenyBelow));
        // The program file alone: a portable copy may lie in Downloads or on the Desktop.
        steps.push((exe.to_path_buf(), win::Entry::Read));
        steps.push((program_dir.to_path_buf(), win::Entry::DenyWrite));
        // Each start passes its places' entries on below again (`win::grant`), so this
        // takes as long as the places are large: the console says how long.
        let began = std::time::Instant::now();
        // The game's places last: a file with a name in the store too has one list of
        // entries, and it is the place's that the steps below need.
        let (writes, others_first): (Vec<_>, Vec<_>) = steps
            .iter()
            .partition(|(_, entry)| *entry == win::Entry::Write);
        let give = |steps: &[&(PathBuf, win::Entry)]| {
            let failed = steps
                .iter()
                .find_map(|(path, entry)| Some((*entry, win::grant(path, sid, *entry).err()?)));
            let Some((entry, code)) = failed else {
                return Ok(());
            };
            let step = match entry {
                win::Entry::Read => "a read grant failed",
                win::Entry::Write | win::Entry::Full | win::Entry::OwnerReads => {
                    "a write grant failed"
                }
                win::Entry::List => "a list grant failed",
                win::Entry::DenyHere | win::Entry::DenyBelow => "the data folder's deny failed",
                win::Entry::DenyWrite => "the program folder's deny failed",
            };
            why(format!("{step} (code {code})"));
            Err(Shut::Failed)
        };
        give(&others_first)?;
        if let Some(code) = own.iter().find_map(|p| win::own_fully(p).err()) {
            why(format!("the player's own rights failed (code {code})"));
            return Err(Shut::Failed);
        }
        give(&writes)?;
        // A file with other names (another installation's, the store's) is not the
        // game's to write: the deny lives on the file, under each of its names, with a
        // medium label of its own that the low label below does not replace.
        let mut listed = Vec::new();
        for place in &own {
            let Some(files) = linked_files(place) else {
                why("too many files to check for shared ones");
                return Err(Shut::Failed);
            };
            listed.extend(files);
        }
        let refused = listed.iter().find_map(|file| {
            win::deny_shared_writes(file, sid)
                .err()
                .filter(|_| file.exists())
        });
        if let Some((step, code)) = refused {
            why(format!("a shared file's {step} failed (code {code})"));
            return Err(Shut::Failed);
        }
        for place in &own {
            match win::label_low(place) {
                Ok(left) if left.count > 0 => why(format!(
                    "{} files stay closed to the game (first code {})",
                    left.count, left.code
                )),
                Ok(_) => {}
                Err((what, code)) => {
                    why(format!("{what} failed (code {code})"));
                    return Err(Shut::Failed);
                }
            }
        }
        eprintln!("sandbox: rights set in {} ms", began.elapsed().as_millis());
        // A folder of the data folder no game place lies in: closed, as all such are.
        let closed_one = folders.data.join(CHECK_FOLDER);
        if std::fs::create_dir_all(&closed_one).is_err() {
            why("no folder to check");
            return Err(Shut::Failed);
        }
        let mut asks = vec![
            (closed_one.as_path(), win::LIST),
            (folders.data.as_path(), win::ADD_FILE),
            (program_dir, win::ADD_FILE),
            (folders.game_dir.as_path(), win::ADD_FILE),
            (folders.run_dir.as_path(), win::ADD_FILE),
        ];
        asks.extend(unwritable.iter().map(|p| (p.as_path(), win::ADD_FILE)));
        // LIST is FILE_READ_DATA on a file.
        asks.extend(others.iter().map(|p| (p.as_path(), win::LIST)));
        let Some(rights) =
            win::rights(name, secret.expose(), &asks).filter(|r| r.len() == asks.len())
        else {
            why("the rights check could not run");
            return Err(Shut::Failed);
        };
        // Data list, data add, program add, game add, run add, then the folders above
        // the places and their other entries: fixed words only.
        let reason = match rights.as_slice() {
            [true, ..] => Some("rights: a folder of the data folder can be listed"),
            [_, true, ..] => Some("rights: the data folder can be written"),
            [_, _, true, ..] => Some("rights: the program folder can be written"),
            [_, _, _, false, ..] => Some("rights: the game folder cannot be written"),
            [_, _, _, _, false, ..] => Some("rights: the run folder cannot be written"),
            [_, _, _, _, _, rest @ ..] if rest[..unwritable.len()].contains(&true) => {
                Some("rights: a folder above a place can be written")
            }
            [_, _, _, _, _, rest @ ..] if rest.contains(&true) => {
                Some("rights: another entry of the data folder opens")
            }
            _ => None,
        };
        if let Some(reason) = reason {
            why(reason);
            return Err(Shut::Failed);
        }
        // Only a start that goes on keeps its hold: one that failed above let go of it, so
        // it stands in no other installation's way.
        keep_until_the_starter_has_it(hold_file, hold.clone());
        Ok(hold)
    }

    /// Records this start's grants (`steps`' reads, writes and lists) in the data folder's
    /// ledger under a new hold, and takes back those of the starts that have ended:
    /// another installation's folders, another version's files ([`grants`]). The
    /// caller keeps the hold open while it prepares the start and the launcher until the
    /// starter has it ([`keep_until_the_starter_has_it`]), the starter while the game runs.
    ///
    /// A game of another installation running now as the same account keeps its folders
    /// writable to it, so this game could plant files there: then this start records
    /// nothing and is not closed in. Another start of `installation` (a game folder)
    /// shares its folders anyway, and what a running game reads (shared stores) is no
    /// one's to plant in.
    ///
    /// The open hold, its path and the places of games running now as the same account, or
    /// why not.
    fn sweep(
        data: &Path,
        sid: &str,
        steps: &[(PathBuf, win::Entry)],
        installation: &Path,
    ) -> Result<(std::fs::File, PathBuf, Vec<PathBuf>), &'static str> {
        const LEDGER: &str = "the grants of ended games could not be taken back";
        sweep_ledger(data, sid, steps, installation).ok_or(LEDGER)?
    }

    /// [`sweep`]; `None` when the ledger cannot be read or written.
    #[allow(clippy::type_complexity)]
    fn sweep_ledger(
        data: &Path,
        sid: &str,
        steps: &[(PathBuf, win::Entry)],
        installation: &Path,
    ) -> Option<Result<(std::fs::File, PathBuf, Vec<PathBuf>), &'static str>> {
        use game_sandbox::grants::{Grant, Kind};
        use std::io::{Read, Seek, Write};
        let holds = data.join(HOLDS_FOLDER);
        std::fs::create_dir_all(&holds).ok()?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let hold_path = holds.join(&id);
        // Open while the ledger is written, and after for the caller.
        let hold = std::fs::File::create(&hold_path).ok()?;
        let ours: Vec<Grant> = steps
            .iter()
            .filter_map(|(path, entry)| {
                let kind = match entry {
                    win::Entry::Read => Kind::Read,
                    win::Entry::Write => Kind::Write,
                    win::Entry::List => Kind::List,
                    _ => return None,
                };
                // The form the ledger compares in, whatever form a step came in.
                Grant::new(&id, sid, kind, installation.to_str()?, real(path).to_str()?)
            })
            .collect();
        let mut ledger = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(data.join(LEDGER_FILE))
            .ok()?;
        // One start at a time reads and writes it; the lock goes with the file.
        ledger.lock().ok()?;
        let mut bytes = Vec::new();
        (&ledger)
            .take(grants::MAX_LEDGER_BYTES as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        let old = grants::parse(&String::from_utf8_lossy(&bytes));
        let accounts = account_sids();
        let accounts: Vec<&str> = accounts.iter().map(String::as_str).collect();
        if !accounts.contains(&sid) {
            return None;
        }
        let live = |h: &str| held(&holds.join(h));
        // An installation that cannot be written down counts as another one.
        let beside_another = installation
            .to_str()
            .is_none_or(|i| grants::beside_another(&old, live, sid, i));
        // Refused: nothing of this start is recorded, and this installation's grants
        // from an ended start go back like any others.
        let ours = if beside_another { Vec::new() } else { ours };
        let (mut kept, back, again) = grants::plan(old, live, &accounts, ours);
        // A ledger that would lose its oldest grants never takes them back: no start
        // until the live ones end.
        if kept.len() + back.len() > grants::MAX_GRANTS {
            return None;
        }
        for grant in back {
            let path = Path::new(&grant.path);
            let done = match grant.kind {
                Kind::List => win::remove_list(path, &grant.sid),
                Kind::Read | Kind::Write => win::revoke(path, &grant.sid),
            };
            // A place that is gone has nothing left to take back; a refusal is tried
            // again at the next start (and the rights check says what stays open).
            if done.is_err() && path.exists() {
                kept.push(grant);
            }
        }
        // What a live start still needs where an ended write went back.
        for grant in again {
            let entry = match grant.kind {
                Kind::List => win::Entry::List,
                Kind::Read => win::Entry::Read,
                Kind::Write => win::Entry::Write,
            };
            let _ = win::grant(Path::new(&grant.path), &grant.sid, entry);
        }
        ledger.set_len(0).ok()?;
        ledger.rewind().ok()?;
        ledger.write_all(grants::render(&kept).as_bytes()).ok()?;
        // Hold files no grant needs any more, and no start keeps open.
        if let Ok(entries) = std::fs::read_dir(&holds) {
            for entry in entries.flatten().take(MAX_HOLD_FILES) {
                let needed = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n == id || kept.iter().any(|g| g.hold == n));
                if !needed && !held(&entry.path()) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        if beside_another {
            return Some(Err(BESIDE_ANOTHER));
        }
        let running = kept
            .iter()
            .filter(|g| g.hold != id && g.sid == sid)
            .map(|g| PathBuf::from(&g.path))
            .collect();
        Some(Ok((hold, hold_path, running)))
    }

    /// Keeps `hold` open until the starter has opened the file at `path` itself, so a
    /// start a moment later sees this one as live; at most [`HOLD_TIME`], for a starter
    /// that never comes, and no longer than [`start_failed`]. Kept longer, an ended game
    /// would hold its folders' grants and refuse other installations for that long.
    fn keep_until_the_starter_has_it(hold: std::fs::File, path: PathBuf) {
        let failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        NOT_STARTED.set(Some(failed.clone()));
        let _ = std::thread::Builder::new()
            .name("sandbox-hold".into())
            .spawn(move || {
                let until = std::time::Instant::now() + HOLD_TIME;
                while std::time::Instant::now() < until
                    && !failed.load(std::sync::atomic::Ordering::Relaxed)
                    && !starter_has(&path)
                {
                    std::thread::sleep(HOLD_LOOK);
                }
                drop(hold);
            });
    }

    thread_local! {
        /// Tells the hold kept for this thread's last start that it failed.
        static NOT_STARTED: std::cell::RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>> =
            const { std::cell::RefCell::new(None) };
    }

    /// Lets go of the hold kept for the start [`apply`] prepared on this thread.
    pub fn start_failed() {
        if let Some(failed) = NOT_STARTED.take() {
            failed.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Whether another handle reads the hold file at `path`: the starter's, as ours only
    /// writes it. An open that shares no reading fails then; one that is gone has no one
    /// left to wait for.
    fn starter_has(path: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_WRITE: u32 = 0x2;
        const FILE_SHARE_DELETE: u32 = 0x4;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        match std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)
        {
            Ok(_) => false,
            Err(e) => {
                e.kind() == std::io::ErrorKind::NotFound
                    || e.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
            }
        }
    }

    /// Whether a start still keeps the hold file at `path` open: it cannot be opened
    /// shared with no one. One that is gone is not; one that cannot be read for another
    /// reason counts as kept, so a running game keeps its rights.
    fn held(path: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
        {
            Ok(_) => false,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        }
    }

    /// The SIDs of the player's two sandbox accounts that exist.
    fn account_sids() -> Vec<String> {
        let Some(player) = win::current_user_sid() else {
            return Vec::new();
        };
        let (game, no_network) = win::names_for(&player);
        [game, no_network, win::server_name_for(&player)]
            .iter()
            .filter_map(|name| win::sid_of(name))
            .collect()
    }

    /// Every grant the ledger holds for the player's accounts goes back, with the ledger
    /// and the holds: leaving the computer.
    fn take_back_all(data: &Path) {
        use game_sandbox::grants::Kind;
        let Ok(text) = std::fs::read(data.join(LEDGER_FILE)) else {
            return;
        };
        let accounts = account_sids();
        let accounts: Vec<&str> = accounts.iter().map(String::as_str).collect();
        let (all, _, _) = grants::plan(
            grants::parse(&String::from_utf8_lossy(&text)),
            |_| true,
            &accounts,
            Vec::new(),
        );
        for grant in all {
            let path = Path::new(&grant.path);
            let _ = match grant.kind {
                Kind::List => win::remove_list(path, &grant.sid),
                Kind::Read | Kind::Write => win::revoke(path, &grant.sid),
            };
        }
        let _ = std::fs::remove_file(data.join(LEDGER_FILE));
        let _ = std::fs::remove_dir_all(data.join(HOLDS_FOLDER));
    }

    /// The accounts' denies on shared files ([`win::deny_shared_writes`]) go: those in
    /// each installation's linked folders and in the mod store, whose names they all are.
    fn take_back_file_denies(data: &Path, sids: &[String]) {
        let mut files: Vec<PathBuf> = Vec::new();
        if let Ok(instances) = std::fs::read_dir(data.join("instances")) {
            for instance in instances.flatten() {
                files.extend(walk_linked(&instance.path().join("game")).0);
            }
        }
        if let Ok(buckets) = std::fs::read_dir(data.join("shared").join("content")) {
            for bucket in buckets.flatten() {
                if let Ok(entries) = std::fs::read_dir(bucket.path()) {
                    files.extend(entries.flatten().map(|e| e.path()));
                }
            }
        }
        for file in &files {
            for sid in sids {
                let _ = win::remove_file_deny(file, sid);
            }
        }
    }

    /// The data folder's ledger of the accounts' grants ([`grants`]).
    const LEDGER_FILE: &str = "sandbox-grants";
    /// The data folder's folder of hold files.
    const HOLDS_FOLDER: &str = "sandbox-holds";
    /// The longest the launcher keeps a start's hold open: the starter opens its own long
    /// before, and then the launcher lets go.
    const HOLD_TIME: Duration = Duration::from_secs(300);
    /// How often the launcher looks whether the starter has the hold.
    const HOLD_LOOK: Duration = Duration::from_millis(200);
    /// The most hold files looked at for removal at one start.
    const MAX_HOLD_FILES: usize = 256;

    /// The player's own folders above `data` (the home folder down to the one that holds
    /// it), which other accounts cannot list.
    fn profile_above(data: &Path) -> Vec<PathBuf> {
        let Some(home) = std::env::var_os("USERPROFILE").map(|h| real(Path::new(&h))) else {
            return Vec::new();
        };
        let data = real(data);
        data.ancestors()
            .skip(1)
            .take_while(|f| f.starts_with(&home))
            .map(Path::to_path_buf)
            .collect()
    }

    /// An empty folder of the data folder the rights check asks about.
    const CHECK_FOLDER: &str = "sandbox-check";
    /// Other entries of each folder above a place the rights check asks about.
    const MAX_OTHERS: usize = 4;

    /// The launcher's own program, as `tauri.conf.json`'s `mainBinaryName` names it.
    fn is_launcher(exe: &Path) -> bool {
        exe.file_stem()
            .is_some_and(|stem| stem.eq_ignore_ascii_case("launcher"))
    }

    /// The program that starts the game as the account: the launcher's own.
    fn starter() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        if is_launcher(&exe) {
            return Some(exe);
        }
        if cfg!(debug_assertions) {
            return std::env::var_os(STARTER_VARIABLE)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute() && p.is_file());
        }
        None
    }

    pub(super) fn apply(
        command: std::process::Command,
        offline: bool,
        folders: &Folders,
    ) -> (std::process::Command, Applied) {
        let unavailable = |command| (command, Applied::Unavailable);
        let Some(exe) = starter() else {
            why("no starter program");
            return unavailable(command);
        };
        let Some(player) = win::current_user_sid() else {
            why("no player SID");
            return unavailable(command);
        };
        let (game, no_network) = win::names_for(&player);
        let server = win::server_name_for(&player);
        let (set, name): (Vec<&str>, &String) = if folders.server {
            (vec![server.as_str()], &server)
        } else {
            (
                vec![game.as_str(), no_network.as_str()],
                if offline { &no_network } else { &game },
            )
        };
        let Some((sid, secret)) = ready(&set, name) else {
            why("the accounts are not ready");
            FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
            return unavailable(command);
        };
        let temp = folders.run_dir.join("tmp");
        // The player's own folders are closed too: mods that look for them get one of this
        // run's, gone with it.
        let home = temp.join("home");
        // A world's server keeps its folder between runs, and its plugins write there: both
        // folders are made as folders of ours, never through a link.
        let made = std::fs::create_dir_all(&folders.run_dir)
            .and_then(|()| Ok((win::plain_folder(&temp)?, win::plain_folder(&home)?)));
        let hold = made
            .map_err(|_| Shut::Failed)
            .and_then(|_held| closed_in(&exe, &sid, &secret, name, folders));
        let hold = match hold {
            Ok(hold) => hold,
            Err(Shut::Busy) => return (command, Applied::Busy),
            // A linked file the game made can fail this: the game does not start.
            Err(Shut::Failed) => {
                why("the folders could not be closed in");
                FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                return (command, Applied::Refused);
            }
        };
        let mut wrapped = std::process::Command::new(exe);
        crate::lifecycle::child::no_window(&mut wrapped);
        wrapped.arg(win::START_ARG).arg(name).arg("--");
        wrapped.arg(command.get_program());
        wrapped.args(command.get_args());
        if let Some(dir) = command.get_current_dir() {
            wrapped.current_dir(dir);
        }
        for (key, value) in command.get_envs() {
            match value {
                Some(value) => wrapped.env(key, value),
                None => wrapped.env_remove(key),
            };
        }
        // The player's temporary folder is closed to the account: Java's and the
        // libraries' own files go to this run's.
        wrapped.env("TEMP", &temp).env("TMP", &temp);
        wrapped.env(win::SECRET_VARIABLE, secret.expose());
        wrapped.env(win::HOLD_VARIABLE, &hold);
        wrapped.env(win::HOME_VARIABLE, &home);
        let offline = offline && win::firewall_on();
        (wrapped, Applied::Closed { offline })
    }

    /// `launcher --game-sandbox-start <account> -- <program> <arguments…>` (the game's
    /// start, whose second stage is `--game-sandbox-low`) and `launcher
    /// --game-sandbox-accounts make <file>` or `remove <account>…` (the administrator's
    /// run). `None` for any other command line.
    pub fn from_command_line(args: &[String]) -> Option<i32> {
        let argv: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        win::start_main(&argv)
            .or_else(|| win::low_main(&argv))
            .or_else(|| win::accounts_main(&argv))
    }

    /// Whether the process `pid` runs as one of this player's two game accounts: the
    /// player's own game in the sandbox, which the loopback checks count as theirs
    /// (`tunnel::peer`). The game's start lets the player read its account
    /// (`win::process_user_sid`); another user's process tells nothing.
    pub fn players_game(pid: u32) -> bool {
        let (Some(player), Some(user)) = (win::current_user_sid(), win::process_user_sid(pid))
        else {
            return false;
        };
        let (game, no_network) = win::names_for(&player);
        [game, no_network]
            .iter()
            .filter_map(|name| win::sid_of(name))
            .any(|sid| sid == user)
    }

    /// Leaving the computer: the player's accounts (the pair and the servers'
    /// one) go, with their passwords.
    /// Windows asks an administrator when there is one to remove. The numbers removed
    /// and left.
    pub fn leave(data: Option<&Path>) -> (u32, u32) {
        let Some(player) = win::current_user_sid() else {
            return (0, 0);
        };
        let (game, no_network) = win::names_for(&player);
        let server = win::server_name_for(&player);
        let all = [&game, &no_network, &server];
        let sids: Vec<String> = all.into_iter().filter_map(|n| win::sid_of(n)).collect();
        if let Some(data) = data {
            take_back_all(data);
            take_back_file_denies(data, &sids);
        }
        // The accounts' list entries on the player's own folders, ours alone.
        for sid in all.into_iter().filter_map(|n| win::sid_of(n)) {
            for folder in data.map(profile_above).unwrap_or_default() {
                let _ = win::remove_list(&folder, &sid);
            }
        }
        let present: Vec<&String> = all
            .into_iter()
            .filter(|n| win::sid_of(n).is_some())
            .collect();
        if !present.is_empty()
            && let Some(exe) = starter()
        {
            let names: Vec<&str> = present.iter().map(|n| n.as_str()).collect();
            let arguments = format!("{} remove {}", win::ACCOUNTS_ARG, names.join(" "));
            // What stayed is counted below, whatever the run said.
            let _ = win::run_as_admin(&exe, &arguments, Duration::from_secs(40));
        }
        for name in all {
            if win::sid_of(name).is_none() {
                let _ = KeyringStore.delete(&vault_key(name));
            }
        }
        let left = present.iter().filter(|n| win::sid_of(n).is_some()).count();
        let count = |n: usize| u32::try_from(n).unwrap_or(0);
        (count(present.len() - left), count(left))
    }

    /// The ledger on a real Windows with the player's sandbox accounts: game A keeps
    /// its grants while it runs, through its starter's hold; once it has ended, the next
    /// start takes them back, and a game still running keeps its own.
    #[cfg(test)]
    mod tests {
        use super::*;
        use std::process::{Child, Command, Stdio};

        fn folders(data: &Path, name: &str, run: &str) -> Folders {
            let installation = data.join("instances").join(name);
            let game_dir = installation.join("game");
            let run_dir = installation.join("runs").join(run);
            let libraries = data.join("shared").join("libraries");
            for folder in [&game_dir, &run_dir, &libraries] {
                std::fs::create_dir_all(folder).expect("a folder of the check");
            }
            Folders {
                own: vec![game_dir.clone(), run_dir.clone()],
                shared: vec![libraries],
                game_dir,
                run_dir,
                data: data.to_path_buf(),
                java: PathBuf::from(r"C:\Windows\System32\PING.EXE"),
                server: false,
            }
        }

        /// A "game" that waits ten minutes; its starter and its hold when it is closed in.
        fn start(folders: &Folders) -> Option<(Child, PathBuf)> {
            let mut game = Command::new(r"C:\Windows\System32\PING.EXE");
            game.args(["-n", "600", "127.0.0.1"])
                .current_dir(&folders.game_dir);
            let (mut wrapped, applied) = apply(game, false, folders);
            if !matches!(applied, Applied::Closed { .. }) {
                return None;
            }
            let hold = wrapped
                .get_envs()
                .find(|(name, _)| *name == win::HOLD_VARIABLE)
                .and_then(|(_, value)| value)
                .map(PathBuf::from)
                .expect("a hold");
            let child = wrapped
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("the starter starts");
            Some((child, hold))
        }

        fn end(mut child: Child) {
            let _ = child.kill();
            let _ = child.wait();
        }

        /// The player's own game in the sandbox reaches a world's door (audit run 3,
        /// finding 48): at a loopback port it counts as the player's, though it runs as
        /// the game account.
        #[test]
        #[ignore = "needs Windows, an administrator and LAUNCHER_GAME_STARTER naming game-start.exe"]
        #[allow(clippy::print_stdout)]
        fn a_game_in_the_sandbox_is_the_players_at_a_loopback_port() {
            use std::io::Read as _;
            let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
                .join("launcher-peer-check");
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("the check's data folder");
            let data = real(&base);
            let a = folders(&data, "a", "1");
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
            let port = listener.local_addr().expect("its address").port();
            let mut game =
                Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
            game.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "$c = New-Object Net.Sockets.TcpClient('127.0.0.1', {port}); \
                     $c.GetStream().Write([byte[]](1), 0, 1); Start-Sleep 60"
                ),
            ])
            .current_dir(&a.game_dir);
            let (mut wrapped, applied) = apply(game, false, &a);
            assert!(
                matches!(applied, Applied::Closed { .. }),
                "the game is closed in"
            );
            let child = wrapped
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("the starter starts");
            let (mut socket, peer) = listener.accept().expect("the game connects");
            let mut byte = [0u8; 1];
            socket.read_exact(&mut byte).expect("the game's byte");
            let owner = crate::tunnel::peer::owner(peer.port(), port);
            println!("peer check | the game in the sandbox counts as {owner:?}");
            end(child);
            std::thread::sleep(Duration::from_secs(2));
            let _ = std::fs::remove_dir_all(&base);
            assert_eq!(owner, crate::tunnel::peer::Owner::Ours);
        }

        /// The folder that stands for the player's own is there, and the game may write
        /// in it: Resourceful Lib keeps its files in `%LOCALAPPDATA%`.
        #[test]
        #[ignore = "needs Windows, an administrator and LAUNCHER_GAME_STARTER naming game-start.exe"]
        fn a_game_in_the_sandbox_writes_in_its_local_app_data() {
            let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
                .join("launcher-home-check");
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("the check's data folder");
            let a = folders(&real(&base), "a", "1");
            let mut game = Command::new(r"C:\Windows\System32\cmd.exe");
            game.args([
                "/d",
                "/c",
                "mkdir %LOCALAPPDATA%\\lib && echo x>%APPDATA%\\kept",
            ])
            .current_dir(&a.game_dir);
            let (mut wrapped, applied) = apply(game, false, &a);
            assert!(
                matches!(applied, Applied::Closed { .. }),
                "the game is closed in"
            );
            let status = wrapped
                .stdin(Stdio::null())
                .status()
                .expect("the starter starts");
            let home = a.run_dir.join("tmp").join("home");
            let (made, kept) = (home.join("lib").is_dir(), home.join("kept").is_file());
            let _ = std::fs::remove_dir_all(&base);
            assert!(status.success() && made && kept, "{status} {made} {kept}");
        }

        /// On a drive that gives its users Modify and no more, and on one that gives a
        /// file's maker everything besides, the game writes the worlds and settings that
        /// were there before the sandbox, and nothing the player closed.
        #[test]
        #[ignore = "needs Windows, an administrator and LAUNCHER_GAME_STARTER naming game-start.exe"]
        fn a_game_on_another_drive_writes_the_files_it_had() {
            plays_on_a_drive(&["*S-1-5-11:(OI)(CI)M"]);
            plays_on_a_drive(&["*S-1-5-11:(OI)(CI)M", "*S-1-3-0:(OI)(CI)(IO)F"]);
        }

        #[allow(clippy::print_stdout)]
        fn plays_on_a_drive(gives: &[&str]) {
            println!("drive check | it gives {gives:?}");
            let icacls = |path: &Path, args: &[&str]| {
                Command::new(r"C:\Windows\System32\icacls.exe")
                    .arg(path)
                    .args(args)
                    .output()
                    .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
                    .expect("icacls runs")
            };
            let mut root = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
            root.push("\\");
            let base = PathBuf::from(root).join("launcher-drive-check");
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("the check's data folder");
            let mut grants = vec!["/grant"];
            grants.extend(gives);
            icacls(&base, &grants);
            let data = real(&base);
            let a = folders(&data, "a", "1");
            let world = a.game_dir.join("saves").join("world");
            let store = data.join("shared").join("content").join("ab");
            for folder in [&world, &store, &a.game_dir.join("mods")] {
                std::fs::create_dir_all(folder).expect("a folder of the check");
            }
            let options = a.game_dir.join("options.txt");
            let level = world.join("level.dat");
            let closed = a.game_dir.join("closed.txt");
            let stored = store.join("abcdef");
            for file in [&options, &level, &closed, &stored] {
                std::fs::write(file, "x").expect("a file of the check");
            }
            let linked = a.game_dir.join("mods").join("linked.jar");
            std::fs::hard_link(&stored, &linked).expect("a link of the check");
            icacls(&closed, &["/inheritance:r", "/grant", "*S-1-5-11:M", "/q"]);
            let mut game = Command::new(r"C:\Windows\System32\cmd.exe");
            game.args([
                "/d",
                "/c",
                "echo y>>options.txt & echo y>>saves\\world\\level.dat & \
                 echo y>>closed.txt & echo y>>mods\\linked.jar & echo y>new.txt",
            ])
            .current_dir(&a.game_dir);
            let (mut wrapped, applied) = apply(game, false, &a);
            let is_closed = matches!(applied, Applied::Closed { .. });
            if is_closed {
                let _ = wrapped
                    .stdin(Stdio::null())
                    .status()
                    .expect("the starter starts");
            }
            let wrote = |path: &Path| std::fs::read(path).is_ok_and(|b| b.contains(&b'y'));
            let new = a.game_dir.join("new.txt");
            let files = [&options, &level, &new, &closed, &linked];
            let written = files.map(|path| wrote(path));
            for (path, wrote) in files.iter().zip(written) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                println!("drive check | {name} | written by the game: {wrote}");
            }
            println!("drive check | closed in: {is_closed}");
            // Later starts, with and without the network (two accounts): what one start's
            // game made is its account's, and the next still writes it.
            let later = [
                ("online again", false, 'b'),
                ("offline", true, 'c'),
                ("offline again", true, 'd'),
                ("online at last", false, 'e'),
            ]
            .map(|(when, offline, letter)| {
                let mut game = Command::new(r"C:\Windows\System32\cmd.exe");
                game.args([
                    "/d",
                    "/c",
                    &format!("echo {letter}>>new.txt & echo {letter}>>options.txt"),
                ])
                .current_dir(&a.game_dir);
                let (mut wrapped, applied) = apply(game, offline, &a);
                let is_closed = matches!(applied, Applied::Closed { .. });
                if is_closed {
                    let _ = wrapped
                        .stdin(Stdio::null())
                        .status()
                        .expect("the starter starts");
                }
                let wrote = [&new, &options]
                    .map(|path| std::fs::read(path).is_ok_and(|b| b.contains(&(letter as u8))));
                println!("drive check | {when} | closed in: {is_closed} | written: {wrote:?}");
                is_closed && wrote == [true, true]
            });
            let _ = std::fs::remove_dir_all(&base);
            assert!(is_closed, "the game is closed in");
            assert_eq!(later, [true; 4], "every later start writes both files");
            assert_eq!(written, [true, true, true, false, false]);
        }

        /// The game writes its files but does not change their entries, also on those it
        /// made before the launcher saw to that; the player edits and deletes them.
        #[test]
        #[ignore = "needs Windows, an administrator and LAUNCHER_GAME_STARTER naming game-start.exe"]
        #[allow(clippy::print_stdout)]
        fn the_entries_of_the_games_files_are_the_players_to_change() {
            let icacls = |path: &Path, args: &[&str]| {
                Command::new(r"C:\Windows\System32\icacls.exe")
                    .arg(path)
                    .args(args)
                    .output()
                    .is_ok_and(|out| out.status.success())
            };
            let mut root = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
            root.push("\\");
            let profile = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"));
            let drive = PathBuf::from(root);
            let modify = "*S-1-5-11:(OI)(CI)M";
            for (kind, parent, gives) in [
                ("drive", &drive, vec![modify]),
                // As ProgramData does: a file's maker, the game's account, gets everything.
                ("makers", &drive, vec![modify, "*S-1-3-0:(OI)(CI)(IO)F"]),
                ("profile", &profile, vec![]),
            ] {
                let base = parent.join("launcher-entries-check");
                let _ = std::fs::remove_dir_all(&base);
                std::fs::create_dir_all(&base).expect("the check's data folder");
                if !gives.is_empty() {
                    let mut grants = vec!["/grant"];
                    grants.extend(gives);
                    assert!(icacls(&base, &grants));
                }
                let a = folders(&real(&base), "a", "1");
                let play = |script: &str, before: &dyn Fn()| {
                    let mut game =
                        Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
                    game.args(["-NoProfile", "-NonInteractive", "-Command", script])
                        .current_dir(&a.game_dir);
                    let (mut wrapped, applied) = apply(game, false, &a);
                    assert!(
                        matches!(applied, Applied::Closed { .. }),
                        "the game is closed in"
                    );
                    before();
                    let _ = wrapped
                        .stdin(Stdio::null())
                        .status()
                        .expect("the starter starts");
                };
                // As a start before this rule left the folder.
                play("'old' | Set-Content old.txt", &|| {
                    assert!(icacls(&a.game_dir, &["/remove:g", "*S-1-3-4"]));
                });
                play(
                    "'new' | Set-Content new.txt; 'more' | Add-Content old.txt; \
                     foreach ($n in 'old', 'new') { try { \
                     $s = New-Object Security.AccessControl.FileSecurity; \
                     $s.SetSecurityDescriptorSddlForm('D:P(A;;FA;;;WD)', 'Access'); \
                     [IO.File]::SetAccessControl(\"$PWD\\$n.txt\", $s); \
                     'changed' | Set-Content \"$n.said\" } catch { \
                     $_.Exception.InnerException.GetType().Name | Set-Content \"$n.said\" } }",
                    &|| {},
                );
                let text =
                    |name: &str| std::fs::read_to_string(a.game_dir.join(name)).unwrap_or_default();
                let said = ["old.said", "new.said"].map(|name| text(name).trim().to_owned());
                let written = text("old.txt").contains("more") && text("new.txt").contains("new");
                let edits = ["old.txt", "new.txt"].map(|name| {
                    let path = a.game_dir.join(name);
                    std::fs::write(&path, "the player's").is_ok()
                        && std::fs::remove_file(&path).is_ok()
                });
                println!("entries check | {kind} | the game: {said:?} | written: {written}");
                println!("entries check | {kind} | the player edits and deletes: {edits:?}");
                let _ = std::fs::remove_dir_all(&base);
                assert_eq!(said, ["UnauthorizedAccessException"; 2], "{kind}");
                assert!(written && edits == [true, true], "{kind}");
            }
        }

        /// A data folder outside the player's own folder takes what its drive gives:
        /// under `C:\`, Authenticated Users may change everything. The data folder's
        /// deny keeps the rest of it shut to the account all the same.
        #[test]
        #[ignore = "needs Windows, an administrator and LAUNCHER_GAME_STARTER naming game-start.exe"]
        #[allow(clippy::print_stdout)]
        fn a_data_folder_open_to_every_user_stays_shut_but_for_the_games_places() {
            let mut root = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
            root.push("\\");
            let base = PathBuf::from(root).join("launcher-open-data-check");
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("the check's data folder");
            let opened = Command::new(r"C:\Windows\System32\icacls.exe")
                .arg(&base)
                .args(["/grant", "*S-1-5-11:(OI)(CI)M", "/q"])
                .status()
                .expect("icacls runs");
            assert!(
                opened.success(),
                "Authenticated Users may change the data folder"
            );
            let data = real(&base);
            let a = folders(&data, "a", "1");
            let other = data.join("instances").join("other").join("game");
            let downloads = data.join("downloads").join("job");
            for folder in [&other, &downloads] {
                std::fs::create_dir_all(folder).expect("a folder of the check");
            }
            std::fs::write(other.join("options.txt"), "x").expect("a file of the check");
            std::fs::write(downloads.join("library.jar"), "x").expect("a file of the check");
            // The mod store's file, linked into A's mods as the store links it.
            let store = data.join("shared").join("content").join("ab");
            std::fs::create_dir_all(&store).expect("a folder of the check");
            std::fs::create_dir_all(a.game_dir.join("mods")).expect("a folder of the check");
            let stored = store.join("abcdef");
            let linked = a.game_dir.join("mods").join("linked.jar");
            std::fs::write(&stored, "x").expect("a file of the check");
            std::fs::hard_link(&stored, &linked).expect("a link of the check");
            let player = win::current_user_sid().expect("the player's SID");
            let (game, no_network) = win::names_for(&player);
            let (_, secret) =
                ready(&[game.as_str(), no_network.as_str()], &game).expect("the accounts");
            let (game_a, _) = start(&a).expect("A is closed in");
            let (options, library) = (other.join("options.txt"), downloads.join("library.jar"));
            let asks = [
                (other.as_path(), win::LIST),
                (other.as_path(), win::ADD_FILE),
                (options.as_path(), win::LIST),
                (downloads.as_path(), win::LIST),
                (downloads.as_path(), win::ADD_FILE),
                (library.as_path(), win::LIST),
                // Write the linked file, or its attributes (which a new link needs).
                (linked.as_path(), win::ADD_FILE),
                (linked.as_path(), 0x0100),
                (a.game_dir.as_path(), win::ADD_FILE),
            ];
            let rights = win::rights(&game, secret.expose(), &asks).expect("a rights answer");
            if let Ok(out) = Command::new(r"C:\Windows\System32\icacls.exe")
                .arg(&linked)
                .output()
            {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    if line.contains("Mandatory Label") {
                        println!("open data check | linked store file | {}", line.trim());
                    }
                }
            }
            end(game_a);
            let _ = std::fs::remove_dir_all(&base);
            assert_eq!(
                rights,
                [false, false, false, false, false, false, false, false, true],
                "another installation, the downloads and a shared file stay shut, A's own \
                 folder opens"
            );
            println!("open data check | another installation and the downloads stay shut | ok");
            println!("open data check | a file linked from the store cannot be written | ok");
        }

        #[test]
        #[ignore = "needs Windows, an administrator and LAUNCHER_GAME_STARTER naming game-start.exe"]
        #[allow(clippy::print_stdout)]
        fn an_ended_games_grants_go_back_and_a_running_ones_stay() {
            let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
                .join("launcher-ledger-check");
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("the check's data folder");
            let data = real(&base);
            let a = folders(&data, "a", "1");
            let a_again = folders(&data, "a", "2");
            let b = folders(&data, "b", "1");
            let c = folders(&data, "c", "1");
            let player = win::current_user_sid().expect("the player's SID");
            let (game, no_network) = win::names_for(&player);
            let (_, secret) =
                ready(&[game.as_str(), no_network.as_str()], &game).expect("the accounts");
            let writable = |path: &Path| {
                win::rights(&game, secret.expose(), &[(path, win::ADD_FILE)])
                    .and_then(|r| r.first().copied())
                    .expect("a rights answer")
            };
            // Far shorter than the launcher's longest hold: once the starter has it, the
            // launcher's own is gone.
            let wait = Duration::from_secs(5);

            let (mut game_a, hold_a) = start(&a).expect("A is closed in");
            std::thread::sleep(wait);
            assert!(game_a.try_wait().expect("asked").is_none(), "game A runs");
            assert!(held(&hold_a), "A's starter keeps its hold open");
            println!("ledger check | A's starter keeps its hold open | ok");

            assert!(start(&b).is_none(), "B is not closed in beside running A");
            assert!(
                !writable(&b.game_dir),
                "B's folder stays shut to the account"
            );
            assert!(writable(&a.game_dir), "A keeps its grants while it runs");
            println!("ledger check | another installation is refused beside running A | ok");

            let (game_a_again, _) =
                start(&a_again).expect("a second start of A's installation is closed in");
            println!("ledger check | a second start of A's installation runs beside it | ok");

            // A hosted world's server beside running A: its own account, its own folder.
            let world = |name: &str| {
                let server_dir = data.join("worlds").join(name).join("server");
                std::fs::create_dir_all(&server_dir).expect("a server folder");
                // Written as `worlds::world` writes it: this account's alone.
                crate::storage::atomic::write_private(
                    &server_dir.join("server.properties"),
                    b"rcon.password=x",
                )
                .expect("the server's properties");
                Folders {
                    own: vec![server_dir.clone()],
                    shared: vec![data.join("shared").join("libraries")],
                    game_dir: server_dir.clone(),
                    run_dir: server_dir,
                    data: data.clone(),
                    java: PathBuf::from(r"C:\Windows\System32\PING.EXE"),
                    server: true,
                }
            };
            let (w1, w2) = (world("w1"), world("w2"));
            let (server_1, _) = start(&w1).expect("a hosted server is closed in beside A");
            let server_name = win::server_name_for(&player);
            let (_, server_secret) =
                ready(&[server_name.as_str()], &server_name).expect("the servers' account");
            let server_writes = |path: &Path| {
                win::rights(
                    &server_name,
                    server_secret.expose(),
                    &[(path, win::ADD_FILE)],
                )
                .and_then(|r| r.first().copied())
                .expect("a rights answer")
            };
            assert!(
                server_writes(&w1.game_dir),
                "the server writes its own folder"
            );
            assert!(
                server_writes(&w1.game_dir.join("server.properties")),
                "and rewrites its private properties"
            );
            assert!(
                !writable(&w1.game_dir.join("server.properties")),
                "which stay shut to games"
            );
            assert!(
                !server_writes(&a.game_dir),
                "A's folder stays shut to the server"
            );
            assert!(
                !writable(&w1.game_dir),
                "the server's folder stays shut to games"
            );
            println!("ledger check | a hosted server and game A keep to their own folders | ok");
            assert!(
                start(&w2).is_none(),
                "a second hosted server is not closed in beside one"
            );
            println!("ledger check | a second hosted server is refused beside one | ok");
            end(server_1);

            end(game_a);
            end(game_a_again);
            std::thread::sleep(wait);
            assert!(
                !held(&hold_a),
                "A's hold is free once A ended, long before the launcher's longest hold"
            );
            let (game_c, _) = start(&c).expect("C is closed in once A ended");
            assert!(!writable(&a.game_dir), "A's grants went back");
            assert!(!writable(&a.run_dir), "A's run's grants went back");
            assert!(writable(&c.game_dir), "C has its own");
            println!("ledger check | C's start took ended A's grants back | ok");

            end(game_c);
            // The grants stay for the probe's profile lines; leaving takes them back.
            let _ = std::fs::remove_dir_all(&base);
        }
    }
}

#[cfg(windows)]
pub use imp::{from_command_line, leave, players_game};

/// The game's start and the administrator's run exist only on Windows.
#[cfg(not(windows))]
pub fn from_command_line(_args: &[String]) -> Option<i32> {
    None
}

/// Nothing of the sandbox stays outside the data folder on other systems.
#[cfg(not(windows))]
pub fn leave(_data: Option<&Path>) -> (u32, u32) {
    (0, 0)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    use super::*;

    pub(super) fn apply(
        command: std::process::Command,
        _offline: bool,
        _folders: &Folders,
    ) -> (std::process::Command, Applied) {
        (command, Applied::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hosted world's server keeps its folder, so it could leave a /tmp the next start
    /// cannot remove: the rights it took away are given back, links in it are not
    /// followed, and a /tmp that still cannot be made refuses the start.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_tmp_the_game_broke_is_cleared_or_the_start_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("keep"), "x").unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o500)).unwrap();
        let tmp = dir.path().join("server/tmp");
        std::fs::create_dir_all(tmp.join("locked")).unwrap();
        std::fs::write(tmp.join("locked/file"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, tmp.join("link")).unwrap();
        std::fs::set_permissions(tmp.join("locked"), std::fs::Permissions::from_mode(0o500))
            .unwrap();
        assert!(imp::clear_tmp(&tmp));
        assert!(!tmp.exists());
        let mode = std::fs::metadata(&outside).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o500, "a link's target keeps its rights");
        assert!(outside.join("keep").exists());
        // A file in its place goes too.
        std::fs::write(&tmp, "x").unwrap();
        assert!(imp::clear_tmp(&tmp));
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o700)).unwrap();
        // Where the walls work, a /tmp that cannot be made is no start.
        let gone = dir.path().join("gone");
        let folders = Folders {
            own: vec![],
            shared: vec![],
            game_dir: gone.clone(),
            run_dir: gone.join("run"),
            data: dir.path().to_path_buf(),
            java: PathBuf::from("/bin/true"),
            server: true,
        };
        let (_, applied) = imp::apply(std::process::Command::new("/bin/true"), false, &folders);
        if game_sandbox::walls::work() {
            assert_eq!(applied, Applied::Refused);
        }
    }

    /// A `java` that is a link (`~/.local/bin/java`) opens the Java it leads to.
    #[cfg(unix)]
    #[test]
    fn a_linked_java_opens_the_home_it_leads_to() {
        let root = tempfile::tempdir().unwrap();
        let jdk = root.path().join("opt/jdk-21");
        std::fs::create_dir_all(jdk.join("bin")).unwrap();
        std::fs::write(jdk.join("bin/java"), "").unwrap();
        let bin = root.path().join("home/.local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink(jdk.join("bin/java"), bin.join("java")).unwrap();
        let data = root.path().join("home/.local/share/launcher");
        let game = data.join("instances/a");
        let run = data.join("runs/1");
        for d in [&game, &run] {
            std::fs::create_dir_all(d).unwrap();
        }
        let roots = Roots {
            data,
            shared: Vec::new(),
        };
        let folders = Folders::for_game(&game, &run, &bin.join("java"), &[], &roots);
        let jdk = std::fs::canonicalize(&jdk).unwrap();
        assert!(folders.shared.contains(&jdk), "{:?}", folders.shared);
        // The link's own folder above holds the data folder: never opened.
        let local = std::fs::canonicalize(root.path().join("home/.local")).unwrap();
        assert!(!folders.shared.contains(&local));
    }

    /// Only a real Java home opens for starting programs (macOS): never a system folder a
    /// wrapper or a linked Java lies in, never a folder above the game's own.
    #[cfg(unix)]
    #[test]
    fn only_a_real_java_home_may_start_programs() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("runtimes/java-21");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::create_dir_all(home.join("lib/server")).unwrap();
        std::fs::write(home.join("bin/java"), b"").unwrap();
        std::fs::write(home.join("lib/server/libjvm.dylib"), b"").unwrap();
        let game = root.path().join("instances/a");
        std::fs::create_dir_all(&game).unwrap();
        let own = [game.clone()];
        assert_eq!(
            java_home_to_run(&home.join("bin/java"), &own),
            Some(real(&home))
        );
        // A link to Java, as `/usr/local/bin/java` is: its real home.
        let linked = root.path().join("linked/bin");
        std::fs::create_dir_all(&linked).unwrap();
        std::os::unix::fs::symlink(home.join("bin/java"), linked.join("java")).unwrap();
        assert_eq!(
            java_home_to_run(&linked.join("java"), &own),
            Some(real(&home))
        );
        // A folder with a `bin` but no JVM.
        let fake = root.path().join("fake");
        std::fs::create_dir_all(fake.join("bin")).unwrap();
        std::fs::write(fake.join("bin/java"), b"").unwrap();
        assert_eq!(java_home_to_run(&fake.join("bin/java"), &own), None);
        // A "Java home" that holds the game's own folder.
        let above = root.path().join("instances");
        std::fs::create_dir_all(above.join("bin")).unwrap();
        std::fs::create_dir_all(above.join("lib/server")).unwrap();
        std::fs::write(above.join("lib/server/libjvm.dylib"), b"").unwrap();
        assert_eq!(java_home_to_run(&above.join("bin/java"), &own), None);
        // System folders: a wrapper in /usr/bin, a program in /bin, Java at the root.
        // (A Java linked into /usr/bin from a real Java home counts as that home.)
        for java in ["/usr/bin/env", "/bin/sh", "/java", "java"] {
            assert_eq!(java_home_to_run(Path::new(java), &own), None, "{java}");
        }
    }

    /// Every folder where the launcher makes a file with several names is one the start
    /// looks at (`LINKED_FOLDERS`, and worlds' `datapacks`): a copied installation links
    /// only in its own list's folders, the mod store only in its own, old games' assets
    /// only in `resources`. Nothing else makes hard links into a game folder: the imports
    /// from other launchers, the move between devices and the data
    /// folder's move copy or rename, and Java's archives link only inside their own
    /// runtime folder (`runtime::extract`), which the game reads only. A new
    /// `fs::hard_link` into a game folder belongs in this list.
    #[test]
    fn every_folder_the_launcher_links_in_is_looked_at() {
        for folder in crate::duplicate::LINKED_FOLDERS
            .iter()
            .chain(crate::mods::depot::SHARED_FOLDERS)
        {
            assert!(LINKED_FOLDERS.contains(folder), "{folder}");
        }
        assert!(LINKED_FOLDERS.contains(&"resources"));
        let game = tempfile::tempdir().unwrap();
        for file in [
            "mods/a.jar",
            "resourcepacks/b.zip",
            "shaderpacks/c.zip",
            "resources/sound/d.ogg",
            "saves/World/datapacks/e.zip",
            "config/f.toml",
            "options.txt",
        ] {
            let path = game.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "x").unwrap();
        }
        let mut found: Vec<String> = linked_files(game.path())
            .unwrap()
            .iter()
            .map(|p| {
                p.strip_prefix(game.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                "mods/a.jar",
                "resourcepacks/b.zip",
                "resources/sound/d.ogg",
                "saves/World/datapacks/e.zip",
                "shaderpacks/c.zip"
            ]
        );
        // The store shares nothing outside those folders.
        for path in ["config/f.jar", "a.jar", "saves/World/region/r.zip"] {
            assert!(!crate::mods::depot::shareable(path), "{path}");
        }
        // A folder the game linked elsewhere is not walked.
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join("other.jar"), "x").unwrap();
            std::fs::remove_dir_all(game.path().join("mods")).unwrap();
            std::os::unix::fs::symlink(outside.path(), game.path().join("mods")).unwrap();
            std::fs::remove_dir_all(game.path().join("saves")).unwrap();
            std::os::unix::fs::symlink(outside.path(), game.path().join("saves")).unwrap();
            let found = linked_files(game.path()).unwrap();
            assert!(found.iter().all(|p| !p.ends_with("other.jar")), "{found:?}");
            assert_eq!(found.len(), 3, "{found:?}");
        }
    }

    /// A game that fills its worlds with files, or folders deep enough, past what is
    /// looked at gets no start: its shared files would go unchecked. The launcher's own
    /// folders are looked at first.
    #[test]
    fn a_place_too_big_to_look_through_fails_the_check() {
        let game = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(game.path().join("mods")).unwrap();
        std::fs::write(game.path().join("mods/a.jar"), "x").unwrap();
        let junk = game.path().join("saves/w/datapacks/junk");
        std::fs::create_dir_all(&junk).unwrap();
        for i in 0..MAX_LINKED_FILES {
            std::fs::write(junk.join(i.to_string()), "").unwrap();
        }
        assert!(linked_files(game.path()).is_none());
        let (found, whole) = walk_linked(game.path());
        assert!(!whole);
        assert!(
            found.iter().any(|p| p.ends_with("mods/a.jar")),
            "mods/ first"
        );
        #[cfg(unix)]
        assert!(!unshare(&[game.path().to_path_buf()]));
        std::fs::remove_dir_all(&junk).unwrap();
        assert!(linked_files(game.path()).is_some());
        let mut deep = game.path().join("saves/w/datapacks");
        for _ in 0..=MAX_LINKED_DEPTH {
            deep.push("d");
        }
        std::fs::create_dir_all(&deep).unwrap();
        assert!(linked_files(game.path()).is_none());
        // Empty folders count too.
        std::fs::remove_dir_all(game.path().join("saves")).unwrap();
        let empty = game.path().join("saves/w/datapacks/empty");
        std::fs::create_dir_all(&empty).unwrap();
        for i in 0..MAX_LINKED_ENTRIES {
            std::fs::create_dir(empty.join(i.to_string())).unwrap();
        }
        assert!(linked_files(game.path()).is_none());
        std::fs::remove_dir(empty.join("0")).unwrap();
        std::fs::remove_dir(empty.join("1")).unwrap();
        std::fs::remove_dir(empty.join("2")).unwrap();
        assert!(linked_files(game.path()).is_some());
    }

    /// A game in the sandbox may leave a file with two names as long as a name can be;
    /// the next start still gives each its own copy, so the start is never refused or
    /// made without the sandbox by it.
    #[cfg(unix)]
    #[test]
    fn a_shared_file_with_the_longest_names_is_unshared() {
        use std::os::unix::fs::MetadataExt;
        let game = tempfile::tempdir().unwrap();
        let mods = game.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        let first = mods.join(format!("{}.jar", "a".repeat(251)));
        let second = mods.join(format!("{}.jar", "b".repeat(251)));
        std::fs::write(&first, "x").unwrap();
        std::fs::hard_link(&first, &second).unwrap();
        assert!(unshare(&[game.path().to_path_buf()]));
        for file in [&first, &second] {
            let meta = std::fs::symlink_metadata(file).unwrap();
            assert_eq!(meta.nlink(), 1, "{}", file.display());
            assert_eq!(std::fs::read(file).unwrap(), b"x");
        }
        assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 2);
    }

    /// A base the game replaced with a link, or one with a link below it, is never a
    /// plain way; a base not made yet is.
    #[cfg(unix)]
    #[test]
    fn a_linked_base_is_not_a_plain_way() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        assert!(plain_way(&game, Path::new("saves/x")));
        std::fs::create_dir_all(game.join("saves")).unwrap();
        assert!(plain_way(&game, Path::new("saves/x")));
        std::os::unix::fs::symlink(outside.path(), game.join("mods")).unwrap();
        assert!(!plain_way(&game, Path::new("mods/x")));
        std::fs::remove_dir_all(&game).unwrap();
        std::os::unix::fs::symlink(outside.path(), &game).unwrap();
        assert!(!plain_way(&game, Path::new("saves/x")));
    }

    /// A start the sandbox refuses is neither closed in nor counted as started.
    #[test]
    fn a_refused_start_is_not_closed_in() {
        assert!(!Applied::Refused.closed());
        assert!(Applied::Refused.words().contains("does not start"));
    }

    #[test]
    fn only_the_players_choices_are_written() {
        assert_eq!(serde_json::to_string(&Record::default()).unwrap(), "{}");
        let on = Record {
            on: true,
            offline: false,
        };
        assert_eq!(serde_json::to_string(&on).unwrap(), r#"{"on":true}"#);
        let read: Record = serde_json::from_str(r#"{"offline":true,"junk":1}"#).unwrap();
        assert!(read.offline && !read.on);
        // From the days it was on by default: off now, as every installation is.
        let old: Record = serde_json::from_str(r#"{"off":false}"#).unwrap();
        assert!(!old.on);
    }

    #[test]
    fn an_argument_names_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let jar = dir.path().join("a.jar");
        std::fs::write(&jar, "x").unwrap();
        let sep = if cfg!(windows) { ';' } else { ':' };
        let cp = format!("{}{sep}/no/such.jar", jar.display());
        assert_eq!(arg_paths(&cp), vec![jar.clone()]);
        assert_eq!(
            arg_paths(&format!("-javaagent:{}=opts", jar.display())),
            vec![jar.clone()]
        );
        assert_eq!(
            arg_paths(&format!("-Djava.library.path={}", dir.path().display())),
            vec![dir.path().to_path_buf()]
        );
        assert!(arg_paths("-Xmx2G").is_empty());
    }

    #[test]
    fn only_the_launchers_own_places_are_shared() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let game = data.join("instances/a/game");
        let other = data.join("instances/b/game");
        let run = data.join("instances/a/runs/1");
        let libs = data.join("shared/libraries/x");
        let java = data.join("runtimes/j/bin/java");
        let outside = root.path().join("home/Documents");
        for d in [&game, &other, &run, &libs, java.parent().unwrap(), &outside] {
            std::fs::create_dir_all(d).unwrap();
        }
        for f in [
            libs.join("a.jar"),
            data.join("java-trust.jks"),
            data.join("accounts.json"),
            other.join("options.txt"),
            outside.join("secret.txt"),
            java.clone(),
        ] {
            std::fs::write(f, "x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, game.join("screenshots")).unwrap();
        let roots = Roots {
            data: data.clone(),
            shared: vec![data.join("shared"), data.join("runtimes")],
        };
        let args = [
            format!("-cp={}", libs.join("a.jar").display()),
            format!(
                "-Djavax.net.ssl.trustStore={}",
                data.join("java-trust.jks").display()
            ),
            format!("-Dx={}", outside.join("secret.txt").display()),
            format!("-Dy={}", other.join("options.txt").display()),
            format!("-Dz={}", data.join("shared").display()),
            // A pack's arguments may name any place: other stores and the launcher's
            // own files stay closed.
            format!("-Dw={}", data.join("shared/mc-friends/x").display()),
            format!("-Dv={}", data.join("accounts.json").display()),
            "--assetsDir".into(),
            data.display().to_string(),
        ];
        let folders = Folders::for_game(&game, &run, &java, &args, &roots);
        assert_eq!(folders.own, vec![game.clone(), run.clone()]);
        let mut shared = folders.shared.clone();
        shared.sort();
        let mut want = vec![
            real(&data.join("runtimes/j")),
            real(&data.join("shared/libraries")),
            real(&data.join("java-trust.jks")),
        ];
        want.sort();
        assert_eq!(shared, want);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_game_reaches_its_own_folders_only() {
        if support() == Support::None {
            return;
        }
        // Not under /tmp, which games may use; on macOS in the home folder, which the
        // sandbox closes.
        let base = if cfg!(target_os = "macos") {
            PathBuf::from(std::env::var("HOME").unwrap())
        } else {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        };
        let root = tempfile::tempdir_in(base).unwrap();
        let game = root.path().join("instances/a/.minecraft");
        let other = root.path().join("instances/b/.minecraft");
        let run = root.path().join("runs/1");
        let libs = root.path().join("shared/libraries");
        for d in [&game, &other, &run, &libs] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(other.join("options.txt"), "x\n").unwrap();
        std::fs::write(libs.join("lib.jar"), "x\n").unwrap();
        let roots = Roots {
            data: root.path().to_path_buf(),
            shared: vec![root.path().join("shared")],
        };
        let folders = Folders::for_game(
            &game,
            &run,
            Path::new("/usr/bin/sh"),
            &[format!("-cp={}", libs.join("lib.jar").display())],
            &roots,
        );
        let run_sh = |script: String| {
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", &script])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let on = Record {
                on: true,
                offline: false,
            };
            let (mut c, applied) = apply(c, on, &folders);
            assert!(applied.closed());
            c.status().unwrap().success()
        };
        assert!(run_sh(format!("echo x > {}/options.txt", game.display())));
        assert!(run_sh(format!("read x < {}/lib.jar", libs.display())));
        // On Linux Java reads its own /proc (its limits, maps, open files); inside the
        // walls it is the game's own and shows none of the player's other processes.
        // macOS has no /proc.
        #[cfg(target_os = "linux")]
        assert!(run_sh("read x < /proc/self/status".into()));
        #[cfg(target_os = "linux")]
        if game_sandbox::walls::work() {
            let outside = std::process::id();
            assert!(run_sh(format!("! test -e /proc/{outside}")));
        }
        // Its own /tmp takes files and folders: Java's hsperfdata and attach socket,
        // libraries unpacked there. Where the walls cannot be made (a runner that
        // refuses user namespaces) it is the real /tmp, which outlives the test: a
        // folder of its own, removed again.
        assert!(run_sh(
            "d=/tmp/launcher-sandbox-test.$$ && mkdir \"$d\" && echo y > \"$d/file\" && rm -r \"$d\""
                .into()
        ));
        // Shared memory is made and removed (`shm_open`): sound, Wayland, drivers.
        #[cfg(target_os = "linux")]
        if Path::new("/dev/shm").is_dir() {
            assert!(run_sh(
                "f=/dev/shm/launcher-sandbox-test.$$ && : > \"$f\" && rm \"$f\"".into()
            ));
        }
        // A file the launcher linked into the game's folder becomes the game's own copy
        // at the start; the game cannot link a library in itself.
        let linked = game.join("mods/linked.jar");
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::hard_link(libs.join("lib.jar"), &linked).unwrap();
        assert!(run_sh(format!("echo y >> {}", linked.display())));
        assert_eq!(std::fs::read(libs.join("lib.jar")).unwrap(), b"x\n");
        assert!(!run_sh(format!(
            "ln {}/lib.jar {}/x.jar",
            libs.display(),
            game.display()
        )));
        assert!(!game.join("x.jar").exists());
        assert!(!run_sh(format!("echo x >> {}/lib.jar", libs.display())));
        assert!(!run_sh(format!("read x < {}/options.txt", other.display())));
        let home = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
        assert!(!run_sh(format!("set -- {home}/*; test -e \"$1\"")));
        // The game never removes or replaces its own folder: a link left in its place
        // would lead the next start's rules elsewhere.
        assert!(!run_sh(format!("mv {0} {0}.old", game.display())));
        assert!(!run_sh(format!(
            "rm -rf {0} && ln -s {1} {0}",
            game.display(),
            other.display()
        )));
        assert!(std::fs::symlink_metadata(&game).unwrap().is_dir());
    }

    /// A wrapper in `/usr/bin` starts Java in the sandbox, and the profile opens
    /// no system folder for programs: `/usr/bin/env` once made all of `/usr` startable,
    /// while Java itself was refused. Needs `SANDBOX_JAVA_HOME`, like the next.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs a Java: the Sandbox on macOS workflow"]
    fn a_wrapper_in_usr_bin_starts_java_and_opens_no_system_folder() {
        let from = PathBuf::from(std::env::var("SANDBOX_JAVA_HOME").expect("SANDBOX_JAVA_HOME"));
        let root = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let runtime = root.path().join("runtimes/java");
        let game = root.path().join("instances/a/.minecraft");
        let run = root.path().join("runs/1");
        for d in [runtime.parent().unwrap(), game.as_path(), run.as_path()] {
            std::fs::create_dir_all(d).unwrap();
        }
        let copied = std::process::Command::new("/usr/bin/ditto")
            .arg(&from)
            .arg(&runtime)
            .status()
            .unwrap();
        assert!(copied.success());
        let java = runtime.join("bin/java");
        let roots = Roots {
            data: root.path().to_path_buf(),
            shared: vec![root.path().join("shared")],
        };
        let folders = Folders::for_game(&game, &run, &java, &[], &roots);
        let rules = imp::profile(false, &folders, None, Path::new("/usr/bin/env"));
        let exec = rules
            .lines()
            .find(|l| l.starts_with("(allow process-exec"))
            .unwrap();
        for system in ["/", "/usr", "/usr/bin"] {
            assert!(
                !exec.contains(&format!("(subpath \"{system}\")")),
                "{rules}"
            );
        }
        let on = Record {
            on: true,
            offline: false,
        };
        let mut c = std::process::Command::new("/usr/bin/env");
        c.arg(&java).arg("-version").current_dir(&game);
        let (mut c, applied) = apply(c, on, &folders);
        assert!(applied.closed());
        let out = c.output().unwrap();
        assert!(
            out.status.success(),
            "{:?} {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        // Another program of /usr/bin, started by the wrapper, stays shut.
        let mut c = std::process::Command::new("/usr/bin/env");
        c.arg("/usr/bin/true").current_dir(&game);
        let (mut c, _) = apply(c, on, &folders);
        assert!(!c.status().unwrap().success());
    }

    /// The macOS profile names the folders the update plugin unpacks into: read its
    /// `install_inner` again before this version changes.
    #[test]
    fn the_updaters_folders_are_the_ones_read() {
        let lock = include_str!("../Cargo.lock").replace("\r\n", "\n");
        assert!(lock.contains("name = \"tauri-plugin-updater\"\nversion = \"2.14.1\"\n"));
    }

    /// The game writes temporary files, but none of an update being unpacked beside them.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_update_being_unpacked_is_closed_to_the_game() {
        let root = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let game = root.path().join("instances/a/.minecraft");
        let run = root.path().join("runs/1");
        for d in [&game, &run] {
            std::fs::create_dir_all(d).unwrap();
        }
        let roots = Roots {
            data: root.path().to_path_buf(),
            shared: vec![root.path().join("shared")],
        };
        let folders = Folders::for_game(&game, &run, Path::new("/bin/sh"), &[], &roots);
        let temp = tempfile::tempdir().unwrap();
        let update = tempfile::Builder::new()
            .prefix("tauri_updated_app")
            .tempdir_in(temp.path())
            .unwrap();
        let file = update.path().join("Contents");
        std::fs::write(&file, "new").unwrap();
        let run_sh = |script: String| {
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", &script]).stderr(std::process::Stdio::null());
            let on = Record {
                on: true,
                offline: false,
            };
            let (mut c, applied) = apply(c, on, &folders);
            assert!(applied.closed());
            c.status().unwrap().success()
        };
        let other = temp.path().join("other");
        assert!(run_sh(format!("echo x > '{}'", other.display())));
        assert!(!run_sh(format!("echo x > '{}'", file.display())));
        assert!(!run_sh(format!(
            "echo x > '{}/more'",
            update.path().display()
        )));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
    }

    /// Of the game's own folders only our shim starts: a copy of `launchctl` (or any
    /// program the game writes) in its folders does not, the shim cannot be rewritten,
    /// and launchd takes no job from the game.
    #[cfg(target_os = "macos")]
    #[test]
    fn nothing_the_game_wrote_starts_and_launchd_takes_no_job() {
        let root = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let game = root.path().join("instances/a/.minecraft");
        let run = root.path().join("runs/1");
        for d in [&game, &run] {
            std::fs::create_dir_all(d).unwrap();
        }
        let roots = Roots {
            data: root.path().to_path_buf(),
            shared: vec![root.path().join("shared")],
        };
        let folders = Folders::for_game(&game, &run, Path::new("/bin/sh"), &[], &roots);
        let rules = imp::profile(false, &folders, None, Path::new("/bin/sh"));
        let exec = rules
            .lines()
            .find(|l| l.starts_with("(allow process-exec"))
            .unwrap();
        for own in [&game, &run] {
            assert!(
                !exec.contains(&format!("(subpath \"{}\")", real(own).display())),
                "{rules}"
            );
        }
        let marker = root.path().join("marker");
        let run_sh = |script: String| {
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", &script])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let on = Record {
                on: true,
                offline: false,
            };
            let (mut c, applied) = apply(c, on, &folders);
            assert!(applied.closed());
            c.status().unwrap().success()
        };
        // The shim runs.
        assert!(run_sh(format!(
            "{}/{}/open https://example.com/",
            run.display(),
            links::BIN
        )));
        // A copy of a system program in the game's folders does not.
        for own in [&game, &run] {
            assert!(!run_sh(format!(
                "cp /usr/bin/true {0}/t && chmod +x {0}/t && {0}/t",
                own.display()
            )));
        }
        // Nor a copy of launchctl, nor the real one, asking launchd for a job.
        let job = format!(
            "-l launcher.sandbox.test -- /usr/bin/touch {}",
            marker.display()
        );
        assert!(!run_sh(format!(
            "cp /bin/launchctl {0}/l && {0}/l submit {job}",
            run.display()
        )));
        assert!(!run_sh(format!("/bin/launchctl submit {job}")));
        std::thread::sleep(std::time::Duration::from_secs(1));
        let _ = std::process::Command::new("/bin/launchctl")
            .args(["remove", "launcher.sandbox.test"])
            .status();
        assert!(!marker.exists());
        // The game's Java can reach launchd without starting a program, so the
        // job-creation deny must refuse a request on its own: the real launchctl under a
        // profile that allows everything else is refused by the sandbox (its log names
        // job-creation for that process), and without that rule the same requests are
        // not. A CI Mac runs as a daemon outside any login session, where launchd makes no
        // job for anyone, so the log is the signal; that a job never runs is the
        // hand check in a logged-in session.
        assert!(rules.contains("(deny job-creation)"), "{rules}");
        // Each way a program asks launchd for a job: `submit`, and `bootstrap` of a job
        // file into the user's and the login session's domains. Returns whether a job ran
        // and what launchctl said, for the failure message.
        let uid = String::from_utf8(
            std::process::Command::new("/usr/bin/id")
                .arg("-u")
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned();
        let submit = |profile: &str, label: &str| {
            let marker = PathBuf::from(format!("/private/tmp/{label}.{}", std::process::id()));
            let _ = std::fs::remove_file(&marker);
            let plist = root.path().join(format!("{label}.plist"));
            std::fs::write(
                &plist,
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                     <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                     \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                     <plist version=\"1.0\"><dict>\
                     <key>Label</key><string>{label}</string>\
                     <key>ProgramArguments</key><array>\
                     <string>/usr/bin/touch</string><string>{}</string></array>\
                     <key>RunAtLoad</key><true/></dict></plist>\n",
                    marker.display()
                ),
            )
            .unwrap();
            let plist = plist.display().to_string();
            let marker_arg = marker.display().to_string();
            let ways: [Vec<String>; 3] = [
                [
                    "submit",
                    "-l",
                    label,
                    "--",
                    "/usr/bin/touch",
                    marker_arg.as_str(),
                ]
                .map(String::from)
                .to_vec(),
                vec!["bootstrap".into(), format!("user/{uid}"), plist.clone()],
                vec!["bootstrap".into(), format!("gui/{uid}"), plist.clone()],
            ];
            let mut log = String::new();
            let mut made = false;
            let mut pids = Vec::new();
            for way in &ways {
                // sandbox-exec becomes launchctl in the same process, so the pid is
                // launchctl's.
                let child = std::process::Command::new("/usr/bin/sandbox-exec")
                    .args(["-p", profile, "/bin/launchctl"])
                    .args(way)
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .unwrap();
                pids.push(child.id());
                let out = child.wait_with_output().unwrap();
                log.push_str(&format!(
                    "launchctl {}: {} {}\n",
                    way[0..2].join(" "),
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
                for _ in 0..30 {
                    if marker.exists() {
                        made = true;
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                for domain in [format!("user/{uid}"), format!("gui/{uid}")] {
                    let _ = std::process::Command::new("/bin/launchctl")
                        .args(["bootout", &format!("{domain}/{label}")])
                        .output();
                }
                let _ = std::process::Command::new("/bin/launchctl")
                    .args(["remove", label])
                    .output();
                if made {
                    break;
                }
            }
            let _ = std::fs::remove_file(&marker);
            (made, pids, log)
        };
        // The sandbox's own lines in the system log from the last minute; the test fails
        // if the log cannot be read at all, so it never passes for want of it.
        let sandbox_log = || {
            let out = std::process::Command::new("/usr/bin/log")
                .args(["show", "--last", "1m", "--style", "compact", "--predicate"])
                .arg("sender == \"Sandbox\"")
                .output()
                .unwrap();
            assert!(out.status.success(), "log show: {}", out.status);
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let refusals = |text: &str, pids: &[u32]| {
            text.lines()
                .filter(|l| {
                    l.contains("deny(1) job-creation")
                        && pids.iter().any(|p| l.contains(&format!("({p})")))
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let refused = |text: &str, pids: &[u32]| !refusals(text, pids).is_empty();
        let wait_for = |pids: &[u32]| {
            for _ in 0..20 {
                let text = sandbox_log();
                if refused(&text, pids) {
                    return (true, text);
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            (false, sandbox_log())
        };
        let (made, denied, log) = submit(
            "(version 1)(allow default)(deny job-creation)",
            "launcher.sandbox.test.denied",
        );
        assert!(
            !made,
            "launchd took a job despite (deny job-creation):\n{log}"
        );
        let (seen, text) = wait_for(&denied);
        assert!(
            text.contains("deny(1)"),
            "the system log shows no sandbox refusals at all:\n{text}"
        );
        assert!(
            seen,
            "no job-creation refusal for launchctl {denied:?}:\n{log}\n{text}"
        );
        let (_, allowed, log) = submit(
            // `(allow default)` alone still refuses job-creation (seen on the CI Mac), so the
            // control allows it by name.
            "(version 1)(allow default)(allow job-creation)",
            "launcher.sandbox.test.allowed",
        );
        std::thread::sleep(std::time::Duration::from_secs(2));
        let text = sandbox_log();
        assert!(
            !refused(&text, &allowed),
            "job-creation refused without the rule for {allowed:?} (with it: {denied:?}):\n{log}\n{}\nall job-creation lines:\n{}",
            refusals(&text, &allowed),
            text.lines()
                .filter(|l| l.contains("job-creation"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        // The shim cannot be rewritten or moved.
        assert!(!run_sh(format!(
            "echo x > {}/{}/open",
            run.display(),
            links::BIN
        )));
        assert!(!run_sh(format!(
            "mv {0}/{1} {0}/old",
            run.display(),
            links::BIN
        )));
    }

    /// Java starts in the sandbox from a runtime in the closed home folder, where the
    /// launcher keeps its runtimes: without the folders above readable as names it died
    /// at once in `os::init_system_properties_values` (signal 11). Needs
    /// `SANDBOX_JAVA_HOME`, a Java home to copy; the "Sandbox on macOS" workflow sets it.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs a Java: the Sandbox on macOS workflow"]
    fn java_starts_from_the_closed_home_folder() {
        let from = PathBuf::from(std::env::var("SANDBOX_JAVA_HOME").expect("SANDBOX_JAVA_HOME"));
        let root = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let runtime = root.path().join("runtimes/java");
        let game = root.path().join("instances/a/.minecraft");
        let run = root.path().join("runs/1");
        for d in [runtime.parent().unwrap(), game.as_path(), run.as_path()] {
            std::fs::create_dir_all(d).unwrap();
        }
        // ditto keeps the runtime's links and signatures.
        let copied = std::process::Command::new("/usr/bin/ditto")
            .arg(&from)
            .arg(&runtime)
            .status()
            .unwrap();
        assert!(copied.success());
        let java = runtime.join("bin/java");
        let roots = Roots {
            data: root.path().to_path_buf(),
            shared: vec![root.path().join("shared")],
        };
        let folders = Folders::for_game(&game, &run, &java, &[], &roots);
        // As the game starts on a Mac: on the first thread.
        for first in [&[][..], &["-XstartOnFirstThread"][..]] {
            let mut c = std::process::Command::new(&java);
            c.args(first).arg("-version").current_dir(&game);
            let on = Record {
                on: true,
                offline: false,
            };
            let (mut c, applied) = apply(c, on, &folders);
            assert!(applied.closed());
            let out = c.output().unwrap();
            assert!(
                out.status.success(),
                "{first:?}: {:?} {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    /// An `x86_64` Java runtime (used on Apple silicon for Minecraft < 1.19 through
    /// Rosetta 2) must also start cleanly under the macOS sandbox profile. Needs
    /// `SANDBOX_X64_JAVA_HOME` and Rosetta 2 installed.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "needs an x86_64 Java and Rosetta 2 on Apple silicon"]
    fn x64_java_starts_in_sandbox_through_rosetta() {
        let Ok(from) = std::env::var("SANDBOX_X64_JAVA_HOME").map(PathBuf::from) else {
            return;
        };
        assert!(
            crate::runtime::rosetta::installed(),
            "Rosetta 2 must be installed to test x86_64 Java in the sandbox"
        );
        let root = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let runtime = root.path().join("runtimes/java-x64");
        let game = root.path().join("instances/a/.minecraft");
        let run = root.path().join("runs/1");
        for d in [runtime.parent().unwrap(), game.as_path(), run.as_path()] {
            std::fs::create_dir_all(d).unwrap();
        }
        let copied = std::process::Command::new("/usr/bin/ditto")
            .arg(&from)
            .arg(&runtime)
            .status()
            .unwrap();
        assert!(copied.success());
        let java = runtime.join("bin/java");
        let roots = Roots {
            data: root.path().to_path_buf(),
            shared: vec![root.path().join("shared")],
        };
        let folders = Folders::for_game(&game, &run, &java, &[], &roots);
        let mut c = std::process::Command::new(&java);
        c.args(["-XstartOnFirstThread", "-version"])
            .current_dir(&game);
        let on = Record {
            on: true,
            offline: false,
        };
        let (mut c, applied) = apply(c, on, &folders);
        assert!(applied.closed());
        let out = c.output().unwrap();
        assert!(
            out.status.success(),
            "x86_64 java under Rosetta sandbox failed: {:?} {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// No link (on Windows, no junction either) and no file in the way from `base` down to
/// the folder that holds `relative`: `base` and each folder between is a real one, or
/// not there yet. The game may write in its own folder, and replace the folder itself,
/// so the launcher checks this before it reads, writes or deletes anything below it
/// the folders above `base` are the launcher's.
pub fn plain_way(base: &Path, relative: &Path) -> bool {
    match std::fs::symlink_metadata(base) {
        Ok(meta) if meta.is_dir() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
        _ => return false,
    }
    let mut at = base.to_path_buf();
    let parts: Vec<_> = relative.components().collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        let std::path::Component::Normal(part) = part else {
            return false;
        };
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            // `is_dir` is false for a link and for a Windows junction.
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
            _ => return false,
        }
    }
    true
}

/// The links and folders a game in the sandbox asks for: a small `xdg-open` of
/// ours, first on its `PATH`, leaves each in a file of the run's folder, and the launcher
/// opens what it allows: an `https` page, or a folder inside the game's own.
pub mod links {
    use std::path::{Path, PathBuf};

    /// Where the requests wait, for the `xdg-open` of ours.
    pub const DIR_VARIABLE: &str = "LAUNCHER_OPEN_DIR";
    /// At most this many requests are read at a time; the rest are dropped.
    pub const MAX_AT_ONCE: usize = 4;
    /// At most this many are opened in one run, so a mod cannot flood the desktop.
    pub const MAX_A_RUN: usize = 32;
    /// How often the launcher looks for requests.
    pub const EVERY: std::time::Duration = std::time::Duration::from_millis(400);
    #[cfg(unix)]
    const MAX_REQUEST: u64 = 4096;

    /// The folder of the shim in the run's folder, and the shim's names in it: on macOS
    /// the only programs the game may start from its own folders, and never rewritten
    /// by it.
    pub const BIN: &str = "open-bin";
    pub const NAMES: [&str; 2] = ["xdg-open", "open"];

    const REQUESTS: &str = "open-requests";

    pub fn requests_dir(run_dir: &Path) -> PathBuf {
        run_dir.join(REQUESTS)
    }

    /// Writes our `xdg-open` and returns the folder to put first on `PATH`.
    #[cfg(unix)]
    pub fn shim(run_dir: &Path) -> std::io::Result<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let bin = run_dir.join(BIN);
        // The game may write in `run_dir` (and a hosted world's server keeps its own):
        // nothing is written through a link it left there.
        if !super::plain_way(run_dir, &Path::new(BIN).join("x"))
            || !super::plain_way(run_dir, &Path::new(REQUESTS).join("x"))
        {
            return Err(std::io::Error::other("a link in the run's folder"));
        }
        std::fs::create_dir_all(&bin)?;
        std::fs::create_dir_all(requests_dir(run_dir))?;
        let script = "#!/bin/sh\n\
            # The game's links and folders go to the launcher.\n\
            [ -n \"$LAUNCHER_OPEN_DIR\" ] || exit 1\n\
            n=\"$(date +%s%N)-$$\"\n\
            printf '%s' \"$1\" > \"$LAUNCHER_OPEN_DIR/.$n\" && \\\n\
            mv \"$LAUNCHER_OPEN_DIR/.$n\" \"$LAUNCHER_OPEN_DIR/$n\"\n";
        for name in NAMES {
            crate::storage::plain::replace(&bin, name, script.as_bytes(), false)?;
            crate::storage::plain::open(&bin, Path::new(name))?
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?
                .set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(bin)
    }

    /// What the launcher opens for the game.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Request {
        Link(url::Url),
        Folder(PathBuf),
    }

    /// The requests waiting in the run's folder, each removed once read. Anything but an
    /// `https` address or a folder inside `game_dir` is dropped.
    ///
    /// The game may write in `run_dir`, so the requests folder is opened without
    /// following a link and everything in it is read and removed through that open
    /// folder: a link the game puts in its place, or in place of a request, never
    /// makes the launcher read or delete anything outside it. Only names of
    /// the shim's own form are touched.
    #[cfg(unix)]
    pub fn take(run_dir: &Path, game_dir: &Path) -> Vec<Request> {
        use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags};
        use std::io::Read;
        let Ok(dir) = rustix::fs::open(
            requests_dir(run_dir),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) else {
            return Vec::new();
        };
        let Ok(entries) = Dir::read_from(&dir) else {
            return Vec::new();
        };
        let mut names: Vec<std::ffi::CString> = entries
            .flatten()
            .map(|e| e.file_name().to_owned())
            .filter(|n| n.to_str().is_ok_and(request_name))
            .collect();
        names.sort();
        let mut out = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let text = (index < MAX_AT_ONCE)
                .then(|| {
                    rustix::fs::openat(
                        &dir,
                        name.as_c_str(),
                        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                        Mode::empty(),
                    )
                    .ok()
                })
                .flatten()
                .filter(|file| {
                    rustix::fs::fstat(file).is_ok_and(|s| {
                        FileType::from_raw_mode(s.st_mode) == FileType::RegularFile
                            && u64::try_from(s.st_size).is_ok_and(|n| n <= MAX_REQUEST)
                    })
                })
                .and_then(|file| {
                    let mut text = String::new();
                    std::fs::File::from(file)
                        .take(MAX_REQUEST)
                        .read_to_string(&mut text)
                        .ok()
                        .map(|_| text)
                });
            let _ = rustix::fs::unlinkat(&dir, name.as_c_str(), AtFlags::empty());
            if let Some(request) = text.and_then(|t| allowed(t.trim(), game_dir)) {
                out.push(request);
            }
        }
        out
    }

    /// No shim runs outside unix, so there is nothing to take.
    #[cfg(not(unix))]
    pub fn take(_run_dir: &Path, _game_dir: &Path) -> Vec<Request> {
        Vec::new()
    }

    #[cfg(unix)]
    /// A name our shim writes: `<time>-<pid>` (letters too, as macOS `date` leaves
    /// `%N` as written); never a hidden or half-written one.
    fn request_name(name: &str) -> bool {
        (1..=64).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }

    /// An `https` page, or a folder (as a path or a `file:` address) inside `game_dir`; a
    /// file there stands for its folder.
    pub fn allowed(text: &str, game_dir: &Path) -> Option<Request> {
        if text.is_empty() || text.chars().any(char::is_control) {
            return None;
        }
        // A Windows path such as `C:\games` reads as an address with the scheme `c`.
        let parsed = if Path::new(text).is_absolute() {
            Err(url::ParseError::RelativeUrlWithoutBase)
        } else {
            url::Url::parse(text)
        };
        let path = match parsed {
            Ok(url) if url.scheme() == "https" => {
                return (url.host_str().is_some()
                    && url.username().is_empty()
                    && url.password().is_none())
                .then_some(Request::Link(url));
            }
            Ok(url) if url.scheme() == "file" => url.to_file_path().ok()?,
            Ok(_) => return None,
            Err(_) => PathBuf::from(text),
        };
        let real = std::fs::canonicalize(&path).ok()?;
        let own = std::fs::canonicalize(game_dir).ok()?;
        // A file opens as its folder: opening the file itself would let a mod start a
        // program it wrote there, outside the sandbox.
        let folder = if real.is_dir() {
            real
        } else {
            real.parent()?.to_path_buf()
        };
        (folder.starts_with(&own) && !package(&folder)).then_some(Request::Folder(folder))
    }

    /// A folder macOS may take for a program or document package (`x.app`, on macOS any
    /// name with an extension, or one with `Contents` inside): asked to open it,
    /// LaunchServices would start what the game wrote there, outside the sandbox. The
    /// launcher only reveals folders on macOS too; this is the second wall.
    fn package(folder: &Path) -> bool {
        (cfg!(target_os = "macos") && folder.extension().is_some())
            || std::fs::symlink_metadata(folder.join("Contents")).is_ok()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_https_pages_and_own_folders_open() {
            let game = tempfile::tempdir().unwrap();
            let shots = game.path().join("screenshots");
            std::fs::create_dir(&shots).unwrap();
            let other = tempfile::tempdir().unwrap();
            assert!(matches!(
                allowed("https://minecraft.wiki/w/Creeper", game.path()),
                Some(Request::Link(_))
            ));
            for refused in [
                "http://example.com/",
                "javascript:alert(1)",
                "smb://host/share",
                "https://user:pw@example.com/",
                "file:///etc",
                "/etc",
                "../../..",
                "",
                "https://example.com/\nhttps://x",
            ] {
                assert_eq!(allowed(refused, game.path()), None, "{refused}");
            }
            assert_eq!(
                allowed(&shots.display().to_string(), game.path()),
                Some(Request::Folder(std::fs::canonicalize(&shots).unwrap()))
            );
            let file_url = url::Url::from_file_path(&shots).unwrap();
            assert!(matches!(
                allowed(file_url.as_str(), game.path()),
                Some(Request::Folder(_))
            ));
            assert_eq!(
                allowed(&other.path().display().to_string(), game.path()),
                None
            );
            // A file, such as a script a mod wrote, opens as its folder only.
            let script = shots.join("run.sh");
            std::fs::write(&script, "#!/bin/sh\n").unwrap();
            assert_eq!(
                allowed(&script.display().to_string(), game.path()),
                Some(Request::Folder(std::fs::canonicalize(&shots).unwrap()))
            );
            // A link out of the game's folder is refused where it leads.
            #[cfg(unix)]
            {
                let link = game.path().join("away");
                std::os::unix::fs::symlink(other.path(), &link).unwrap();
                assert_eq!(allowed(&link.display().to_string(), game.path()), None);
            }
            // A program the game wrote as a package, or a file inside one, never opens:
            // on macOS `open` would start it outside the sandbox.
            let app = game.path().join("x.app");
            std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            std::fs::write(app.join("Contents/Info.plist"), "<plist/>").unwrap();
            std::fs::write(app.join("run"), "#!/bin/sh\n").unwrap();
            let plain = game.path().join("plain");
            std::fs::create_dir_all(plain.join("Contents")).unwrap();
            for refused in [&app, &app.join("run"), &plain] {
                assert_eq!(
                    allowed(&refused.display().to_string(), game.path()),
                    None,
                    "{}",
                    refused.display()
                );
            }
            #[cfg(target_os = "macos")]
            {
                let bundle = game.path().join("y.bundle");
                std::fs::create_dir(&bundle).unwrap();
                assert_eq!(allowed(&bundle.display().to_string(), game.path()), None);
            }
        }

        #[cfg(unix)]
        #[test]
        fn our_xdg_open_leaves_the_request_for_the_launcher() {
            let run = tempfile::tempdir().unwrap();
            let game = tempfile::tempdir().unwrap();
            let bin = shim(run.path()).unwrap();
            for url in ["https://example.com/a?b=c d", "http://refused.example/"] {
                // Just written: a fork elsewhere may still hold it open (ETXTBSY).
                let done = crate::lifecycle::child::spawn_when_free(
                    std::process::Command::new(bin.join("xdg-open"))
                        .arg(url)
                        .env(DIR_VARIABLE, requests_dir(run.path())),
                )
                .unwrap()
                .wait()
                .unwrap();
                assert!(done.success());
            }
            let taken = take(run.path(), game.path());
            assert_eq!(taken.len(), 1);
            assert!(matches!(&taken[0], Request::Link(u) if u.host_str() == Some("example.com")));
            assert!(take(run.path(), game.path()).is_empty());
        }

        /// A link the game left as the shim's folder or as the shim is never written
        /// through.
        #[cfg(unix)]
        #[test]
        fn the_shim_is_never_written_through_a_link() {
            let run = tempfile::tempdir().unwrap();
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join("open"), "KEEP").unwrap();
            std::os::unix::fs::symlink(outside.path(), run.path().join(BIN)).unwrap();
            assert!(shim(run.path()).is_err());
            assert_eq!(
                std::fs::read_to_string(outside.path().join("open")).unwrap(),
                "KEEP"
            );
            std::fs::remove_file(run.path().join(BIN)).unwrap();
            std::fs::create_dir(run.path().join(BIN)).unwrap();
            std::os::unix::fs::symlink(
                outside.path().join("open"),
                run.path().join(BIN).join("open"),
            )
            .unwrap();
            shim(run.path()).unwrap();
            assert_eq!(
                std::fs::read_to_string(outside.path().join("open")).unwrap(),
                "KEEP"
            );
            assert!(
                std::fs::symlink_metadata(run.path().join(BIN).join("open"))
                    .unwrap()
                    .is_file()
            );
        }

        /// The game may swap its requests folder, or a request, for a link: the launcher
        /// then reads and deletes nothing where the link leads.
        #[cfg(unix)]
        #[test]
        fn a_linked_requests_folder_or_request_is_never_followed() {
            let run = tempfile::tempdir().unwrap();
            let game = tempfile::tempdir().unwrap();
            let outside = tempfile::tempdir().unwrap();
            shim(run.path()).unwrap();
            for name in ["a.png", "b.txt", "1700000000-42"] {
                std::fs::write(outside.path().join(name), "https://example.com/").unwrap();
            }
            let requests = requests_dir(run.path());
            std::fs::remove_dir(&requests).unwrap();
            std::os::unix::fs::symlink(outside.path(), &requests).unwrap();
            assert!(take(run.path(), game.path()).is_empty());
            let mut left: Vec<_> = std::fs::read_dir(outside.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            left.sort();
            assert_eq!(left, ["1700000000-42", "a.png", "b.txt"]);

            // A request that is a link: removed, the file it names is kept and unread.
            std::fs::remove_file(&requests).unwrap();
            std::fs::create_dir(&requests).unwrap();
            let target = outside.path().join("1700000000-42");
            std::os::unix::fs::symlink(&target, requests.join("1700000001-43")).unwrap();
            // Names of another form are left alone.
            std::fs::write(requests.join("other.txt"), "https://example.com/").unwrap();
            assert!(take(run.path(), game.path()).is_empty());
            assert!(target.exists());
            assert!(!requests.join("1700000001-43").exists());
            assert!(requests.join("other.txt").exists());
        }
    }
}
