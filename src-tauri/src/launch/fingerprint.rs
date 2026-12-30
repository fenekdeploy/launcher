//! What the launcher started a game with, and what changed since the last good game
//!
//!
//! Before each game the launcher writes the installation as it starts it to
//! `start.json` in the run's own logs (`runs/<run>/` in the data folder, which the game
//! cannot write): its mods (file, SHA-256, ID and version from
//! the jar, on or off), loader, Java, memory, the player's own arguments, the switches
//! that change how the game runs, resource and shader packs and the config files (path
//! and SHA-256 only: values are never read). After a good game (exit code 0, no crash, not
//! stopped, not a crash search) it becomes `last-good.json`; after a crash the two are
//! compared, so the player sees what is new since the game last worked. Launches are
//! compared, not the folder now: the game and its mods rewrite configs while they run.
//!
//! The record stays on this computer. Hashes are taken again only for a file whose size
//! or time changed since the last start (`last-start.json`), or that the content lock
//! does not know; an unchanged 300-mod folder costs a walk of its names.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::storage::models::InstanceFile;

/// The record of a run, in its run folder.
pub const START_FILE: &str = "start.json";
/// The record of the last good game, in the installation's folder.
pub const LAST_GOOD_FILE: &str = "last-good.json";
/// The record of the last start, for its hashes: kept after a crash too.
pub const LAST_START_FILE: &str = "last-start.json";

/// The record's format; another is read as no record.
const FORMAT: u32 = 1;
/// Largest record read: a bigger or broken one is no record.
const MAX_RECORD_BYTES: u64 = 2 * 1024 * 1024;
/// Most files kept of each kind, how deep `config/` is walked.
const MAX_MODS: usize = 2000;
const MAX_PACKS: usize = 500;
const MAX_CONFIGS: usize = 5000;
const MAX_DEPTH: usize = 8;
/// A file larger than this is compared by size and time only.
const MAX_HASHED: u64 = 64 * 1024 * 1024;
/// Longest name, version or argument text kept.
const MAX_TEXT: usize = 200;
const MAX_ARGS: usize = 4000;
/// Most class packages kept of one jar, for the stack of a crash.
const MAX_PACKAGES: usize = 24;
/// Most entries of a jar looked at for its packages.
const MAX_ENTRIES: usize = 20_000;
/// Most changes listed after a crash.
pub const MAX_CHANGES: usize = 200;

/// A file of the game folder: where, how big, when written and its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePrint {
    /// Relative to the game folder, `/`-separated; a mod's as when it is on.
    pub path: String,
    pub size: u64,
    /// Milliseconds since 1970.
    pub modified: i64,
    /// None for a file too large to hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// A mod in `mods/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModPrint {
    #[serde(flatten)]
    pub file: FilePrint,
    pub enabled: bool,
    /// The jar's own mod ID and version, where it has a descriptor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The catalog's title, project and version, when the launcher put it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_version: Option<String>,
    /// The Java packages of its classes (three parts at most), for a stack frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<String>,
}

impl ModPrint {
    /// What the player knows it by: the catalog's title, the mod ID, or the file.
    pub fn shown(&self) -> String {
        self.title
            .clone()
            .or_else(|| self.id.clone())
            .unwrap_or_else(|| self.file.path.trim_start_matches("mods/").to_owned())
    }
}

/// The installation as one game was started with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fingerprint {
    pub format: u32,
    pub at: DateTime<Utc>,
    pub launcher: String,
    pub game: String,
    /// `<loader> <version>`, as the installation names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub liteloader: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_java: bool,
    pub heap_mib: u32,
    /// The player's own options, as they wrote them (never what the launcher adds).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub jvm_args: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game_args: String,
    /// The switches that change how the game runs: fixed words.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub switches: BTreeMap<String, String>,
    #[serde(default)]
    pub mods: Vec<ModPrint>,
    /// Resource and shader packs (`resourcepacks/…`, `shaderpacks/…`).
    #[serde(default)]
    pub packs: Vec<FilePrint>,
    /// Files of `config/` and `defaultconfigs/`.
    #[serde(default)]
    pub configs: Vec<FilePrint>,
}

/// Facts of the installation that are not files.
pub struct Setup<'a> {
    pub launcher: &'a str,
    pub instance: &'a InstanceFile,
    pub heap_mib: u32,
    /// Jars the launcher itself keeps in `mods/` ([`super::legacy::placed_names`]).
    pub placed: Vec<String>,
}

