//! The mods of a world with mods (PLAN W12).
//!
//! A world made from an installation with a mod loader keeps one generation
//! of its mods: the loader and its exact version, and every file by SHA-256
//! with the side it runs on. A generation never changes; an update makes the
//! next one. The files are copied from the installation once:
//!
//! ```text
//! worlds/<worldId>/pack/<sha256>                  each file, by its content
//! worlds/<worldId>/pack/generation-<n>.mrpack     the generation as a .mrpack
//! worlds/<worldId>/pack/room-<n>.mrpack           what guests install
//! ```
//!
//! Mods come only from the catalog: each jar in `mods/` is looked up by its
//! SHA-256, and one the catalog does not have, or holds back as harmful,
//! stops the world from being made, as does a server mod whose jar says it
//! does not start on the world's version and loader build. The player's
//! settings come along by the catalog's rules for own packs (text, no code or
//! programs, bounded in size); `options.txt`, saves, screenshots and logs
//! never do, nor the launcher's own skins mod, which every game gets at
//! launch.
//!
//! The side of a mod is read from data, never from its name: the jar's own
//! description first (`environment` of `fabric.mod.json`, of
//! `quilt.mod.json`), then the catalog's `client_side` and `server_side`, else
//! both. Before each start the server's `mods/` is made to hold exactly the
//! generation's server mods, and the host's room installation its client
//! mods; settings are written only where the folder has none yet, so what
//! the server or the player changed stays.
//!
//! Guests get the room pack: the generation's client side only, published
//! to the catalog as a room pack (never shown there) when the world is first
//! hosted with it. The world's session names its version and SHA-256, and a
//! guest installs it into their room installation like any catalog pack.
//!
//! Earlier generations stay while a backup was made with them; an update
//! and its way back are in [`super::update`].

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;
use uuid::Uuid;

use super::failure;
use super::service::SessionPack;
use super::world::WorldFile;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::{LoaderChoice, LoaderKind};
use crate::mods::content::Target;
use crate::mods::pack::{ExportChoice, gather_only, hashes_of, known_path, loader_dependency};
use crate::mods::publish::{MAX_OVERRIDE, MAX_OVERRIDES, Published, overridable};
use crate::mods::{CDN_HOST, Catalog, FILES_HOST, FindState, Project};
use crate::storage::paths::{DataRoot, InstanceId, Sha1, Sha256, WorldId};

/// Mods one world takes at most.
pub const MAX_MODS: usize = 1000;
/// Bound for a mod's own description inside its jar.
const MAX_META: u64 = 1024 * 1024;
/// Names a refusal lists before it stops.
const MAX_NAMED: usize = 20;
/// The `.mrpack` index, and the texts the catalog asks of an own pack.
const INDEX: &str = "modrinth.index.json";
const ROOM_META: &str = "catalog.json";

/// What our live test knows of each loader's servers (`World server <loader>
/// <version>`). `tested` passed it: every change runs the test for `on_every_change`,
/// the nightly run for all of `tested`. `broken` failed it, and those releases are
/// refused before anything is downloaded. Any other release from the oldest tested one
/// on is offered, so a new one waits for nobody.
const TESTED_FILE: &str = include_str!("tested.json");

#[derive(Default, Deserialize)]
struct TestedFile {
    tested: HashMap<LoaderKind, Vec<String>>,
    broken: HashMap<LoaderKind, Vec<String>>,
    #[cfg_attr(not(test), allow(dead_code))]
    on_every_change: HashMap<LoaderKind, Vec<String>>,
}

fn tested_file() -> &'static TestedFile {
    // Its tests read it; were it broken, no release would be offered.
    static FILE: std::sync::LazyLock<TestedFile> =
        std::sync::LazyLock::new(|| serde_json::from_str(TESTED_FILE).unwrap_or_default());
    &FILE
}

pub(crate) fn tested_releases(kind: LoaderKind) -> Option<&'static [String]> {
    tested_file().tested.get(&kind).map(Vec::as_slice)
}

/// A release's number, such as 1.21.1; a snapshot has another form.
fn is_release(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether worlds with this loader are offered for this release: from the oldest tested
/// one on, except those known not to work. Snapshots never: loaders and mods rarely
/// follow them. A debug build (the live test, never a release) may be told with
/// `LAUNCHER_WORLDS_ANY_RELEASE=1` to take any release: that is the nightly check of a
/// release that is broken now.
pub fn offered(kind: LoaderKind, minecraft: &str) -> bool {
    if cfg!(debug_assertions)
        && std::env::var("LAUNCHER_WORLDS_ANY_RELEASE").is_ok_and(|v| v == "1")
    {
        return true;
    }
    let Some(oldest) = tested_releases(kind).and_then(<[String]>::first) else {
        return false;
    };
    is_release(minecraft)
        && crate::loader::compare_versions(minecraft, oldest) != std::cmp::Ordering::Less
        && !tested_file()
            .broken
            .get(&kind)
            .is_some_and(|releases| releases.iter().any(|r| r == minecraft))
}

/// Refuses a loader that no world with friends runs.
pub fn check_loader(loader: &LoaderChoice) -> LauncherResult<()> {
    loader.validate()?;
    if loader.kind == LoaderKind::OptiFine {
        return Err(LauncherError::invalid_input(
            "OptiFine doesn’t have a server version. A world with mods needs Fabric, Quilt, Forge or NeoForge.",
        ));
    }
    Ok(())
}

/// Refuses a loader or release whose server does not run with mods.
pub fn check_supported(loader: &LoaderChoice, minecraft: &str) -> LauncherResult<()> {
    check_loader(loader)?;
    if !offered(loader.kind, minecraft) {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "Worlds with {loader} mods aren’t available for Minecraft {version} yet.",
            crate::error::params([
                ("loader", loader.kind.name().into()),
                ("version", minecraft.into()),
            ]),
        ));
    }
    Ok(())
}

/// Where a file runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Client,
    Server,
    Both,
}

impl Side {
    pub fn on_server(self) -> bool {
        self != Self::Client
    }

    pub fn on_client(self) -> bool {
        self != Self::Server
    }
}

/// What told a file's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideFrom {
    /// The mod's own description in its jar.
    Jar,
    /// The catalog's `client_side` and `server_side`.
    Catalog,
    /// Nothing said: both sides.
    Default,
    /// Said to be the client's, but a mod on the server needs it to start.
    Needed,
}

/// One file of a generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackFile {
    /// Relative to the game folder: `mods/<name>.jar`, or a setting such as
    /// `config/<name>`.
    pub path: String,
    pub sha1: Sha1,
    pub sha256: Sha256,
    pub sha512: String,
    pub size: u64,
    pub side: Side,
    pub side_from: SideFrom,
    /// The catalog's project and version of a mod.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    /// The project's title and the version's number as the catalog showed
    /// them when the generation was made; none in older generations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_number: Option<String>,
}

impl PackFile {
    pub fn is_mod(&self) -> bool {
        mod_name(&self.path).is_some()
    }
}

/// One generation of a world's mods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldPack {
    /// 1 for the first; each update adds one.
    pub generation: u32,
    pub loader: LoaderChoice,
    pub files: Vec<PackFile>,
    pub made_at: DateTime<Utc>,
    /// The generation's `.mrpack`, once written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_sha256: Option<Sha256>,
    /// The loader's server manifest, pinned when the server is installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_manifest: Option<Sha1>,
    /// The room pack in the catalog, once published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<RoomPack>,
    /// The installation it was made from, offered again for an update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<InstanceId>,
}

/// A generation's room pack as the catalog keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomPack {
    pub version: String,
    pub sha256: Sha256,
}

impl WorldPack {
    pub fn mods(&self) -> impl Iterator<Item = &PackFile> {
        self.files.iter().filter(|f| f.is_mod())
    }

    pub fn archive_name(&self) -> String {
        format!("generation-{}.mrpack", self.generation)
    }

    pub fn room_archive_name(&self) -> String {
        format!("room-{}.mrpack", self.generation)
    }
}

