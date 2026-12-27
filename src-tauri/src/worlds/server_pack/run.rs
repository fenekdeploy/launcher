//! Making a server pack in the running launcher: what goes in, read
//! from an installation or a world with friends, the server got ready, the
//! pack written where the player chose, then checked.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::check::{self, Outcome};
use super::layout;
use super::texts::{self, Start};
use super::{Access, Choices, Contents, Owner, Player, Save};
use crate::catalog::source::MetadataService;
use crate::download::{CancelToken, Executor, ProgressSink};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::service::LiveSource;
use crate::loader::{LoaderChoice, LoaderKind};
use crate::net::PublicClient;
use crate::runtime::RuntimeInstaller;
use crate::state::AppState;
use crate::storage::models::{AccountsFile, OperationKind, ProfileRef};
use crate::storage::paths::{DataRoot, InstanceId, WorldId};
use crate::worlds::identity::Nick;
use crate::worlds::pack::{self, Side, SideFrom};
use crate::worlds::players::Players;
use crate::worlds::properties::WorldSettings;
use crate::worlds::{install, safety, tuple, world};

/// What a pack is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "id")]
pub enum Source {
    Instance(InstanceId),
    World(WorldId),
}

/// A mod or setting of the pack as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackItem {
    pub path: String,
    pub title: Option<String>,
    pub side: Side,
    pub side_from: SideFrom,
    pub is_mod: bool,
}

/// A single-player world of the installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveChoice {
    pub folder: String,
}

/// What the window shows before the pack is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub name: String,
    pub minecraft: String,
    pub loader: Option<LoaderChoice>,
    pub items: Vec<PackItem>,
    /// The installation's single-player worlds.
    pub saves: Vec<SaveChoice>,
    /// A world with friends that was played: its world goes in.
    pub played: bool,
    /// The player's own Minecraft accounts, by name.
    pub accounts: Vec<String>,
    pub heap_mib: u32,
    /// What a hosting panel starts: a jar, or `run.sh` for a Forge-style
    /// server with argument files.
    pub panel_start: String,
}

/// A player the window put on the whitelist.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListedPlayer {
    pub name: String,
    /// One of the player's own accounts: its UUID is known, and it is an
    /// operator.
    #[serde(default)]
    pub own: bool,
}

/// What the player chose.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub source: Source,
    /// Paths of mods and settings left off the server.
    #[serde(default)]
    pub removed: Vec<String>,
    /// The installation's save to take as the world.
    #[serde(default)]
    pub save: Option<String>,
    pub heap_mib: u32,
    pub eula: bool,
    pub access: Access,
    #[serde(default)]
    pub players: Vec<ListedPlayer>,
    pub readme: String,
    /// The read-me's part on friends whose files keep their offline ID, added
    /// where the world has such files; `{friends}` in it becomes their list.
    pub readme_friends: String,
}

/// What making the pack did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub bytes: u64,
    pub java_major: u16,
    pub panel_start: String,
    /// None when the EULA was not accepted: the check runs Mojang's server.
    pub check: Option<CheckResult>,
    /// For the statistics only.
    #[serde(skip)]
    pub loader: Option<LoaderKind>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum CheckResult {
    Started {
        seconds: u64,
    },
    Failed {
        error: LauncherError,
        file: Option<String>,
        mod_name: Option<String>,
    },
}

/// Bounds of what the window sends.
const MAX_REMOVED: usize = 2000;
const MAX_PLAYERS: usize = 100;
const MAX_SAVES: usize = 200;

/// The launcher's tools a pack needs.
pub struct Tools<'a> {
    pub root: &'a DataRoot,
    pub metadata: &'a MetadataService<PublicClient>,
    pub source: &'a LiveSource,
    pub runtimes: &'a RuntimeInstaller,
    pub executor: &'a Executor,
}

/// Refuses a loader a server pack cannot have, before anything is read.
fn check_loader(loader: Option<&LoaderChoice>, minecraft: &str) -> LauncherResult<()> {
    match loader {
        Some(loader) => pack::check_supported(loader, minecraft),
        None if tuple::version(minecraft).is_some() => Ok(()),
        None => Err(LauncherError::invalid_input(
            "Server packs aren’t available for this Minecraft version yet.",
        )),
    }
}