/// Config files the launcher never reads, even for a sum: they may hold sign-ins.
fn private_config(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "account",
        "token",
        "credential",
        "password",
        "secret",
        "usercache",
        "session",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

/// Text cut to `most` characters, without control or direction characters.
fn plain(text: &str, most: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !is_direction_mark(*c))
        .take(most)
        .collect()
}

/// Marks that would turn the text around the words next to it.
pub(crate) fn is_direction_mark(c: char) -> bool {
    matches!(
        c,
        '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

fn modified_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn sha256_of(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hex::encode(hasher.finalize()))
}

/// Sums known from before: the last start's, and the content lock's.
#[derive(Default)]
struct Known {
    files: HashMap<String, FilePrint>,
    mods: HashMap<String, ModPrint>,
    lock: HashMap<String, crate::mods::content::LockedItem>,
}

impl Known {
    fn from(previous: Option<&Fingerprint>, lock: &crate::mods::content::ContentLock) -> Self {
        let mut known = Self::default();
        if let Some(previous) = previous {
            for print in previous.packs.iter().chain(&previous.configs) {
                known.files.insert(print.path.clone(), print.clone());
            }
            for print in &previous.mods {
                known.mods.insert(print.file.path.clone(), print.clone());
            }
        }
        for item in &lock.items {
            known.lock.insert(item.path.clone(), item.clone());
        }
        known
    }

    /// The print of a file, its sum taken again only when it changed.
    fn file(&self, path: &Path, relative: String, meta: &std::fs::Metadata) -> FilePrint {
        let size = meta.len();
        let modified = modified_ms(meta);
        if let Some(old) = self.files.get(&relative)
            && old.size == size
            && old.modified == modified
        {
            return old.clone();
        }
        let sha256 = if size > MAX_HASHED {
            None
        } else if let Some(item) = self.lock.get(&relative).filter(|i| i.size == size) {
            // The lock's sum holds while the file's size does: it is what the launcher
            // put in; one the player swapped for another of the same size is rare.
            Some(item.sha256.clone())
        } else {
            sha256_of(path)
        };
        FilePrint {
            path: relative,
            size,
            modified,
            sha256,
        }
    }
}

/// The jar's Java packages, three parts at most, from its class entries.
fn packages(path: &Path) -> Vec<String> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(zip) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
    for name in zip.file_names().take(MAX_ENTRIES).filter_map(Result::ok) {
        let Some(class) = name.strip_suffix(".class") else {
            continue;
        };
        if class.starts_with("META-INF/") || !class.contains('/') {
            continue;
        }
        let parts: Vec<&str> = class.split('/').collect();
        let folder = &parts[..parts.len() - 1];
        let package = folder[..folder.len().min(3)].join(".");
        if package.len() > MAX_TEXT || !plain_package(&package) {
            continue;
        }
        if !found.contains(&package) {
            found.push(package);
            if found.len() >= MAX_PACKAGES {
                break;
            }
        }
    }
    found.sort();
    found
}

fn plain_package(package: &str) -> bool {
    !package.is_empty()
        && package
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'$')
}

/// The jar's own mod: the first descriptor's first mod.
fn jar_mod(path: &Path) -> (Option<String>, Option<String>) {
    let Ok(file) = std::fs::File::open(path) else {
        return (None, None);
    };
    mod_meta::read(file)
        .into_iter()
        .find_map(|manifest| manifest.mods.into_iter().find(|m| !m.nested))
        .map_or((None, None), |m| {
            (
                Some(plain(&m.id, MAX_TEXT)),
                m.version.map(|v| plain(&v, MAX_TEXT)),
            )
        })
}