/// The name of a mod jar at `mods/<name>.jar`, the only place loaders read
/// them from.
fn mod_name(path: &str) -> Option<&str> {
    let name = path.strip_prefix("mods/")?;
    (!name.contains('/') && name.to_ascii_lowercase().ends_with(".jar")).then_some(name)
}

/// A setting a generation takes: in a folder, by the catalog's rules for own
/// packs; never the player's saves or the look of their game.
pub(super) fn setting(path: &str) -> bool {
    let top = path.split('/').next().unwrap_or_default();
    path.contains('/')
        && !matches!(top, "saves" | "resourcepacks" | "shaderpacks")
        && overridable(path)
}

/// Whether a generation may hold this path: a mod jar or a setting.
fn allowed(path: &str) -> bool {
    known_path(path) && (mod_name(path).is_some() || setting(path))
}

/// What a mod's jar says about its side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JarSide {
    /// It states it: `client`, `server` (Fabric) or `dedicated_server` (Quilt), or
    /// top-level `clientSideOnly = true` in Forge/NeoForge `mods.toml`.
    Stated(Side),
    /// It holds what a server needs, whatever its author or the catalog calls it:
    /// blocks or data of its own (`assets/<mod>/blockstates`, recipes, loot tables
    /// or world generation under `data/<mod>/`; Modrinth lists Qrafty's Jungle
    /// Villages, all world generation, as client-only). A catalog that calls it the
    /// server's alone still wins; one that calls it the client's does not. Mixins
    /// are no such sign: client mods often list screen mixins as common ones.
    OnServer,
    /// A Fabric or Quilt mod whose only code is a `client` entrypoint and mixins
    /// kept for the client: the client's, unless the catalog says otherwise or a server mod
    /// needs it (Athena declares `*` and holds only client code, yet CobbleFurnies
    /// does not start on a server without it).
    ClientCode,
}

/// The side a mod's jar shows ([`JarSide`]); `None` when it says nothing. Only
/// the archive's directory and its small descriptions are read, under a
/// millisecond a jar. `file` is the jar as opened once, never by its name again.
pub fn jar_side(file: fs::File) -> Option<JarSide> {
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let quilt = meta_json(&mut zip, "quilt.mod.json");
    let fabric = if quilt.is_none() {
        meta_json(&mut zip, "fabric.mod.json")
    } else {
        None
    };
    let environment = match (&quilt, &fabric) {
        (Some(quilt), _) => quilt["minecraft"]["environment"].as_str(),
        (None, Some(fabric)) => fabric["environment"].as_str(),
        (None, None) => None,
    };
    match environment {
        Some("client") => return Some(JarSide::Stated(Side::Client)),
        Some("server" | "dedicated_server") => return Some(JarSide::Stated(Side::Server)),
        _ => {}
    }
    if quilt.is_none() && fabric.is_none() {
        for toml_path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            if let Some(text) = meta_text(&mut zip, toml_path)
                && toml_client_side_only(&text)
            {
                return Some(JarSide::Stated(Side::Client));
            }
        }
    }
    let names: Vec<String> = zip
        .file_names()
        .take(MAX_SIDE_ENTRIES)
        .filter_map(|name| name.ok().map(std::borrow::Cow::into_owned))
        .collect();
    if names.iter().any(|name| own_content(name)) {
        return Some(JarSide::OnServer);
    }
    // Fabric and Quilt name their code: entrypoints and mixin configs. A `main`
    // entrypoint alone says little: client mods such as Sodium Dynamic Lights
    // start one too, and would stop a server that lacks what they need.
    let description = quilt
        .as_ref()
        .map(|q| &q["quilt_loader"])
        .or(fabric.as_ref())?;
    let mut common_mixins = false;
    let configs = quilt
        .as_ref()
        .map(|q| &q["mixin"])
        .or(fabric.as_ref().map(|f| &f["mixins"]));
    for config in configs
        .into_iter()
        .flat_map(mixin_configs)
        .take(MAX_MIXIN_CONFIGS)
    {
        match config {
            (_, Some(env)) if env == "client" => {}
            (_, Some(_)) => common_mixins = true,
            (name, None) => {
                let Some(config) = meta_json(&mut zip, &name) else {
                    // Unread: it may hold anything.
                    common_mixins = true;
                    continue;
                };
                let listed = |key: &str| config[key].as_array().is_some_and(|a| !a.is_empty());
                common_mixins |= listed("mixins") || listed("server");
            }
        }
    }
    if common_mixins {
        // Maybe server code, maybe a screen mixin listed as common: says nothing.
        return None;
    }
    let entrypoints = description["entrypoints"].as_object();
    let has = |key: &str| entrypoints.is_some_and(|e| e.contains_key(key));
    // Quilt names them `client_init`, `init` and `server_init`.
    let client = has("client") || has("client_init");
    let other = ["main", "server", "init", "server_init"]
        .into_iter()
        .any(has);
    (client && !other).then_some(JarSide::ClientCode)
}

/// A small text file of a jar, at most [`MAX_META`] bytes.
fn meta_text(zip: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    let entry = zip.by_name(name).ok()?;
    if entry.size() > MAX_META {
        return None;
    }
    let mut out = String::new();
    entry.take(MAX_META).read_to_string(&mut out).ok()?;
    Some(out)
}

fn meta_json(zip: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<Value> {
    mod_meta::json::read(&meta_text(zip, name)?)
}

/// How many entries of a jar's directory the side check looks at.
const MAX_SIDE_ENTRIES: usize = 100_000;
/// How many mixin configs of a jar the side check reads.
const MAX_MIXIN_CONFIGS: usize = 32;

/// A mixin config a Fabric or Quilt description names, with the environment it
/// gives it: a name alone, or `{"config": …, "environment": …}`; a list or one.
fn mixin_configs(value: &Value) -> Vec<(String, Option<String>)> {
    let one = |v: &Value| match v {
        Value::String(name) => Some((name.clone(), None)),
        Value::Object(o) => Some((
            o.get("config")?.as_str()?.to_owned(),
            o.get("environment")
                .and_then(Value::as_str)
                .map(str::to_owned),
        )),
        _ => None,
    };
    match value {
        Value::Array(list) => list.iter().filter_map(one).collect(),
        other => one(other).into_iter().collect(),
    }
}

/// Whether a jar entry is a block or data of the mod's own: blockstates under
/// `assets/<ns>/`, recipes, loot tables or world generation under `data/<ns>/`,
/// for any namespace but Minecraft's own and the shared tags (`c`, `forge`,
/// `neoforge`, `fabric`), which a mod may fill without registering anything.
fn own_content(name: &str) -> bool {
    let mut parts = name.split('/');
    let (Some(top), Some(ns), Some(kind)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if parts.next().is_none_or(str::is_empty)
        || matches!(ns, "minecraft" | "c" | "forge" | "neoforge" | "fabric")
    {
        return false;
    }
    match top {
        "assets" => kind == "blockstates",
        "data" => matches!(
            kind,
            "recipe" | "recipes" | "loot_table" | "loot_tables" | "worldgen" | "dimension"
        ),
        _ => false,
    }
}

/// Whether a Forge/NeoForge `mods.toml` declares top-level `clientSideOnly = true`.
fn toml_client_side_only(text: &str) -> bool {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') {
            break;
        }
        if let Some((key, value)) = trimmed.split_once('=') {
            let key = key.trim().trim_matches(['"', '\'']);
            if key == "clientSideOnly" {
                let value = value.split_once('#').map_or(value, |(v, _)| v).trim();
                return value == "true";
            }
        }
    }
    false
}

/// The side the catalog gives a project, when it knows.
pub fn catalog_side(project: &Project) -> Option<Side> {
    let runs = |s: &str| match s {
        "required" | "optional" => Some(true),
        "unsupported" => Some(false),
        _ => None,
    };
    match (runs(&project.client_side), runs(&project.server_side)) {
        (Some(true), Some(true)) => Some(Side::Both),
        (Some(true) | None, Some(false)) => Some(Side::Client),
        (Some(false), Some(true) | None) => Some(Side::Server),
        _ => None,
    }
}