/// What a hosting panel starts for this loader and version.
pub fn panel_start(loader: Option<&LoaderChoice>, minecraft: &str) -> String {
    let Some(loader) = loader else {
        return layout::SERVER_JAR.to_owned();
    };
    let arg_files = loader.kind == LoaderKind::NeoForge
        || tuple::version(minecraft).is_none_or(tuple::WorldVersion::forge_arg_files);
    match loader.kind {
        LoaderKind::Fabric => "fabric-server-launch.jar".to_owned(),
        LoaderKind::Quilt => "quilt-server-launch.jar".to_owned(),
        _ if arg_files => "run.sh".to_owned(),
        _ => format!("forge-{}.jar", loader.version),
    }
}

fn start_name(start: &Start) -> String {
    match start {
        Start::Jar(jar) => jar.clone(),
        Start::ArgFiles { .. } => "run.sh".to_owned(),
    }
}

/// The player's own Minecraft accounts: name and license UUID.
fn own_accounts(accounts: &AccountsFile) -> Vec<(Nick, Uuid)> {
    accounts
        .accounts
        .iter()
        .filter_map(|a| {
            Some((
                Nick::parse(&a.profile_name).ok()?,
                Uuid::parse_str(&a.profile_id).ok()?,
            ))
        })
        .collect()
}