fn mods(game: &Path, known: &Known, placed: &[String]) -> Vec<ModPrint> {
    // A folder the game linked elsewhere is not listed.
    if !crate::sandbox::plain_way(game, Path::new("mods/x")) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(game.join("mods")) else {
        return Vec::new();
    };
    let mut out: Vec<ModPrint> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        if out.len() >= MAX_MODS {
            break;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // Links are not followed: a file only.
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let (on_name, enabled) = match name.strip_suffix(".disabled") {
            Some(on) => (on.to_owned(), false),
            None => (name.clone(), true),
        };
        if !(on_name.ends_with(".jar") || on_name.ends_with(".zip")) || on_name.len() > 255 {
            continue;
        }
        // The launcher's own skins mod: it puts and updates it itself at each start, after
        // this record, so it is no change of the player's.
        // The mods lwjgl3ify needs come and go with it the same way.
        if crate::skins_mod::is_ours(&on_name) || placed.contains(&on_name) {
            continue;
        }
        let relative = format!("mods/{on_name}");
        let print = known.file(&entry.path(), relative.clone(), &meta);
        let old = known
            .mods
            .get(&relative)
            // Size and time alone can miss a jar rewritten within the same millisecond
            // (a test, a fast copy); the sum, taken above, settles it.
            .filter(|old| {
                old.file.size == print.size
                    && old.file.modified == print.modified
                    && same_bytes(&old.file, &print)
            });
        let (id, version, packages) = match old {
            Some(old) => (old.id.clone(), old.version.clone(), old.packages.clone()),
            None => {
                let (id, version) = jar_mod(&entry.path());
                (id, version, packages(&entry.path()))
            }
        };
        let locked = known.lock.get(&relative).filter(|item| {
            item.size == print.size && print.sha256.as_deref() == Some(item.sha256.as_str())
        });
        out.push(ModPrint {
            file: print,
            enabled,
            id,
            version,
            title: locked.map(|i| plain(&i.title, MAX_TEXT)),
            project: locked.map(|i| plain(&i.project_id, MAX_TEXT)),
            catalog_version: locked.map(|i| plain(&i.version_id, MAX_TEXT)),
            packages,
        });
    }
    out.sort_by(|a, b| a.file.path.cmp(&b.file.path));
    out
}

/// The files of one folder of the game folder, down to [`MAX_DEPTH`].
fn files(
    game: &Path,
    folder: &str,
    known: &Known,
    deep: bool,
    most: usize,
    out: &mut Vec<FilePrint>,
) {
    // A folder the game linked elsewhere is not listed.
    if !crate::sandbox::plain_way(game, &Path::new(folder).join("x")) {
        return;
    }
    let mut stack: Vec<(PathBuf, usize)> = vec![(game.join(folder), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if out.len() >= most {
                return;
            }
            let path = entry.path();
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if meta.is_dir() {
                if deep && depth + 1 < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !meta.is_file() || private_config(&name) {
                continue;
            }
            let Ok(relative) = path.strip_prefix(game) else {
                continue;
            };
            let relative: Vec<String> = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let relative = relative.join("/");
            if relative.len() > 512 {
                continue;
            }
            out.push(known.file(&path, relative, &meta));
        }
    }
}

/// The resource and shader packs and the configs in the game folder now.
fn packs_and_configs(game: &Path, known: &Known) -> (Vec<FilePrint>, Vec<FilePrint>) {
    let mut packs = Vec::new();
    files(game, "resourcepacks", known, false, MAX_PACKS, &mut packs);
    let mut shaders = Vec::new();
    files(game, "shaderpacks", known, false, MAX_PACKS, &mut shaders);
    packs.append(&mut shaders);
    packs.sort_by(|a, b| a.path.cmp(&b.path));
    let mut configs = Vec::new();
    files(game, "config", known, true, MAX_CONFIGS, &mut configs);
    files(
        game,
        "defaultconfigs",
        known,
        true,
        MAX_CONFIGS,
        &mut configs,
    );
    configs.sort_by(|a, b| a.path.cmp(&b.path));
    (packs, configs)
}

/// The installation as it is started now.
pub fn take(
    setup: &Setup<'_>,
    game: &Path,
    previous: Option<&Fingerprint>,
    lock: &crate::mods::content::ContentLock,
) -> Fingerprint {
    let known = Known::from(previous, lock);
    let instance = setup.instance;
    let (packs, configs) = packs_and_configs(game, &known);
    let mut switches = BTreeMap::new();
    if !instance.graphics.choice.is_game() {
        switches.insert(
            "graphics".to_owned(),
            crate::console::name(&instance.graphics.choice),
        );
    }
    if instance.compat.on {
        switches.insert("compat".to_owned(), "on".to_owned());
    }
    if let Some(smooth) = &instance.smooth {
        switches.insert("smooth".to_owned(), crate::console::name(&smooth.tier));
    }
    if let Some(gamepad) = &instance.gamepad {
        switches.insert("gamepad".to_owned(), plain(&gamepad.part, MAX_TEXT));
    }
    let (java, own_java) = match (&instance.custom_java, &instance.java) {
        (Some(own), _) => (Some(own.major), true),
        (None, Some(launcher)) => (Some(launcher.major), false),
        (None, None) => (instance.java_major, false),
    };
    Fingerprint {
        format: FORMAT,
        at: Utc::now(),
        launcher: plain(setup.launcher, MAX_TEXT),
        game: plain(&instance.version_id, MAX_TEXT),
        loader: instance.loader.as_ref().map(|l| {
            plain(
                &format!("{} {}", crate::console::name(&l.kind), l.version),
                MAX_TEXT,
            )
        }),
        liteloader: instance.liteloader.as_ref().map(|v| plain(v, MAX_TEXT)),
        java,
        own_java,
        heap_mib: setup.heap_mib,
        jvm_args: plain(&instance.jvm_arguments, MAX_ARGS),
        game_args: plain(&instance.game_arguments, MAX_ARGS),
        switches,
        mods: mods(game, &known, &setup.placed),
        packs,
        configs,
    }
}

/// A record from a file: none when it is missing, too large, broken or of another format.
pub fn read(path: &Path) -> Option<Fingerprint> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_RECORD_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<Fingerprint>(&bytes)
        .ok()
        .filter(|f| f.format == FORMAT)
}