/// A file a world would take from an installation.
struct Candidate {
    path: String,
    full: PathBuf,
    size: u64,
    sha1: String,
    sha512: String,
    sha256: String,
    jar_side: Option<JarSide>,
}

fn disk(error: &std::io::Error) -> LauncherError {
    LauncherError::from_io(error, "Copying the world's mods")
}

/// The installation's mods and settings (blocking).
fn candidates(game: &Path) -> LauncherResult<Vec<Candidate>> {
    let mut out = Vec::new();
    let (mut mods, mut settings_bytes) = (0usize, 0u64);
    // Only what a world takes counts toward the bounds: a mod may unpack tens of
    // thousands of files into a folder of its own under `mods/`.
    for g in gather_only(game, ExportChoice::default(), &allowed)? {
        if let Some(name) = mod_name(&g.path) {
            if crate::skins_mod::is_ours(name) {
                continue;
            }
            mods += 1;
            if mods > MAX_MODS {
                return Err(LauncherError::invalid_input(
                    "A world can have at most 1000 mods.",
                ));
            }
            let (sha1, sha512, sha256) = match g.hashes {
                Some(hashes) => hashes,
                None => g.hashes_now().map_err(|e| disk(&e))?,
            };
            out.push(Candidate {
                // Opened again as it is now, through no link and never
                // waiting on a pipe the game left.
                jar_side: crate::storage::plain::open_found(&g.full, &g.path)
                    .ok()
                    .flatten()
                    .and_then(jar_side),
                path: g.path,
                full: g.full,
                size: g.size,
                sha1,
                sha512,
                sha256,
            });
        } else if allowed(&g.path)
            && g.size <= MAX_OVERRIDE
            && settings_bytes + g.size <= MAX_OVERRIDES
        {
            settings_bytes += g.size;
            let (sha1, sha512, sha256) = g.hashes_now().map_err(|e| disk(&e))?;
            out.push(Candidate {
                jar_side: None,
                path: g.path,
                full: g.full,
                size: g.size,
                sha1,
                sha512,
                sha256,
            });
        }
    }
    Ok(out)
}

/// A generation made from an installation, with where its files are now.
pub struct Built {
    pub pack: WorldPack,
    pub(super) sources: Vec<PathBuf>,
}

impl Built {
    /// Where each file of the generation is now, in the order of its files.
    pub fn sources(&self) -> &[PathBuf] {
        &self.sources
    }
}

fn named(names: &[&str]) -> String {
    let mut list: Vec<&str> = names.iter().copied().take(MAX_NAMED).collect();
    if names.len() > MAX_NAMED {
        list.push("…");
    }
    list.join(", ")
}

/// Publishes a room pack's archive to the catalog, as a new version of the
/// world's room pack when it has one.
pub type PublishRoom = Box<
    dyn FnOnce(
            PathBuf,
            Option<String>,
        ) -> crate::install::service::BoxFuture<'static, LauncherResult<Published>>
        + Send,
>;

/// The room pack of a world with mods, published once per generation; what
/// its sessions name. None for a world without mods.
pub async fn publish_room(
    root: &DataRoot,
    world_id: WorldId,
    publish: PublishRoom,
) -> LauncherResult<Option<SessionPack>> {
    let world = super::world::load(root, world_id)?;
    let Some(generation) = world.pack.clone() else {
        return Ok(None);
    };
    if let Some(room) = &generation.room {
        return Ok(Some(SessionPack {
            version: room.version.clone(),
            sha256: room.sha256.to_string(),
            mods: Some(room_mods(&generation)),
        }));
    }
    let (archive, sha256) = {
        let (root, world, generation) = (root.clone(), world.clone(), generation.clone());
        tokio::task::spawn_blocking(move || room_archive(&root, &world, &generation))
            .await
            .map_err(|_| LauncherError::internal("Couldn’t save the world’s mod pack."))??
    };
    let published = publish(archive.clone(), world.room_pack.clone()).await;
    let _ = fs::remove_file(&archive);
    let (project, version) = match published? {
        Published::Published {
            project_id,
            version_id,
            ..
        } => (project_id, version_id),
        Published::Refused { paths, .. } | Published::OwnRefused { paths, .. } => {
            return Err(refused_by_catalog(&paths));
        }
        // Only a co-author's update to a code is ever behind.
        Published::Behind { .. } => return Err(refused_by_catalog(&[])),
    };
    let mut world = super::world::load(root, world_id)?;
    let Some(now) = world
        .pack
        .as_mut()
        .filter(|p| p.generation == generation.generation)
    else {
        return Err(LauncherError::new(
            ErrorCode::AppBusy,
            "The world's mods changed while they were being sent. Open the world again.",
        ));
    };
    now.room = Some(RoomPack {
        version: version.clone(),
        sha256: sha256.clone(),
    });
    world.room_pack = Some(project);
    super::world::save(root, &world)?;
    Ok(Some(SessionPack {
        version,
        sha256: sha256.to_string(),
        mods: Some(room_mods(&generation)),
    }))
}

/// The mods of a generation its room pack holds: those a guest installs.
pub(crate) fn room_mods(pack: &WorldPack) -> u32 {
    let mods = pack.mods().filter(|f| Archive::Room.holds(f)).count();
    u32::try_from(mods).unwrap_or(u32::MAX)
}

/// A mod of a world, as its room page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldMod {
    /// The catalog's title, or the jar's name without `.jar`.
    pub name: String,
    /// The catalog's version number, or the version the jar gives.
    pub version: Option<String>,
    pub project_id: Option<String>,
    /// Where it runs: guests install the client's.
    pub side: Side,
    /// Turned off on the server by the owner.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// The mods of a world's current generation, by name; none for a world
/// without mods. Reads the jars of mods the catalog gave no number for
/// (blocking).
pub fn world_mods(root: &DataRoot, world: &WorldFile) -> Vec<WorldMod> {
    let Some(pack) = &world.pack else {
        return Vec::new();
    };
    let dir = root.world_pack_dir(world.id);
    let mut mods: Vec<WorldMod> = pack
        .mods()
        .map(|f| {
            let jar = mod_name(&f.path).unwrap_or(&f.path);
            WorldMod {
                name: f.title.clone().unwrap_or_else(|| {
                    let stem = jar.len().saturating_sub(".jar".len());
                    jar.get(..stem).unwrap_or(jar).to_owned()
                }),
                version: f
                    .version_number
                    .clone()
                    .or_else(|| jar_version(&dir.join(f.sha256.as_str()))),
                project_id: f.project_id.clone(),
                side: f.side,
                off: mod_name(&f.path).is_some_and(|n| world.server_off.iter().any(|o| o == n)),
            }
        })
        .collect();
    mods.sort_by_key(|m| m.name.to_lowercase());
    mods
}

/// The file name in `mods/` of the world's server-only mod `name`, named as
/// [`world_mods`] or a crash report names it.
pub fn server_only_jar(world: &WorldFile, name: &str) -> Option<String> {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let wanted = plain(name);
    if wanted.is_empty() {
        return None;
    }
    world.pack.as_ref()?.mods().find_map(|f| {
        let jar = mod_name(&f.path)?;
        let stem = jar
            .get(..jar.len().saturating_sub(".jar".len()))
            .unwrap_or(jar);
        let named = f.title.as_deref().map(plain) == Some(wanted.clone()) || plain(stem) == wanted;
        (f.side == Side::Server && named).then(|| jar.to_owned())
    })
}

/// Whether every name in `off` is a server-only jar of `pack`, each once: what
/// a received world may keep turned off on its server.
pub fn server_off_fits(pack: Option<&WorldPack>, off: &[String]) -> bool {
    if off.is_empty() {
        return true;
    }
    let Some(pack) = pack else {
        return false;
    };
    let jars: HashSet<&str> = pack
        .mods()
        .filter(|f| f.side == Side::Server)
        .filter_map(|f| mod_name(&f.path))
        .collect();
    let mut seen = HashSet::with_capacity(off.len());
    off.len() <= jars.len()
        && off
            .iter()
            .all(|o| jars.contains(o.as_str()) && seen.insert(o.as_str()))
}