/// The single-player worlds of an installation, by folder.
pub(super) fn saves_of(root: &DataRoot, instance: InstanceId) -> Vec<SaveChoice> {
    let game_dir = root.game_dir(instance);
    let mut out: Vec<SaveChoice> = std::fs::read_dir(game_dir.join("saves"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .take(MAX_SAVES * 4)
        .filter_map(|entry| {
            let folder = entry.file_name().to_str()?.to_owned();
            // A world only by the way the game cannot link elsewhere.
            crate::worlds::saves::world_dir(&game_dir, &folder)
                .is_ok()
                .then_some(SaveChoice { folder })
        })
        .take(MAX_SAVES)
        .collect();
    out.sort_by_key(|s| s.folder.to_lowercase());
    out
}

fn items(files: &[pack::PackFile]) -> Vec<PackItem> {
    files
        .iter()
        .map(|f| PackItem {
            path: f.path.clone(),
            title: f.title.clone(),
            side: f.side,
            side_from: f.side_from,
            is_mod: f.is_mod(),
        })
        .collect()
}

/// The pack's mods and settings of an installation, as the catalog checks a
/// world's: refused when one is not in the catalog or held back.
async fn built_of(
    state: &AppState,
    mods: &crate::mods::Mods,
    root: &DataRoot,
    instance: &crate::storage::models::InstanceFile,
    loader: &LoaderChoice,
) -> LauncherResult<pack::Built> {
    mods.content.ensure_idle(instance.id)?;
    crate::mods::online(state)?;
    let harmful = mods.harmful().await?;
    let built = pack::build(
        &mods.client,
        &harmful,
        &root.game_dir(instance.id),
        loader,
        pack::Settings::Kept,
    )
    .await?;
    pack::check_server(&mods.client, &built, &instance.version_id).await?;
    Ok(built)
}

fn default_heap(loader: Option<&LoaderChoice>) -> u32 {
    if loader.is_some() {
        crate::worlds::memory::DEFAULT_MODDED_SERVER_HEAP_MIB.max(*texts::HEAP_MIB.start())
    } else {
        crate::worlds::memory::DEFAULT_SERVER_HEAP_MIB.max(*texts::HEAP_MIB.start())
    }
}

/// What the window shows for `source`.
pub async fn preview(
    state: &AppState,
    mods: &crate::mods::Mods,
    root: &DataRoot,
    source: Source,
) -> LauncherResult<Preview> {
    let accounts = own_accounts(&state.accounts_file())
        .into_iter()
        .map(|(nick, _)| nick.as_str().to_owned())
        .collect();
    match source {
        Source::Instance(id) => {
            let instance = state
                .instance(id)
                .ok_or_else(LauncherError::instance_not_found)?;
            check_loader(instance.loader.as_ref(), &instance.version_id)?;
            let items = match &instance.loader {
                Some(loader) => {
                    let permit = state.activity().try_acquire(
                        OperationKind::Backup,
                        Some(id),
                        Uuid::new_v4().to_string(),
                    )?;
                    let built = built_of(state, mods, root, &instance, loader).await;
                    drop(permit);
                    items(&built?.pack.files)
                }
                None => Vec::new(),
            };
            Ok(Preview {
                name: instance.display_name.clone(),
                minecraft: instance.version_id.clone(),
                panel_start: panel_start(instance.loader.as_ref(), &instance.version_id),
                heap_mib: default_heap(instance.loader.as_ref()),
                loader: instance.loader,
                items,
                saves: saves_of(root, id),
                played: false,
                accounts,
            })
        }
        Source::World(id) => {
            let found = world::load(root, id)?;
            let loader = found.pack.as_ref().map(|p| p.loader.clone());
            check_loader(loader.as_ref(), &found.minecraft)?;
            Ok(Preview {
                name: found.name.clone(),
                panel_start: panel_start(loader.as_ref(), &found.minecraft),
                heap_mib: default_heap(loader.as_ref()),
                items: found
                    .pack
                    .as_ref()
                    .map(|p| items(&p.files))
                    .unwrap_or_default(),
                minecraft: found.minecraft,
                loader,
                saves: Vec::new(),
                played: safety::played(root, id),
                accounts,
            })
        }
    }
}

/// Whose world it is: the launcher account's files in it, for the Microsoft
/// account with the same name, else the one that plays by default, else the
/// first. None without a Microsoft account, or where the account never played.
pub(super) fn owner_of(accounts: &AccountsFile, played: Option<&Players>) -> Option<Owner> {
    let account = accounts.launcher_account.as_ref()?;
    let nick = match played {
        Some(played) => played.nick_of(&account.id)?,
        // A world last opened before the launcher kept who played it.
        None => Nick::parse(&account.nick).ok()?,
    };
    let own = own_accounts(accounts);
    let default = match &accounts.default_profile {
        Some(ProfileRef::Microsoft { id }) => Uuid::parse_str(id).ok(),
        _ => None,
    };
    let (license, uuid) = own
        .iter()
        .find(|(name, _)| name.same(&nick))
        .or_else(|| own.iter().find(|(_, uuid)| Some(*uuid) == default))
        .or_else(|| own.first())?;
    Some(Owner {
        nick,
        license: license.clone(),
        uuid: *uuid,
    })
}

/// The checked request's players: own accounts by their UUID, operators.
fn players_of(request: &Request, accounts: &AccountsFile) -> LauncherResult<Vec<Player>> {
    if request.players.len() > MAX_PLAYERS {
        return Err(LauncherError::invalid_input(
            "The list has too many players.",
        ));
    }
    let own = own_accounts(accounts);
    request
        .players
        .iter()
        .map(|p| {
            let name = Nick::parse(&p.name)?;
            let uuid = if p.own {
                Some(
                    own.iter()
                        .find(|(nick, _)| nick.same(&name))
                        .map(|(_, uuid)| *uuid)
                        .ok_or_else(|| {
                            LauncherError::invalid_input(
                                "This account isn’t on this computer anymore.",
                            )
                        })?,
                )
            } else {
                None
            };
            Ok(Player {
                name,
                uuid,
                operator: p.own,
            })
        })
        .collect()
}

/// A staging folder for one pack, under the checks' folder.
fn staging(root: &DataRoot) -> PathBuf {
    check::work_dir(root).join(format!("stage-{}", Uuid::new_v4().simple()))
}

/// What is ready to be written: the contents, with files staged where they
/// had to be copied while the installation was held.
pub struct Gathered {
    pub contents: Contents,
    /// A world with friends' pinned loader server manifest.
    pub stored: Option<crate::storage::paths::Sha1>,
    pub stage: Option<PathBuf>,
    /// The source's mod sandbox: the check runs the pack's mods in it too.
    pub sandbox: crate::sandbox::Record,
}

impl Drop for Gathered {
    fn drop(&mut self) {
        if let Some(stage) = &self.stage {
            let _ = std::fs::remove_dir_all(stage);
        }
    }
}

/// Reads what goes in. An installation is held while its files are copied
/// into a staging folder, by their SHA-256; a world with friends must be
/// stopped and is read from its own folder.
pub async fn gather(
    state: &AppState,
    mods: &crate::mods::Mods,
    root: &DataRoot,
    request: &Request,
) -> LauncherResult<Gathered> {
    if request.removed.len() > MAX_REMOVED {
        return Err(LauncherError::invalid_input("Too many files were removed."));
    }
    let removed: BTreeSet<&str> = request.removed.iter().map(String::as_str).collect();
    let players = players_of(request, &state.accounts_file())?;
    match request.source {
        Source::Instance(id) => {
            let instance = state
                .instance(id)
                .ok_or_else(LauncherError::instance_not_found)?;
            check_loader(instance.loader.as_ref(), &instance.version_id)?;
            let version = tuple::version(&instance.version_id).ok_or_else(|| {
                LauncherError::invalid_input(
                    "Server packs aren’t available for this Minecraft version yet.",
                )
            })?;
            let save = match &request.save {
                Some(folder) => Some(crate::worlds::saves::world_dir(&root.game_dir(id), folder)?),
                None => None,
            };
            let permit = state.activity().try_acquire(
                OperationKind::Backup,
                Some(id),
                Uuid::new_v4().to_string(),
            )?;
            let built = match &instance.loader {
                Some(loader) => Some(built_of(state, mods, root, &instance, loader).await?),
                None => None,
            };
            let stage = staging(root);
            let staged = {
                let (stage, removed) = (
                    stage.clone(),
                    removed
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect::<BTreeSet<_>>(),
                );
                crate::worlds::app::blocking(move || stage_files(&stage, built, save, &removed))
                    .await
            };
            drop(permit);
            let (files, save) = match staged {
                Ok(staged) => staged,
                Err(error) => {
                    let _ = std::fs::remove_dir_all(&stage);
                    return Err(error);
                }
            };
            Ok(Gathered {
                contents: Contents {
                    minecraft: instance.version_id.clone(),
                    version,
                    loader: instance.loader.clone(),
                    files,
                    save: save.map(|dir| Save {
                        dir,
                        renamed: Vec::new(),
                    }),
                    settings: WorldSettings::default(),
                    motd: instance.display_name.clone(),
                },
                stored: None,
                stage: Some(stage),
                sandbox: check_sandbox(instance.sandbox.on),
            })
        }
        Source::World(id) => {
            let found = world::load(root, id)?;
            let loader = found.pack.as_ref().map(|p| p.loader.clone());
            check_loader(loader.as_ref(), &found.minecraft)?;
            let version = found.version().ok_or_else(|| {
                LauncherError::invalid_input(
                    "Server packs aren’t available for this Minecraft version yet.",
                )
            })?;
            let dir = root.world_pack_dir(found.pack_owner());
            let mut files = Vec::new();
            for file in found.pack.iter().flat_map(|p| &p.files) {
                if !file.side.on_server() || removed.contains(file.path.as_str()) {
                    continue;
                }
                let full = dir.join(file.sha256.as_str());
                if !pack::holds(&full, file.size, &file.sha256) {
                    return Err(LauncherError::new(
                        ErrorCode::RepairRequired,
                        "This world’s mods are damaged. Recreate the world from its installation.",
                    ));
                }
                files.push((file.path.clone(), full));
            }
            let save = safety::save_dir(root, id);
            let played = crate::worlds::players::record(root, id);
            let owner = owner_of(&state.accounts_file(), played.as_ref());
            Ok(Gathered {
                contents: Contents {
                    minecraft: found.minecraft.clone(),
                    version,
                    loader,
                    files,
                    save: safety::played(root, id).then(|| Save {
                        dir: save,
                        renamed: super::renamed_player_files(owner.as_ref(), &players),
                    }),
                    settings: found.settings.clone(),
                    motd: found.name.clone(),
                },
                sandbox: check_sandbox(found.settings.sandbox),
                stored: found.pack.and_then(|p| p.server_manifest),
                stage: None,
            })
        }
    }
}

/// Copies an installation's server-side files and its save into `stage`
/// (blocking): each file by its SHA-256, the save as it is.
#[allow(clippy::type_complexity)]
fn stage_files(
    stage: &Path,
    built: Option<pack::Built>,
    save: Option<PathBuf>,
    removed: &BTreeSet<String>,
) -> LauncherResult<(Vec<(String, PathBuf)>, Option<PathBuf>)> {
    let io = |e: &std::io::Error| LauncherError::from_io(e, "Creating the server pack");
    std::fs::create_dir_all(stage.join("files")).map_err(|e| io(&e))?;
    let mut files = Vec::new();
    if let Some(built) = built {
        for (file, source) in built.pack.files.iter().zip(&built.sources) {
            if !file.side.on_server() || removed.contains(&file.path) {
                continue;
            }
            let target = stage.join("files").join(file.sha256.as_str());
            if !pack::holds(&target, file.size, &file.sha256) {
                // As gathered: through no link the game swapped in since.
                let from = crate::storage::plain::open_found(source, &file.path)
                    .map_err(|e| io(&e))?
                    .ok_or_else(|| io(&std::io::Error::from(std::io::ErrorKind::NotFound)))?;
                pack::copy_verified(from, file.size, &target, &file.sha256)?;
            }
            files.push((file.path.clone(), target));
        }
    }
    let save = match save {
        Some(dir) => {
            let (found, bytes) = safety::files_of(&dir)?;
            safety::ensure_space(stage, bytes)?;
            let target = stage.join("world");
            safety::copy_files(&found, &target)?;
            Some(target)
        }
        None => None,
    };
    Ok((files, save))
}

/// One pack ready to write.
pub struct Ready {
    pub entries: Vec<layout::Entry>,
    pub start: Start,
    pub java: PathBuf,
    pub java_major: u16,
    pub heap_mib: u32,
    pub eula: bool,
    /// For the statistics only.
    pub loader: Option<LoaderKind>,
    pub sandbox: crate::sandbox::Record,
}

/// The sandbox the start check runs the pack's server in: the source's, but never
/// "No network", which would refuse the server its port on loopback. The check
/// server runs in offline mode and listens on loopback only.
pub(super) fn check_sandbox(on: bool) -> crate::sandbox::Record {
    crate::sandbox::Record { on, offline: false }
}

/// Gets the server ready and lays the pack out.
pub async fn ready(
    tools: &Tools<'_>,
    state: &AppState,
    gathered: &Gathered,
    request: &Request,
    cancel: &CancelToken,
    sink: &dyn ProgressSink,
) -> LauncherResult<Ready> {
    let contents = &gathered.contents;
    let players = players_of(request, &state.accounts_file())?;
    let parts = install::prepare_parts(
        tools.root,
        tools.metadata,
        tools.source,
        tools.runtimes,
        tools.executor,
        &contents.minecraft,
        contents
            .loader
            .as_ref()
            .map(|l| (l, gathered.stored.as_ref())),
        state.java_provider(),
        cancel,
        sink,
    )
    .await?;
    let loader_files = match &parts.loader {
        Some(sha1) => Some(install::loader_files(tools.root, sha1)?),
        None => None,
    };
    let server = layout::server(
        &contents.minecraft,
        &tools.root.server_jar(&parts.pin.jar_sha1),
        contents.loader.as_ref().zip(loader_files.as_ref()),
    )?;
    let choices = Choices {
        heap_mib: request.heap_mib,
        eula: request.eula,
        access: request.access,
        players,
        readme: request.readme.clone(),
        readme_friends: request.readme_friends.clone(),
    };
    let java = super::java_need(parts.pin.java_major, contents.loader.as_ref());
    let (entries, start) = super::entries(contents, server, &choices, java)?;
    Ok(Ready {
        entries,
        start,
        java: parts.java,
        java_major: parts.pin.java_major,
        heap_mib: request.heap_mib,
        eula: request.eula,
        loader: contents.loader.as_ref().map(|l| l.kind),
        sandbox: gathered.sandbox,
    })
}

/// Where the pack goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Zip(PathBuf),
    /// A new folder.
    Folder(PathBuf),
}

/// Writes the pack, then checks it when the EULA was accepted.
pub fn write_and_check(
    root: &DataRoot,
    ready: &Ready,
    target: &Target,
    cancel: &CancelToken,
    on_check: &dyn Fn(),
) -> LauncherResult<Made> {
    let bytes = match target {
        Target::Zip(path) => super::write_zip(&ready.entries, path)?,
        Target::Folder(path) => {
            let _ = std::fs::remove_dir_all(path);
            super::write_folder(&ready.entries, path)?
        }
    };
    let check = if ready.eula {
        on_check();
        Some(
            match check::run(
                &ready.entries,
                &ready.start,
                (&ready.java, ready.sandbox, root),
                ready.heap_mib,
                &check::work_dir(root),
                cancel,
            )? {
                Outcome::Started { seconds } => CheckResult::Started { seconds },
                Outcome::Failed {
                    error,
                    file,
                    mod_name,
                    ..
                } => CheckResult::Failed {
                    error,
                    file,
                    mod_name,
                },
            },
        )
    } else {
        None
    };
    Ok(Made {
        bytes,
        java_major: ready.java_major,
        panel_start: start_name(&ready.start),
        check,
        loader: ready.loader,
    })
}

/// The target of the last pack, for "Remove from the server and export
/// again" without another save dialog: by an id the window gets.
static LAST: Mutex<Option<(String, Target)>> = Mutex::new(None);

/// Keeps `target` for another export; its id.
pub fn remember(target: Target) -> String {
    let id = Uuid::new_v4().simple().to_string();
    *LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((id.clone(), target));
    id
}

/// The target kept under `id`.
pub fn remembered(id: &str) -> Option<Target> {
    LAST.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .filter(|(kept, _)| kept == id)
        .map(|(_, target)| target.clone())
}

/// A file name for a pack: the name's safe characters, then `-server`.
pub fn file_name(name: &str) -> String {
    let base = safety::export_file_name(name);
    let base = base.strip_suffix(".zip").unwrap_or(&base);
    format!("{base} server")
}

/// Leftovers of checks and staging an exit cut short.
pub fn tidy(root: &DataRoot) {
    if let Ok(entries) = std::fs::read_dir(check::work_dir(root)) {
        for entry in entries.flatten().take(1000) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}