fn write(path: &Path, print: &Fingerprint) {
    if let Ok(json) = serde_json::to_vec(print)
        && json.len() as u64 <= MAX_RECORD_BYTES
    {
        let _ = crate::storage::atomic::write(path, &json);
    }
}

/// Takes the record of a game that starts now and writes it to its run folder and as
/// the last start. Never stops a launch.
pub fn before_launch(root: &crate::storage::paths::DataRoot, setup: &Setup<'_>, logs_dir: &Path) {
    let instance_dir = root.instance_dir(setup.instance.id);
    let previous = read(&instance_dir.join(LAST_START_FILE))
        .or_else(|| read(&instance_dir.join(LAST_GOOD_FILE)));
    let lock = crate::mods::content::load_lock(root, setup.instance.id);
    let print = take(
        setup,
        &root.game_dir(setup.instance.id),
        previous.as_ref(),
        &lock,
    );
    let _ = std::fs::create_dir_all(logs_dir);
    write(&logs_dir.join(START_FILE), &print);
    write(&instance_dir.join(LAST_START_FILE), &print);
}

/// The newest game started here: its run, its installation and when it started. Each start
/// is written to its run folder and as its installation's last start with one time, and
/// that ties the two; `None` once the run's logs are gone.
pub fn last_run(
    root: &crate::storage::paths::DataRoot,
) -> Option<(uuid::Uuid, crate::storage::paths::InstanceId, DateTime<Utc>)> {
    let folders = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten();
    let name = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().into_owned();
    let (instance, at) = folders(root.instances_dir())
        .filter_map(|e| name(&e).parse::<crate::storage::paths::InstanceId>().ok())
        .filter_map(|id| {
            let start = read(&root.instance_dir(id).join(LAST_START_FILE))?;
            Some((id, start.at))
        })
        .max_by_key(|(_, at)| *at)?;
    let run = folders(root.runs_dir())
        .filter_map(|e| uuid::Uuid::parse_str(&name(&e)).ok())
        .find(|run| read(&root.run_logs(*run).join(START_FILE)).is_some_and(|s| s.at == at))?;
    Some((run, instance, at))
}

/// After a good game its record is the last good one.
pub fn after_good_game(
    root: &crate::storage::paths::DataRoot,
    instance: crate::storage::paths::InstanceId,
    logs_dir: &Path,
) {
    if let Some(mut print) = read(&logs_dir.join(START_FILE)) {
        // The configs and packs as the good game left them: mods write their configs
        // while the game runs, and that is no change for the next start.
        let known = Known::from(Some(&print), &crate::mods::content::ContentLock::default());
        (print.packs, print.configs) = packs_and_configs(&root.game_dir(instance), &known);
        write(&root.instance_dir(instance).join(LAST_GOOD_FILE), &print);
    }
}

/// What a change is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    ModAdded,
    ModRemoved,
    /// Another version of the same mod.
    ModUpdated,
    /// The same file name or version, other bytes.
    ModReplaced,
    ModOn,
    ModOff,
    Loader,
    Liteloader,
    Game,
    Java,
    Memory,
    JvmArgs,
    GameArgs,
    Switch,
    PackAdded,
    PackRemoved,
    PackChanged,
    ConfigAdded,
    ConfigRemoved,
    ConfigChanged,
    Launcher,
}