/// The version a jar gives its own mod, the first one it describes.
fn jar_version(jar: &Path) -> Option<String> {
    let manifests = mod_meta::read(std::io::BufReader::new(fs::File::open(jar).ok()?));
    manifests
        .iter()
        .flat_map(|m| &m.mods)
        .find(|m| !m.nested)
        .and_then(|m| m.version.clone())
}

/// What a guest agrees to before the room's mods are installed: mods are
/// programs that run on their computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomConsent {
    /// The room pack, to send back with the player's yes.
    pub sha256: String,
    pub mods: u32,
    /// Mods this installation does not have yet, their names and bytes.
    pub new_mods: u32,
    pub names: Vec<String>,
    pub bytes: u64,
}

/// Names a consent lists before it stops.
const CONSENT_NAMES: usize = 30;

/// What a guest's room installation needs for the room pack `pack`, which
/// the catalog describes as `info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomStep {
    /// It holds this pack already.
    Installed,
    /// The player's word first: mods the installation does not have yet.
    Ask(RoomConsent),
    /// Installing it: the player agreed to this pack, or it brings no mod
    /// they have not agreed to before.
    Install,
}

/// The agreement holds for one pack: an update with new mods asks again,
/// one that only drops or keeps mods (or changes settings) does not.
pub fn room_step(
    info: &crate::mods::pack::PackInfo,
    installed: Option<&crate::mods::pack::PackLock>,
    pack: &SessionPack,
    accept: Option<&str>,
) -> RoomStep {
    if installed.is_some_and(|p| p.version_id == pack.version) {
        return RoomStep::Installed;
    }
    let had: HashSet<&str> = installed
        .iter()
        .flat_map(|p| p.files.iter())
        .map(|e| e.sha256.as_str())
        .collect();
    let new_mods: Vec<&crate::mods::pack::PackFile> = info
        .files
        .iter()
        .filter(|f| f.path.starts_with("mods/"))
        .filter(|f| f.sha256.as_deref().is_none_or(|s| !had.contains(s)))
        .collect();
    if new_mods.is_empty() || accept == Some(pack.sha256.as_str()) {
        return RoomStep::Install;
    }
    let mut names: Vec<String> = new_mods
        .iter()
        .filter_map(|f| f.path.rsplit('/').next())
        .map(str::to_owned)
        .collect();
    names.sort_unstable_by_key(|n| n.to_lowercase());
    names.truncate(CONSENT_NAMES);
    RoomStep::Ask(RoomConsent {
        sha256: pack.sha256.clone(),
        mods: info.mods,
        new_mods: u32::try_from(new_mods.len()).unwrap_or(u32::MAX),
        names,
        bytes: new_mods.iter().map(|f| f.size).sum(),
    })
}

/// The catalog refused the room pack for these files: they were taken out
/// of the catalog or held back since the world was made.
pub fn refused_by_catalog(paths: &[String]) -> LauncherError {
    let names: Vec<&str> = paths
        .iter()
        .map(|p| p.rsplit('/').next().unwrap_or(p))
        .collect();
    LauncherError::templated(
        ErrorCode::InvalidInput,
        "The catalog no longer accepts these world files: {files}. Friends can’t install the world’s mods until the world is remade without them.",
        crate::error::params([("files", named(&names).into())]),
    )
}

/// What the catalog says of an installation's mod jars.
struct Looked {
    found: Vec<Candidate>,
    known: HashMap<String, crate::mods::Found>,
    /// Jars the catalog holds back as harmful, by name.
    harmful: Vec<String>,
    /// Jars the catalog does not have, or holds until they are checked.
    missing: Vec<MissingMod>,
}

/// Where a mod the catalog lacks stands on its way there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingState {
    Searching,
    /// Found: its project is being added, or its files checked.
    Checking,
    /// In the catalog now.
    Ready,
    NotFound,
    /// The player passed it to friends, and the check of its file refused it.
    Refused,
}

/// A mod jar the catalog did not have when the installation was looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MissingMod {
    pub name: String,
    pub state: MissingState,
    /// The player passed it to friends with the world ([`super::pass`]): it is asked once.
    pub passed: bool,
    #[serde(skip)]
    sha1: String,
    #[serde(skip)]
    pub(super) sha256: String,
    /// Its own description says it runs on one side only: guests of a player's own game
    /// do not need it.
    #[serde(skip)]
    one_sided: bool,
}

impl MissingMod {
    /// More may still change: the catalog has it on the way.
    pub fn on_the_way(&self) -> bool {
        matches!(self.state, MissingState::Searching | MissingState::Checking)
    }

    /// Nowhere to be found, and the player can still pass it to friends.
    pub fn to_pass(&self) -> bool {
        self.state == MissingState::NotFound && !self.passed
    }

    /// Nothing more will happen to it by itself.
    pub fn stopped(&self) -> bool {
        matches!(self.state, MissingState::NotFound | MissingState::Refused)
    }

    #[cfg(test)]
    pub fn of(name: &str, state: MissingState) -> Self {
        Self {
            name: name.to_owned(),
            state,
            passed: false,
            sha1: "0".repeat(40),
            sha256: "0".repeat(64),
            one_sided: false,
        }
    }
}

/// Why no pack was built: mods the catalog lacks, or anything else.
#[derive(Debug)]
pub enum Unbuilt {
    Missing(Vec<MissingMod>),
    Failed(LauncherError),
}

impl From<LauncherError> for Unbuilt {
    fn from(error: LauncherError) -> Self {
        Self::Failed(error)
    }
}

impl From<Unbuilt> for LauncherError {
    fn from(why: Unbuilt) -> Self {
        match why {
            Unbuilt::Missing(missing) => not_in_catalog(&missing),
            Unbuilt::Failed(error) => error,
        }
    }
}

fn not_in_catalog(missing: &[MissingMod]) -> LauncherError {
    let names: Vec<&str> = missing.iter().map(|m| m.name.as_str()).collect();
    LauncherError::templated(
        ErrorCode::InvalidInput,
        "These mods are not in the catalog: {files}. Add them with a link on the Mods tab, or remove them from the installation.",
        crate::error::params([("files", named(&names).into())]),
    )
}

fn harmful_mods(files: &[&str]) -> LauncherError {
    LauncherError::templated(
        ErrorCode::InvalidInput,
        "The catalog blocks these mods as harmful: {files}. Remove them from the installation.",
        crate::error::params([("files", named(files).into())]),
    )
}

/// The refusal of mods whose check ended badly while a world waited for them. `harmful`
/// holds the SHA-1 of files the catalog holds back.
pub fn found_harmful(missing: &[MissingMod], harmful: &HashSet<String>) -> Option<LauncherError> {
    let bad: Vec<&str> = missing
        .iter()
        .filter(|m| harmful.contains(&m.sha1))
        .map(|m| m.name.as_str())
        .collect();
    (!bad.is_empty()).then(|| harmful_mods(&bad))
}

/// The installation was read anew: what the player did with the same files stays.
pub fn remember(before: &[MissingMod], now: &mut [MissingMod]) {
    for one in now {
        if let Some(old) = before.iter().find(|m| m.passed && m.sha256 == one.sha256) {
            one.passed = true;
            if old.state == MissingState::Refused && one.state == MissingState::NotFound {
                one.state = MissingState::Refused;
            }
        }
    }
}