impl ChangeKind {
    /// Whether a crash report may carry it: mods, loader, game and Java only.
    pub fn reported(self) -> bool {
        matches!(
            self,
            Self::ModAdded
                | Self::ModRemoved
                | Self::ModUpdated
                | Self::ModReplaced
                | Self::ModOn
                | Self::ModOff
                | Self::Loader
                | Self::Liteloader
                | Self::Game
                | Self::Java
        )
    }
}

/// One thing that is different since the last good game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub kind: ChangeKind,
    /// The mod, pack, config path or switch.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The mod ID, when the change is about a mod with one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// The mod's file as it is now (`mods/…`, as when on), for a button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The catalog's version the mod had in the last good game, when the launcher put
    /// that one in: what "Put back" installs (by the catalog's SHA-256, as an update).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<CatalogVersion>,
}

/// A version of a catalog project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogVersion {
    pub project: String,
    pub version: String,
}

impl Change {
    fn new(kind: ChangeKind, name: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
            mod_id: None,
            from: None,
            to: None,
            file: None,
            back: None,
        }
    }

    fn values(mut self, from: Option<String>, to: Option<String>) -> Self {
        self.from = from;
        self.to = to;
        self
    }
}

/// What changed since the last good game, for a crashed one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunChanges {
    /// When the last good game was started.
    pub since: DateTime<Utc>,
    /// Empty: nothing changed.
    pub items: Vec<Change>,
    /// Changes left out past [`MAX_CHANGES`].
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn mod_key(m: &ModPrint) -> String {
    m.id.clone().unwrap_or_else(|| m.file.path.clone())
}

fn version_of(m: &ModPrint) -> Option<String> {
    m.version
        .clone()
        .or_else(|| Some(m.file.path.trim_start_matches("mods/").to_owned()))
}

fn same_bytes(a: &FilePrint, b: &FilePrint) -> bool {
    match (&a.sha256, &b.sha256) {
        (Some(x), Some(y)) => x == y,
        _ => a.size == b.size && a.modified == b.modified,
    }
}

fn mod_changes(good: &[ModPrint], now: &[ModPrint], out: &mut Vec<Change>) {
    let good_by: BTreeMap<String, &ModPrint> = good.iter().map(|m| (mod_key(m), m)).collect();
    let now_by: BTreeMap<String, &ModPrint> = now.iter().map(|m| (mod_key(m), m)).collect();
    for (key, m) in &now_by {
        let mut change = match good_by.get(key) {
            None => {
                Some(Change::new(ChangeKind::ModAdded, m.shown()).values(None, m.version.clone()))
            }
            Some(old) if old.enabled != m.enabled => Some(Change::new(
                if m.enabled {
                    ChangeKind::ModOn
                } else {
                    ChangeKind::ModOff
                },
                m.shown(),
            )),
            Some(old)
                if old.version != m.version && old.version.is_some() && m.version.is_some() =>
            {
                Some(
                    Change::new(ChangeKind::ModUpdated, m.shown())
                        .values(version_of(old), version_of(m)),
                )
            }
            Some(old) if !same_bytes(&old.file, &m.file) => Some(
                Change::new(ChangeKind::ModReplaced, m.shown())
                    .values(version_of(old), version_of(m)),
            ),
            Some(_) => None,
        };
        if let Some(change) = change.as_mut() {
            change.mod_id = m.id.clone();
            change.file = Some(m.file.path.clone());
            if matches!(
                change.kind,
                ChangeKind::ModUpdated | ChangeKind::ModReplaced
            ) && let Some(old) = good_by.get(key)
                && let (Some(project), Some(version)) = (&old.project, &old.catalog_version)
            {
                change.back = Some(CatalogVersion {
                    project: project.clone(),
                    version: version.clone(),
                });
            }
            out.push(change.clone());
        }
    }
    for (key, old) in &good_by {
        if !now_by.contains_key(key) {
            let mut change =
                Change::new(ChangeKind::ModRemoved, old.shown()).values(old.version.clone(), None);
            change.mod_id = old.id.clone();
            out.push(change);
        }
    }
}

fn file_changes(
    good: &[FilePrint],
    now: &[FilePrint],
    (added, removed, changed): (ChangeKind, ChangeKind, ChangeKind),
    out: &mut Vec<Change>,
) {
    let good_by: BTreeMap<&str, &FilePrint> = good.iter().map(|f| (f.path.as_str(), f)).collect();
    let now_by: BTreeMap<&str, &FilePrint> = now.iter().map(|f| (f.path.as_str(), f)).collect();
    for (path, file) in &now_by {
        match good_by.get(path) {
            None => out.push(Change::new(added, *path)),
            Some(old) if !same_bytes(old, file) => out.push(Change::new(changed, *path)),
            Some(_) => {}
        }
    }
    for path in good_by.keys() {
        if !now_by.contains_key(path) {
            out.push(Change::new(removed, *path));
        }
    }
}

fn differs<T: PartialEq + ToString>(
    kind: ChangeKind,
    name: &str,
    good: &Option<T>,
    now: &Option<T>,
    out: &mut Vec<Change>,
) {
    if good != now {
        out.push(Change::new(kind, name).values(
            good.as_ref().map(ToString::to_string),
            now.as_ref().map(ToString::to_string),
        ));
    }
}

/// What is different in `now` from the last good game, most telling first: mods, the
/// loader and the game, Java and memory, the player's options and switches, packs,
/// configs, and the launcher last.
pub fn compare(good: &Fingerprint, now: &Fingerprint) -> RunChanges {
    let mut items = Vec::new();
    mod_changes(&good.mods, &now.mods, &mut items);
    differs(
        ChangeKind::Loader,
        "loader",
        &good.loader,
        &now.loader,
        &mut items,
    );
    differs(
        ChangeKind::Liteloader,
        "liteloader",
        &good.liteloader,
        &now.liteloader,
        &mut items,
    );
    differs(
        ChangeKind::Game,
        "game",
        &Some(good.game.clone()),
        &Some(now.game.clone()),
        &mut items,
    );
    if good.java != now.java || good.own_java != now.own_java {
        // Whose Java it was and is: `launcher>own`. Only the launcher's can be put back.
        let whose = |own: bool| if own { "own" } else { "launcher" };
        let mut change = Change::new(
            ChangeKind::Java,
            format!("{}>{}", whose(good.own_java), whose(now.own_java)),
        );
        change.from = good.java.map(|j| j.to_string());
        change.to = now.java.map(|j| j.to_string());
        items.push(change);
    }
    differs(
        ChangeKind::Memory,
        "memory",
        &Some(good.heap_mib),
        &Some(now.heap_mib),
        &mut items,
    );
    if good.jvm_args != now.jvm_args {
        items.push(Change::new(ChangeKind::JvmArgs, "jvm"));
    }
    if good.game_args != now.game_args {
        items.push(Change::new(ChangeKind::GameArgs, "game"));
    }
    let names: std::collections::BTreeSet<&String> =
        good.switches.keys().chain(now.switches.keys()).collect();
    for name in names {
        differs(
            ChangeKind::Switch,
            name,
            &good.switches.get(name).cloned(),
            &now.switches.get(name).cloned(),
            &mut items,
        );
    }
    file_changes(
        &good.packs,
        &now.packs,
        (
            ChangeKind::PackAdded,
            ChangeKind::PackRemoved,
            ChangeKind::PackChanged,
        ),
        &mut items,
    );
    file_changes(
        &good.configs,
        &now.configs,
        (
            ChangeKind::ConfigAdded,
            ChangeKind::ConfigRemoved,
            ChangeKind::ConfigChanged,
        ),
        &mut items,
    );
    if good.launcher != now.launcher {
        items.push(
            Change::new(ChangeKind::Launcher, "launcher")
                .values(Some(good.launcher.clone()), Some(now.launcher.clone())),
        );
    }
    let more = items.len().saturating_sub(MAX_CHANGES);
    items.truncate(MAX_CHANGES);
    RunChanges {
        since: good.at,
        items,
        more: u32::try_from(more).unwrap_or(u32::MAX),
    }
}

/// What changed for the crashed run whose logs are in `logs_dir`: none without both
/// records.
pub fn changes_for(
    root: &crate::storage::paths::DataRoot,
    instance: crate::storage::paths::InstanceId,
    logs_dir: &Path,
) -> Option<(RunChanges, Fingerprint)> {
    let now = read(&logs_dir.join(START_FILE))?;
    let good = read(&root.instance_dir(instance).join(LAST_GOOD_FILE))?;
    Some((compare(&good, &now), now))
}

#[cfg(test)]
#[path = "fingerprint/tests.rs"]
mod tests;