/// Looks at mods on their way to the catalog again, without reading the jars again. Offline
/// or refused, they stay as they were.
pub async fn look_again<C: Catalog>(catalog: &C, missing: &mut [MissingMod]) {
    let hashes: Vec<String> = missing
        .iter()
        .filter(|m| m.on_the_way())
        .map(|m| m.sha256.clone())
        .collect();
    let mut here: HashMap<String, bool> = HashMap::new();
    for chunk in hashes.chunks(200) {
        let Ok(found) = catalog.lookup(chunk).await else {
            return;
        };
        here.extend(
            found
                .into_iter()
                .map(|f| (f.hash.to_ascii_lowercase(), f.held)),
        );
    }
    let unseen = missing
        .iter()
        .filter(|m| m.on_the_way() && !here.contains_key(&m.sha256))
        .map(|m| m.sha1.clone());
    let looks = crate::mods::look_for(catalog, unseen).await;
    for one in missing.iter_mut().filter(|m| m.on_the_way()) {
        one.state = match here.get(&one.sha256) {
            Some(false) => MissingState::Ready,
            Some(true) => MissingState::Checking,
            None => match looks.get(&one.sha1) {
                Some(look) => look_state(*look),
                None => one.state,
            },
        };
    }
}

/// The state of a file the catalog's own list does not have yet.
fn look_state(look: FindState) -> MissingState {
    match look {
        // Its project is there; this very file follows.
        FindState::Known | FindState::Found => MissingState::Checking,
        FindState::Searching => MissingState::Searching,
        FindState::No => MissingState::NotFound,
    }
}

/// Reads the installation in `game` and looks its mod jars up in the catalog
/// by SHA-256. `harmful` holds the SHA-1 of files the catalog holds back.
async fn look_up<C: Catalog>(
    catalog: &C,
    harmful: &HashSet<String>,
    game: &Path,
) -> LauncherResult<Looked> {
    let found = {
        let game = game.to_path_buf();
        tokio::task::spawn_blocking(move || candidates(&game))
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??
    };
    let jars: Vec<&Candidate> = found
        .iter()
        .filter(|c| mod_name(&c.path).is_some())
        .collect();
    let bad: Vec<String> = jars
        .iter()
        .filter(|c| harmful.contains(&c.sha1))
        .filter_map(|c| mod_name(&c.path))
        .map(str::to_owned)
        .collect();
    let mut known: HashMap<String, crate::mods::Found> = HashMap::new();
    let mut held: HashSet<String> = HashSet::new();
    let hashes: Vec<String> = jars.iter().map(|c| c.sha256.clone()).collect();
    for chunk in hashes.chunks(200) {
        for f in catalog.lookup(chunk).await? {
            let hash = f.hash.to_ascii_lowercase();
            if f.held {
                held.insert(hash);
            } else {
                known.insert(hash, f);
            }
        }
    }
    let unseen = jars
        .iter()
        .filter(|c| !known.contains_key(&c.sha256) && !held.contains(&c.sha256))
        .filter(|c| !harmful.contains(&c.sha1))
        .map(|c| c.sha1.clone());
    let looks = crate::mods::look_for(catalog, unseen).await;
    let mut missing: Vec<MissingMod> = jars
        .iter()
        .filter(|c| !known.contains_key(&c.sha256))
        .filter_map(|c| {
            Some(MissingMod {
                name: mod_name(&c.path)?.to_owned(),
                state: if held.contains(&c.sha256) {
                    MissingState::Checking
                } else {
                    looks
                        .get(&c.sha1)
                        .map_or(MissingState::Searching, |look| look_state(*look))
                },
                passed: false,
                sha1: c.sha1.clone(),
                sha256: c.sha256.clone(),
                one_sided: matches!(c.jar_side, Some(JarSide::Stated(_))),
            })
        })
        .collect();
    missing.sort_by_key(|m| m.name.to_lowercase());
    Ok(Looked {
        found,
        known,
        harmful: bad,
        missing,
    })
}

/// Catalog lookup of a single-player installation's mods.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SoloCheck {
    /// Jars the catalog blocks as harmful (never allowed, regardless of side).
    pub harmful: Vec<String>,
    /// Uncatalogued jars that may be required on guests (not declared
    /// client-only or server-only in their jar metadata).
    pub uncatalogued: Vec<MissingMod>,
}

/// Checks a single-player installation's mod jars against the catalog: harmful
/// jars always block opening; uncatalogued jars declared client-only or
/// server-only in their jar metadata are skipped because guests do not need
/// them to connect.
pub async fn solo_check<C: Catalog>(
    catalog: &C,
    harmful: &HashSet<String>,
    game: &Path,
) -> LauncherResult<SoloCheck> {
    let looked = look_up(catalog, harmful, game).await?;
    let mut bad = looked.harmful;
    bad.sort_unstable_by_key(|n| n.to_lowercase());
    bad.dedup();
    let mut missing = looked.missing;
    missing.retain(|m| !m.one_sided && !harmful.contains(&m.sha1));
    Ok(SoloCheck {
        harmful: bad,
        uncatalogued: missing,
    })
}

/// Returns any mod jars in `game` that the catalog blocks as harmful (used
/// even when opening a single-player world in manual-mods mode).
pub async fn solo_harmful(harmful: &HashSet<String>, game: &Path) -> LauncherResult<Vec<String>> {
    let game = game.to_path_buf();
    let found = tokio::task::spawn_blocking(move || candidates(&game))
        .await
        .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??;
    let mut bad: Vec<String> = found
        .iter()
        .filter(|c| mod_name(&c.path).is_some() && harmful.contains(&c.sha1))
        .filter_map(|c| mod_name(&c.path))
        .map(str::to_owned)
        .collect();
    bad.sort_unstable_by_key(|n| n.to_lowercase());
    bad.dedup();
    Ok(bad)
}

/// Whether a pack carries the installation's settings next to its mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settings {
    /// A world the launcher hosts: its settings folders go with it, within bounds.
    Kept,
    /// A player's own installation opened for friends: mod jars only, since its
    /// settings can hold mods' tokens, server addresses and waypoints.
    Left,
}

/// Builds the room pack for a single-player installation: skips uncatalogued
/// client-only and server-only jars, and returns `None` when no catalogued
/// client-side mod remains (so guests join without needing a room pack).
pub async fn build_solo<C: Catalog>(
    catalog: &C,
    harmful: &HashSet<String>,
    game: &Path,
    loader: &LoaderChoice,
) -> LauncherResult<Option<Built>> {
    let Looked {
        mut found,
        known,
        harmful: bad,
        missing,
    } = look_up(catalog, harmful, game).await?;
    found.retain(|c| mod_name(&c.path).is_some());
    if !bad.is_empty() {
        let bad: Vec<&str> = bad.iter().map(String::as_str).collect();
        return Err(harmful_mods(&bad));
    }
    let needed: Vec<MissingMod> = missing.into_iter().filter(|m| !m.one_sided).collect();
    if !needed.is_empty() {
        return Err(not_in_catalog(&needed));
    }
    // Drop uncatalogued client-only / server-only jars so only catalogued jars
    // enter the published room pack.
    found.retain(|c| known.contains_key(&c.sha256));
    let built = assemble(catalog, found, known, loader).await?;
    if !built.pack.files.iter().any(|f| f.side.on_client()) {
        return Ok(None);
    }
    Ok(Some(built))
}

/// The first generation of a world made from the installation in `game`,
/// which runs `loader`. `harmful` holds the SHA-1 of files the catalog
/// holds back.
pub async fn build<C: Catalog>(
    catalog: &C,
    harmful: &HashSet<String>,
    game: &Path,
    loader: &LoaderChoice,
    settings: Settings,
) -> Result<Built, Unbuilt> {
    let Looked {
        mut found,
        known,
        harmful: bad,
        missing,
    } = look_up(catalog, harmful, game).await?;
    if settings == Settings::Left {
        found.retain(|c| mod_name(&c.path).is_some());
    }
    if !bad.is_empty() {
        let bad: Vec<&str> = bad.iter().map(String::as_str).collect();
        return Err(Unbuilt::Failed(harmful_mods(&bad)));
    }
    if !missing.is_empty() {
        return Err(Unbuilt::Missing(missing));
    }
    Ok(assemble(catalog, found, known, loader).await?)
}

async fn assemble<C: Catalog>(
    catalog: &C,
    found: Vec<Candidate>,
    known: HashMap<String, crate::mods::Found>,
    loader: &LoaderChoice,
) -> LauncherResult<Built> {
    let mut projects: HashMap<String, Option<Side>> = HashMap::new();
    let mut files = Vec::with_capacity(found.len());
    let mut sources = Vec::with_capacity(found.len());
    let mut stated = Vec::with_capacity(found.len());
    for c in found {
        let found = known.get(&c.sha256).cloned();
        let catalog_said = match (c.jar_side, found.as_ref().map(|f| &f.project_id)) {
            (Some(JarSide::Stated(_)), _) | (_, None) => None,
            (_, Some(project)) => match projects.get(project) {
                Some(side) => *side,
                None => {
                    let side = catalog
                        .project(project)
                        .await
                        .ok()
                        .and_then(|p| catalog_side(&p));
                    projects.insert(project.clone(), side);
                    side
                }
            },
        };
        let (side, side_from) = match (c.jar_side, catalog_said) {
            (Some(JarSide::Stated(side)), _) => (side, SideFrom::Jar),
            (Some(JarSide::OnServer), Some(Side::Server)) => (Side::Server, SideFrom::Catalog),
            (Some(JarSide::OnServer), _) => (Side::Both, SideFrom::Jar),
            (_, Some(side)) => (side, SideFrom::Catalog),
            (Some(JarSide::ClientCode), None) => (Side::Client, SideFrom::Jar),
            (None, None) => (Side::Both, SideFrom::Default),
        };
        stated.push(matches!(c.jar_side, Some(JarSide::Stated(_))));
        files.push(PackFile {
            path: c.path,
            sha1: Sha1::parse(&c.sha1)?,
            sha256: Sha256::parse(&c.sha256)?,
            sha512: c.sha512,
            size: c.size,
            side,
            side_from,
            project_id: found.as_ref().map(|f| f.project_id.clone()),
            version_id: found.as_ref().map(|f| f.version_id.clone()),
            title: found.as_ref().and_then(|f| f.title.clone()),
            version_number: found.and_then(|f| f.version_number),
        });
        sources.push(c.full);
    }
    let read: Vec<Option<(PathBuf, String)>> = files
        .iter()
        .zip(&sources)
        .map(|(f, full)| f.is_mod().then(|| (full.clone(), f.path.clone())))
        .collect();
    // Opened again as they are now, never through a link or a pipe swapped in
    // since the walk.
    let manifests = tokio::task::spawn_blocking(move || {
        read.iter()
            .map(|found| {
                found
                    .as_ref()
                    .and_then(|(full, path)| {
                        crate::storage::plain::open_found(full, path).ok().flatten()
                    })
                    .map(|f| mod_meta::read(std::io::BufReader::new(f)))
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?;
    needed_on_server(&mut files, &manifests, &stated);
    Ok(Built {
        pack: WorldPack {
            generation: 1,
            loader: loader.clone(),
            files,
            made_at: Utc::now(),
            archive_sha256: None,
            server_manifest: None,
            room: None,
            source: None,
        },
        sources,
    })
}

/// Puts on the server too every mod a server mod needs to start, when only the
/// catalog, its client-only code or nothing called it the client's (Modrinth lists
/// Athena as client-only, and CobbleFurnies does not start on a server without it).
/// A jar that states it is the client's own (`stated`) stays so. Repeated until
/// nothing changes, for a need of a need.
fn needed_on_server(
    files: &mut [PackFile],
    manifests: &[Vec<mod_meta::Manifest>],
    stated: &[bool],
) {
    loop {
        let wanted: HashSet<&str> = files
            .iter()
            .zip(manifests)
            .filter(|(f, _)| f.side.on_server())
            .flat_map(|(_, jar)| jar.iter().flat_map(|m| m.needs.iter()))
            .filter(|need| need.side != mod_meta::Side::Client)
            .map(|need| need.id.as_str())
            .collect();
        let mut changed = false;
        for ((file, jar), stated) in files.iter_mut().zip(manifests).zip(stated) {
            if file.side == Side::Client
                && !stated
                && jar
                    .iter()
                    .flat_map(|m| m.mods.iter())
                    .any(|provided| wanted.contains(provided.id.as_str()))
            {
                file.side = Side::Both;
                file.side_from = SideFrom::Needed;
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

/// Refuses a generation whose server mods say they do not start on the
/// world's version and loader build: a mod that needs another mod the
/// world lacks, another version of the game, the loader or a mod, or that
/// does not start with a mod there. Only what the jars say for certain
/// counts: a jar that cannot be read, or a version that cannot be compared,
/// passes, and a failed start names the rest. The mod is told by the title
/// of its jar's catalog project.
pub async fn check_server<C: Catalog>(
    catalog: &C,
    built: &Built,
    minecraft: &str,
) -> LauncherResult<()> {
    let loader = &built.pack.loader;
    let target = Target {
        game: minecraft.to_owned(),
        loader: Some(loader.kind),
        loader_version: Some(loader.version.clone()),
    };
    let Some(mut setup) = target.setup() else {
        return Ok(());
    };
    setup.side = mod_meta::Side::Server;
    let jars: Vec<(String, PathBuf, Option<String>)> = built
        .pack
        .files
        .iter()
        .zip(&built.sources)
        .filter(|(f, _)| f.is_mod() && f.side.on_server())
        .map(|(f, full)| (f.path.clone(), full.clone(), f.project_id.clone()))
        .collect();
    let read = tokio::task::spawn_blocking(move || {
        jars.into_iter()
            .map(|(path, full, project)| {
                let manifests = fs::File::open(&full)
                    .map(|f| mod_meta::read(std::io::BufReader::new(f)))
                    .unwrap_or_default();
                (path, manifests, project)
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?;
    let jars: Vec<mod_meta::Jar<'_>> = read
        .iter()
        .map(|(path, manifests, _)| mod_meta::Jar {
            file: path,
            manifests,
        })
        .collect();
    let found = mod_meta::check(&setup, &jars);
    let (raw, problems): (Vec<&mod_meta::Problem>, Vec<failure::Problem>) = found
        .iter()
        .filter_map(|p| Some((p, failure::from_jars(p, setup.loader, None)?)))
        .unzip();
    let files: Vec<String> = read
        .iter()
        .filter_map(|(path, ..)| mod_name(path).map(str::to_owned))
        .collect();
    let Some(chief) = failure::chief(&problems, &files) else {
        return Ok(());
    };
    let Some(problem) = problems
        .iter()
        .position(|p| std::ptr::eq(p, chief))
        .map(|i| raw[i])
    else {
        return Ok(());
    };
    let project = jar_of(problem).and_then(|file| {
        read.iter()
            .find(|(path, ..)| path == file)
            .and_then(|(_, _, project)| project.as_deref())
    });
    let title = match project {
        Some(id) => catalog.project(id).await.ok().map(|p| p.title),
        None => None,
    };
    let told = failure::from_jars(problem, setup.loader, title.as_deref())
        .unwrap_or_else(|| chief.clone());
    let mut error = failure::explain(&told);
    error.code = ErrorCode::InvalidInput;
    Err(error)
}

/// The jar a problem of a set is about.
fn jar_of(problem: &mod_meta::Problem) -> Option<&str> {
    use mod_meta::Problem as P;
    match problem {
        P::Missing { file, .. }
        | P::Wrong { file, .. }
        | P::Breaks { file, .. }
        | P::OtherLoader { file, .. } => Some(file),
        P::Twice { .. } => None,
    }
}

fn changed() -> LauncherError {
    LauncherError::new(
        ErrorCode::HashMismatch,
        "A mod file changed while the world was being made. Try again.",
    )
}

fn damaged() -> LauncherError {
    LauncherError::new(
        ErrorCode::RepairRequired,
        "This world’s mods are damaged. Recreate the world from its installation.",
    )
}

/// Opens a file of the launcher's own (a world's store) for [`copy_verified`].
pub(super) fn open_kept(path: &Path) -> LauncherResult<fs::File> {
    fs::File::open(path).map_err(|e| disk(&e))
}

/// Opens a file the game or the server made for [`copy_verified`]: `relative`
/// (with `/`) under `base`, through no link.
pub(super) fn open_made(base: &Path, relative: &str) -> LauncherResult<fs::File> {
    crate::storage::plain::open(base, Path::new(relative))
        .map_err(|e| disk(&e))?
        .ok_or_else(changed)
}

/// Copies `source`, which should hold `size` bytes, to `to` through a temporary
/// file beside it, and keeps it only when it has this size and SHA-256. No more
/// than one byte past `size` is read.
pub(super) fn copy_verified(
    source: fs::File,
    size: u64,
    to: &Path,
    sha256: &Sha256,
) -> LauncherResult<()> {
    let parent = to.parent().ok_or_else(damaged)?;
    let temp = parent.join(format!(".world-file.tmp-{}", Uuid::new_v4().simple()));
    let result = (|| -> LauncherResult<bool> {
        let mut source = source.take(size.saturating_add(1));
        let mut target = fs::File::create_new(&temp).map_err(|e| disk(&e))?;
        let mut hasher = sha2::Sha256::new();
        let mut buffer = vec![0u8; 256 * 1024];
        let mut copied = 0u64;
        loop {
            let read = source.read(&mut buffer).map_err(|e| disk(&e))?;
            if read == 0 {
                break;
            }
            copied += read as u64;
            hasher.update(&buffer[..read]);
            target.write_all(&buffer[..read]).map_err(|e| disk(&e))?;
        }
        target.sync_all().map_err(|e| disk(&e))?;
        Ok(copied == size && hex::encode(hasher.finalize()) == sha256.as_str())
    })();
    match result {
        Ok(true) => crate::storage::atomic::rename(&temp, to).map_err(|e| {
            let _ = fs::remove_file(&temp);
            disk(&e)
        }),
        Ok(false) => {
            let _ = fs::remove_file(&temp);
            Err(changed())
        }
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

/// Whether a regular file has this size and SHA-256.
pub(super) fn holds(path: &Path, size: u64, sha256: &Sha256) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == size)
        && hashes_of(path).is_ok_and(|(_, _, sha)| sha == sha256.as_str())
}

/// Copies a built generation's files into the world and writes its
/// `.mrpack` (blocking). Returns the generation with the archive's hash.
pub fn store(root: &DataRoot, world: &WorldFile, built: Built) -> LauncherResult<WorldPack> {
    let dir = root.world_pack_dir(world.id);
    fs::create_dir_all(&dir).map_err(|e| disk(&e))?;
    for (file, source) in built.pack.files.iter().zip(&built.sources) {
        let target = dir.join(file.sha256.as_str());
        if !holds(&target, file.size, &file.sha256) {
            // As gathered: through no link the game swapped in since.
            let from = crate::storage::plain::open_found(source, &file.path)
                .map_err(|e| disk(&e))?
                .ok_or_else(changed)?;
            copy_verified(from, file.size, &target, &file.sha256)?;
        }
    }
    let mut pack = built.pack;
    pack.archive_sha256 = Some(write_archive(root, world, &pack, Archive::Generation)?);
    Ok(pack)
}

/// The `.mrpack` index of a generation: mods by their hashes from the
/// catalog's files, with the side each runs on.
pub fn index(world: &WorldFile, pack: &WorldPack) -> Value {
    index_of(&world.minecraft, &world.name, pack, Archive::Generation)
}

/// What an archive of a generation holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Archive {
    /// All of it.
    Generation,
    /// What guests install: the client side, and the texts the catalog asks
    /// of a pack.
    Room,
}

impl Archive {
    fn holds(self, file: &PackFile) -> bool {
        self == Self::Generation || file.side.on_client()
    }
}

/// Names a room pack in the catalog; never shown there.
const ROOM_TITLE: &str = "World pack";

fn index_of(minecraft: &str, title: &str, pack: &WorldPack, archive: Archive) -> Value {
    let mut dependencies = serde_json::Map::new();
    dependencies.insert("minecraft".to_owned(), minecraft.into());
    let (name, version) = loader_dependency(minecraft, &pack.loader);
    dependencies.insert(name.to_owned(), version.into());
    let env = |on: bool| if on { "required" } else { "unsupported" };
    let files: Vec<Value> = pack
        .mods()
        .filter(|f| archive.holds(f))
        .map(|f| {
            json!({
                "path": f.path,
                "hashes": { "sha1": f.sha1.as_str(), "sha512": f.sha512 },
                "env": { "client": env(f.side.on_client()), "server": env(f.side.on_server()) },
                "downloads": [
                    format!("https://{CDN_HOST}/f/{}", f.sha256.as_str()),
                    format!("https://{FILES_HOST}/f/{}", f.sha256.as_str()),
                ],
                "fileSize": f.size,
            })
        })
        .collect();
    json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": format!("generation-{}", pack.generation),
        "name": match archive {
            Archive::Generation => title,
            Archive::Room => ROOM_TITLE,
        },
        "files": files,
        "dependencies": dependencies,
    })
}

/// Writes the room pack's `.mrpack` beside the generation's files (blocking);
/// its path and SHA-256.
pub fn room_archive(
    root: &DataRoot,
    world: &WorldFile,
    pack: &WorldPack,
) -> LauncherResult<(PathBuf, Sha256)> {
    let sha256 = write_archive(root, world, pack, Archive::Room)?;
    Ok((
        root.world_pack_dir(world.id).join(pack.room_archive_name()),
        sha256,
    ))
}

/// Writes an archive of the generation beside its files; settings go into
/// `overrides/`. Returns its SHA-256.
fn write_archive(
    root: &DataRoot,
    world: &WorldFile,
    pack: &WorldPack,
    archive: Archive,
) -> LauncherResult<Sha256> {
    let dir = root.world_pack_dir(world.id);
    let to = dir.join(match archive {
        Archive::Generation => pack.archive_name(),
        Archive::Room => pack.room_archive_name(),
    });
    let index = index_of(&world.minecraft, &world.name, pack, archive);
    write_archive_at(&dir, &to, &index, pack, archive, &|f| {
        crate::storage::plain::open(&dir, Path::new(f.sha256.as_str()))
    })
}

/// The room pack of a player's own installation opened for friends,
/// written in `dir` from the installation's files (blocking); its path and
/// SHA-256.
pub fn room_archive_from(
    built: &Built,
    minecraft: &str,
    dir: &Path,
) -> LauncherResult<(PathBuf, Sha256)> {
    fs::create_dir_all(dir).map_err(|e| disk(&e))?;
    let sources: HashMap<&str, &PathBuf> = built
        .pack
        .files
        .iter()
        .map(|f| f.path.as_str())
        .zip(&built.sources)
        .collect();
    let to = dir.join(format!(".room-{}.mrpack", Uuid::new_v4().simple()));
    let index = index_of(minecraft, ROOM_TITLE, &built.pack, Archive::Room);
    // As gathered: through no link the game swapped in since.
    let sha256 = write_archive_at(
        dir,
        &to,
        &index,
        &built.pack,
        Archive::Room,
        &|f| match sources.get(f.path.as_str()) {
            Some(full) => crate::storage::plain::open_found(full, &f.path),
            None => Ok(None),
        },
    )?;
    Ok((to, sha256))
}

/// Writes an archive to `to` through a temporary file in `dir`; `source`
/// opens each setting's file.
fn write_archive_at(
    dir: &Path,
    to: &Path,
    index: &Value,
    pack: &WorldPack,
    archive: Archive,
    source: &dyn Fn(&PackFile) -> std::io::Result<Option<fs::File>>,
) -> LauncherResult<Sha256> {
    let zipped = |_| LauncherError::internal("Couldn’t save the world’s mod pack.");
    let temp = dir.join(format!(".archive.tmp-{}", Uuid::new_v4().simple()));
    let result = (|| -> LauncherResult<()> {
        let file = fs::File::create_new(&temp).map_err(|e| disk(&e))?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(INDEX, options).map_err(zipped)?;
        zip.write_all(index.to_string().as_bytes())
            .map_err(|e| disk(&e))?;
        if archive == Archive::Room {
            // A number of its own each time: a publish whose answer was
            // lost never blocks the next one.
            let number = format!(
                "{}-{}",
                pack.generation,
                &Uuid::new_v4().simple().to_string()[..8]
            );
            let meta = json!({ "title": ROOM_TITLE, "version": number });
            zip.start_file(ROOM_META, options).map_err(zipped)?;
            zip.write_all(meta.to_string().as_bytes())
                .map_err(|e| disk(&e))?;
        }
        for file in pack
            .files
            .iter()
            .filter(|f| !f.is_mod() && archive.holds(f))
        {
            zip.start_file(format!("overrides/{}", file.path), options)
                .map_err(zipped)?;
            let from = source(file).map_err(|e| disk(&e))?.ok_or_else(damaged)?;
            std::io::copy(&mut from.take(file.size), &mut zip).map_err(|e| disk(&e))?;
        }
        let mut out = zip.finish().map_err(zipped)?;
        out.flush().map_err(|e| disk(&e))?;
        out.into_inner()
            .map_err(|e| disk(e.error()))?
            .sync_all()
            .map_err(|e| disk(&e))
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    let (_, _, sha256) = hashes_of(&temp).map_err(|e| disk(&e))?;
    crate::storage::atomic::rename(&temp, to).map_err(|e| {
        let _ = fs::remove_file(&temp);
        disk(&e)
    })?;
    Sha256::parse(&sha256)
}

/// Makes `dest` hold the generation's files for one side: `mods/` exactly
/// its mods (besides files `keep` names), settings where there are none yet.
/// Every file is checked by SHA-256 on the way (blocking).
fn place(
    root: &DataRoot,
    owner: WorldId,
    pack: &WorldPack,
    dest: &Path,
    wanted: fn(Side) -> bool,
    keep: fn(&str) -> bool,
    off: &[String],
) -> LauncherResult<()> {
    if pack.files.iter().any(|f| !allowed(&f.path)) {
        return Err(damaged());
    }
    let store = root.world_pack_dir(owner);
    let mods_dir = dest.join("mods");
    // Never through a link put in place of the folder or of its mods folder.
    if fs::symlink_metadata(dest).is_ok_and(|m| !m.is_dir())
        || fs::symlink_metadata(&mods_dir).is_ok_and(|m| !m.is_dir())
    {
        return Err(damaged());
    }
    fs::create_dir_all(&mods_dir).map_err(|e| disk(&e))?;
    let ours: HashMap<&str, &PackFile> = pack
        .mods()
        .filter(|f| wanted(f.side))
        .filter_map(|f| Some((mod_name(&f.path)?, f)))
        .filter(|(name, _)| !off.iter().any(|o| o == name))
        .collect();
    for entry in fs::read_dir(&mods_dir).map_err(|e| disk(&e))?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.is_dir() && !ours.contains_key(name.as_str()) && !keep(&name) {
            fs::remove_file(entry.path()).map_err(|e| disk(&e))?;
        }
    }
    for (name, file) in &ours {
        let target = mods_dir.join(name);
        if !holds(&target, file.size, &file.sha256) {
            open_kept(&store.join(file.sha256.as_str()))
                .and_then(|from| copy_verified(from, file.size, &target, &file.sha256))
                .map_err(|_| damaged())?;
        }
    }
    for file in pack.files.iter().filter(|f| !f.is_mod() && wanted(f.side)) {
        let Some((name, folders)) = file
            .path
            .split('/')
            .collect::<Vec<_>>()
            .split_last()
            .map(|(name, folders)| (*name, folders.to_vec()))
        else {
            return Err(damaged());
        };
        // Every folder on the way is a real one, never a link out of `dest`.
        let mut at = dest.to_path_buf();
        for folder in folders {
            at = at.join(folder);
            match fs::symlink_metadata(&at) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => return Err(damaged()),
                Err(_) => fs::create_dir(&at).map_err(|e| disk(&e))?,
            }
        }
        let target = at.join(name);
        if fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        open_kept(&store.join(file.sha256.as_str()))
            .and_then(|from| copy_verified(from, file.size, &target, &file.sha256))
            .map_err(|_| damaged())?;
    }
    Ok(())
}

/// Before a start: the server's `mods/` holds exactly the generation's server
/// mods. A world without mods has none.
pub fn place_server(root: &DataRoot, world: &WorldFile) -> LauncherResult<()> {
    match &world.pack {
        Some(pack) => place(
            root,
            world.pack_owner(),
            pack,
            &root.world_server_dir(world.id),
            Side::on_server,
            |_| false,
            &world.server_off,
        ),
        None => Ok(()),
    }
}

/// The host's room installation in `game` holds the generation's client mods,
/// beside the launcher's own skins mod.
pub fn place_client(root: &DataRoot, world: &WorldFile, game: &Path) -> LauncherResult<()> {
    match &world.pack {
        Some(pack) => place(
            root,
            world.id,
            pack,
            game,
            Side::on_client,
            crate::skins_mod::is_ours,
            &[],
        ),
        None => Ok(()),
    }
}

/// Whether a generation handed over by its last host (blocking) holds only
/// what a generation made here may: mod jars and bounded settings, each path
/// once, and each file's size and hashes those of the bytes received into
/// `blobs` by SHA-256. The catalog check follows in [`check_catalog`].
pub fn received(pack: &WorldPack, blobs: &Path) -> bool {
    if pack.files.len() > super::safety::MAX_FILES {
        return false;
    }
    let mut paths = HashSet::with_capacity(pack.files.len());
    let mut settings = 0u64;
    for f in &pack.files {
        if !allowed(&f.path) || !paths.insert(f.path.to_ascii_lowercase()) {
            return false;
        }
        if !f.is_mod() {
            settings = settings.saturating_add(f.size);
            if f.size > MAX_OVERRIDE || settings > MAX_OVERRIDES {
                return false;
            }
        }
        let blob = blobs.join(f.sha256.as_str());
        if !fs::symlink_metadata(&blob).is_ok_and(|m| m.is_file() && m.len() == f.size) {
            return false;
        }
        match hashes_of(&blob) {
            Ok((sha1, sha512, sha256))
                if sha1 == f.sha1.as_str() && sha512 == f.sha512 && sha256 == f.sha256.as_str() => {
            }
            _ => return false,
        }
    }
    true
}

/// Refuses a handed-over generation with a mod jar the catalog does not
/// have, or holds back as harmful: the same rule as for a generation made
/// here. `harmful` holds the SHA-1 of files the catalog holds back; the
/// hashes were checked against the bytes by [`received`].
pub async fn check_catalog<C: Catalog>(
    catalog: &C,
    harmful: &HashSet<String>,
    pack: &WorldPack,
) -> LauncherResult<()> {
    let hashes: Vec<String> = pack.mods().map(|f| f.sha256.as_str().to_owned()).collect();
    let mut known = HashSet::new();
    for chunk in hashes.chunks(200) {
        for f in catalog.lookup(chunk).await? {
            // Only a file the catalog serves: one held for a check is refused.
            if !f.held {
                known.insert(f.hash.to_ascii_lowercase());
            }
        }
    }
    let refused: Vec<String> = pack
        .mods()
        .filter(|f| harmful.contains(f.sha1.as_str()) || !known.contains(f.sha256.as_str()))
        .map(|f| f.path.clone())
        .collect();
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused_by_catalog(&refused))
    }
}

/// Writes a handed-over generation's `.mrpack` from its files (blocking),
/// as [`store`] does for one made here.
pub fn rewrite_archive(
    root: &DataRoot,
    world: &WorldFile,
    pack: &WorldPack,
) -> LauncherResult<Sha256> {
    write_archive(root, world, pack, Archive::Generation)
}

#[cfg(test)]
#[path = "pack_tests.rs"]
mod tests;
