//! Installations by mood: the catalog's moods and blocks of mods for
//! a game version, and the set of versions a chosen base and blocks make.
//!
//! Everything the catalog answers is read into bounded, typed values here:
//! keys as the catalog makes them, texts cut to their lengths, pictures only
//! from our file host, and a set only of the catalog's own version IDs.
//! Nothing the player chose goes into an address before it is checked.
//!
//! An installation made by mood remembers it (stage 5) in a small file of its
//! own: the mood, its game and loader, the blocks in it, the projects its set
//! put in, the blocks the player declined and when a block was last offered.
//! From it a new block of the same mood is offered at most once a week, and
//! a newer set of the same blocks goes in as a pack's update does:
//! after a backup, without bringing back what the player removed.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Catalog, collection_key, content, line, our_id, our_picture, problem_of, server, texts,
};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::LoaderKind;
use crate::storage::paths::{DataRoot, InstanceId};

/// Blocks a player chooses at most, besides the base.
pub const MAX_CHOSEN: usize = 6;
/// Versions a set brings at most (the catalog's own bound).
pub const MAX_SET: usize = 120;
/// Game versions the catalog lists moods for, at most.
const MAX_GAMES: usize = 16;
/// Moods at most.
const MAX_MOODS: usize = 24;
/// Blocks at most.
const MAX_BLOCKS: usize = 200;
/// Blocks one mood names at most.
const MAX_MOOD_BLOCKS: usize = 32;
/// Pairs that do not go together, at most.
const MAX_APART: usize = 400;
/// Project titles shown for a block or the base, at most.
const MAX_TITLES: usize = 32;
/// Mods in one block or the base, at most.
const MAX_MODS: u64 = 1000;
/// Bytes of one block or the base, at most (they are mods, not worlds).
const MAX_SIZE: u64 = 16 * 1024 * 1024 * 1024;
const MAX_TITLE: usize = 64;
const MAX_NOTE: usize = 160;
const MAX_PROJECT_TITLE: usize = 128;

/// A game version moods are made for, with the loader its mods take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodGame {
    pub game: String,
    pub loader: LoaderKind,
}

/// A mood: the blocks that fit it, and those it starts with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mood {
    pub key: String,
    pub titles: BTreeMap<String, String>,
    pub notes: BTreeMap<String, String>,
    /// A launcher icon's name; the interface takes only its own.
    pub icon: String,
    pub blocks: Vec<String>,
    pub preset: Vec<String>,
}

/// A block: a few mods on one theme, taken or left whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodBlock {
    pub key: String,
    pub titles: BTreeMap<String, String>,
    pub notes: BTreeMap<String, String>,
    /// Its main project's icon, only from our file host.
    pub picture: Option<String>,
    /// It changes how worlds are made.
    pub world: bool,
    pub mods: u32,
    pub size: u64,
    /// When its mods were last found working together, Unix seconds.
    pub checked: i64,
    pub projects: Vec<String>,
}

/// The mods every installation by mood has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodBase {
    pub mods: u32,
    pub size: u64,
    pub projects: Vec<String>,
}

/// `GET /v1/moods?game=…`, read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Moods {
    pub games: Vec<MoodGame>,
    pub game: String,
    pub loader: LoaderKind,
    pub base: MoodBase,
    pub moods: Vec<Mood>,
    pub blocks: Vec<MoodBlock>,
    /// Pairs of blocks that do not go together.
    pub apart: Vec<[String; 2]>,
}

/// One version a set puts in, in the set's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoodPick {
    pub project_id: String,
    pub version_id: String,
    pub title: String,
}

/// `GET /v1/moods/{mood}/{game}?blocks=…`, read: only what the launcher uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoodSet {
    pub game: String,
    pub loader: LoaderKind,
    pub picks: Vec<MoodPick>,
    /// Jars in `mods/`, for the installation's memory.
    pub mods: u32,
    pub total_bytes: u64,
}

/// What a set would download, asked before anything is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodPlan {
    pub game: String,
    pub loader: LoaderKind,
    pub mods: u32,
    pub files: u32,
    pub total_bytes: u64,
    /// On a metered connection, why the download asks first.
    pub approval: Option<crate::state::dto::ApprovalRequest>,
}

/// A version of the set that did not go in, and why (`in_the_way`, `there`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodSkipped {
    pub title: String,
    pub reason: String,
}

/// What putting a set in did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodReport {
    /// Versions put in.
    pub added: u32,
    pub skipped: Vec<MoodSkipped>,
    /// The projects put in, for the anonymous counts.
    #[serde(skip)]
    pub projects: Vec<String>,
    /// The files put in (with what they needed), relative to the game folder.
    #[serde(skip)]
    pub paths: Vec<String>,
}

/// Overall progress of a set: `done` of `total` versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodProgress {
    pub instance_id: String,
    pub done: u32,
    pub total: u32,
}

/// The event overall progress comes as; each version's own is `mods://progress`.
pub const MOOD_EVENT: &str = "mods://mood";

fn loader_kind(text: &str) -> Option<LoaderKind> {
    match text {
        "fabric" => Some(LoaderKind::Fabric),
        "quilt" => Some(LoaderKind::Quilt),
        "forge" => Some(LoaderKind::Forge),
        "neoforge" => Some(LoaderKind::NeoForge),
        _ => None,
    }
}

fn game_ok(game: &str) -> bool {
    crate::loader::valid_version(game) && super::game_version(game)
}

fn titles_of(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t.as_str().map(|t| line(t, MAX_PROJECT_TITLE)))
        .filter(|t| !t.is_empty())
        .take(MAX_TITLES)
        .collect()
}

fn count(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .filter(|n| *n <= MAX_MODS)
        .and_then(|n| u32::try_from(n).ok())
}

fn size(value: &Value) -> Option<u64> {
    value.as_u64().filter(|n| *n <= MAX_SIZE)
}

/// Keys of a list that are keys, each once, at most `max`.
fn keys(value: &Value, max: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|k| collection_key(k) && seen.insert(*k))
        .take(max)
        .map(str::to_owned)
        .collect()
}

impl MoodBlock {
    fn from(value: &Value) -> Option<Self> {
        Some(Self {
            key: value["key"]
                .as_str()
                .filter(|k| collection_key(k))?
                .to_owned(),
            titles: texts(&value["titles"], MAX_TITLE),
            notes: texts(&value["notes"], MAX_NOTE),
            picture: value["picture"].as_str().and_then(our_picture),
            world: value["world"].as_bool().unwrap_or(false),
            mods: count(&value["mods"])?,
            size: size(&value["size"])?,
            checked: value["checked"].as_i64().unwrap_or(0).max(0),
            projects: titles_of(&value["projects"]),
        })
    }
}

impl Moods {
    /// Reads the catalog's answer; None when its frame is not one, or it has
    /// no game version (asked for or at all). Single moods, blocks and pairs
    /// that do not fit are left out, and what they name must be there.
    pub fn from(value: &Value) -> Option<Self> {
        let mut seen = HashSet::new();
        let games: Vec<MoodGame> = value["games"]
            .as_array()?
            .iter()
            .filter_map(|g| {
                Some(MoodGame {
                    game: g["game"].as_str().filter(|g| game_ok(g))?.to_owned(),
                    loader: loader_kind(g["loader"].as_str()?)?,
                })
            })
            .filter(|g| seen.insert(g.game.clone()))
            .take(MAX_GAMES)
            .collect();
        let game = value["game"].as_str().filter(|g| game_ok(g))?.to_owned();
        let loader = loader_kind(value["loader"].as_str()?)?;
        if !games.iter().any(|g| g.game == game && g.loader == loader) {
            return None;
        }
        let b = &value["base"];
        let base = MoodBase {
            mods: count(&b["mods"])?,
            size: size(&b["size"])?,
            projects: titles_of(&b["projects"]),
        };
        let mut seen = HashSet::new();
        let blocks: Vec<MoodBlock> = value["blocks"]
            .as_array()?
            .iter()
            .take(MAX_BLOCKS * 2)
            .filter_map(MoodBlock::from)
            .filter(|b| seen.insert(b.key.clone()))
            .take(MAX_BLOCKS)
            .collect();
        let known: HashSet<&str> = blocks.iter().map(|b| b.key.as_str()).collect();
        let mut seen = HashSet::new();
        let moods: Vec<Mood> = value["moods"]
            .as_array()?
            .iter()
            .take(MAX_MOODS * 2)
            .filter_map(|m| {
                let key = m["key"].as_str().filter(|k| collection_key(k))?.to_owned();
                let blocks: Vec<String> = keys(&m["blocks"], MAX_MOOD_BLOCKS)
                    .into_iter()
                    .filter(|k| known.contains(k.as_str()))
                    .collect();
                let preset = keys(&m["preset"], MAX_CHOSEN)
                    .into_iter()
                    .filter(|k| blocks.contains(k))
                    .collect();
                (!blocks.is_empty()).then(|| Mood {
                    key,
                    titles: texts(&m["titles"], MAX_TITLE),
                    notes: texts(&m["notes"], MAX_NOTE),
                    icon: m["icon"]
                        .as_str()
                        .filter(|i| collection_key(i))
                        .unwrap_or_default()
                        .to_owned(),
                    blocks,
                    preset,
                })
            })
            .filter(|m| seen.insert(m.key.clone()))
            .take(MAX_MOODS)
            .collect();
        let apart = value["apart"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_APART)
            .filter_map(|pair| match pair.as_array()?.as_slice() {
                [a, b] => {
                    let (a, b) = (a.as_str()?, b.as_str()?);
                    (a != b && known.contains(a) && known.contains(b))
                        .then(|| [a.to_owned(), b.to_owned()])
                }
                _ => None,
            })
            .collect();
        Some(Self {
            games,
            game,
            loader,
            base,
            moods,
            blocks,
            apart,
        })
    }
}

/// A set's file path: one plain name in a content folder.
fn set_path(path: &str) -> bool {
    let Some((folder, name)) = path.split_once('/') else {
        return false;
    };
    matches!(folder, "mods" | "resourcepacks" | "shaderpacks")
        && !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

impl MoodSet {
    /// Reads the catalog's answer for `game`; None when anything in it does
    /// not fit (a set that is not whole is not put in).
    pub fn from(value: &Value, game: &str) -> Option<Self> {
        if value["game"].as_str() != Some(game) {
            return None;
        }
        let loader = loader_kind(value["loader"]["kind"].as_str()?)?;
        let files = value["files"].as_array()?;
        if files.is_empty() || files.len() > MAX_SET {
            return None;
        }
        let mut picks = Vec::with_capacity(files.len());
        let mut seen = HashSet::new();
        let mut mods = 0u32;
        let mut total_bytes = 0u64;
        for f in files {
            let path = f["path"].as_str().filter(|p| set_path(p))?;
            let project_id = f["projectId"].as_str().filter(|i| our_id(i))?;
            let version_id = f["versionId"].as_str().filter(|i| our_id(i))?;
            if !seen.insert(project_id) {
                return None;
            }
            total_bytes = total_bytes.saturating_add(f["size"].as_u64().filter(|s| *s > 0)?);
            if path.starts_with("mods/") && path.ends_with(".jar") {
                mods += 1;
            }
            let title = f["title"]
                .as_str()
                .map(|t| line(t, MAX_PROJECT_TITLE))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path).to_owned());
            picks.push(MoodPick {
                project_id: project_id.to_owned(),
                version_id: version_id.to_owned(),
                title,
            });
        }
        Some(Self {
            game: game.to_owned(),
            loader,
            picks,
            mods,
            total_bytes,
        })
    }
}

fn bad_choice() -> LauncherError {
    LauncherError::invalid_input("Choose a mood, a Minecraft version and one to six blocks.")
}

/// Checks a choice before it goes into an address: the mood's and blocks'
/// keys, the game version, and one to six blocks, each once.
pub fn check_choice(mood: &str, game: &str, blocks: &[String]) -> LauncherResult<()> {
    let mut seen = HashSet::new();
    if !collection_key(mood)
        || !game_ok(game)
        || blocks.is_empty()
        || blocks.len() > MAX_CHOSEN
        || !blocks
            .iter()
            .all(|b| collection_key(b) && seen.insert(b.as_str()))
    {
        return Err(bad_choice());
    }
    Ok(())
}

/// What an answer that is not a success means for moods.
pub fn problem(status: u16, body: &Value) -> LauncherError {
    match (status, body["error"].as_str().unwrap_or_default()) {
        (404, _) => LauncherError::invalid_input(
            "This mood or Minecraft version is not in the catalog. Choose another one.",
        ),
        (409, "blocks") => {
            LauncherError::invalid_input("Choose one to six blocks, each only once.")
        }
        (409, "unchecked") => LauncherError::invalid_input(
            "One of these blocks isn’t ready for this Minecraft version yet. Choose a different one.",
        ),
        (409, "world") => LauncherError::invalid_input(
            "A pack can include only one block that changes how worlds are made.",
        ),
        (409, "apart") => {
            LauncherError::invalid_input("These blocks don’t work together. Choose another one.")
        }
        (409, "gone") => LauncherError::invalid_input(
            "One of these mods isn’t in the catalog anymore. Try again later or choose different blocks.",
        ),
        (409, _) => server(),
        _ => problem_of(status, body),
    }
}

/// When the catalog lists no moods for the game version asked for.
pub fn no_game(asked: bool) -> LauncherError {
    if asked {
        LauncherError::invalid_input(
            "There are no mood-based installations for this Minecraft version. Choose another one.",
        )
    } else {
        LauncherError::new(
            ErrorCode::ServiceUnavailable,
            "Modpacks by mood aren’t in the catalog yet. Try again later.",
        )
    }
}

/// Puts a set's versions into an installation, in the set's order, each with
/// what it needs (`content::version_in`). One that cannot go in is skipped
/// with its reason; an error stops it, and what went in stays (once more, it
/// is `there`). `local` reads the installation's jars before each version;
/// `each` hears how many versions are done of all.
#[allow(clippy::too_many_arguments)]
pub async fn put_set<C, L, F>(
    catalog: &C,
    installer: &content::Installer,
    root: &DataRoot,
    id: InstanceId,
    target: &content::Target,
    picks: &[MoodPick],
    identified: &[content::Identified],
    local: L,
    cancel: &crate::download::CancelToken,
    emit: &(dyn Fn(content::Progress) + Send + Sync),
    each: &(dyn Fn(u32, u32) + Send + Sync),
) -> LauncherResult<MoodReport>
where
    C: Catalog,
    L: Fn() -> F,
    F: std::future::Future<Output = LauncherResult<Vec<content::LocalJar>>>,
{
    let total = u32::try_from(picks.len()).unwrap_or(u32::MAX);
    let mut report = MoodReport::default();
    each(0, total);
    for (n, pick) in picks.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(LauncherError::new(
                ErrorCode::OperationCancelled,
                "The download was cancelled.",
            ));
        }
        let jars = local().await?;
        match content::version_in(
            catalog,
            installer,
            root,
            id,
            target,
            &pick.version_id,
            identified,
            &jars,
            cancel,
            emit,
        )
        .await?
        {
            Ok(added) => {
                report.added += 1;
                report.projects.push(pick.project_id.clone());
                report.paths.extend(added.into_iter().map(|a| a.path));
            }
            Err(reason) => report.skipped.push(MoodSkipped {
                title: pick.title.clone(),
                reason: reason.to_owned(),
            }),
        }
        each(u32::try_from(n + 1).unwrap_or(u32::MAX), total);
    }
    Ok(report)
}

// ----- the installation's mood (stage 5) -----

/// The file an installation keeps its mood in, beside its content lock.
const MEMORY_FILE: &str = "mood.json";
/// The file is small: a larger one is junk.
const MAX_MEMORY_BYTES: u64 = 64 * 1024;
/// A new block is offered at most this often, in seconds.
pub const OFFER_EVERY: i64 = 7 * 24 * 60 * 60;
/// A block offered stays offered this long, in seconds, unless answered.
pub const OFFER_SHOWN: i64 = 24 * 60 * 60;
/// Blocks declined at most: as many as the catalog lists.
pub const MAX_DECLINED: usize = MAX_BLOCKS;

/// What an installation remembers of its mood.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MoodMemory {
    pub schema_version: u64,
    pub mood: String,
    pub game: String,
    pub loader: LoaderKind,
    /// The blocks in it besides the base, in the order they came.
    pub blocks: Vec<String>,
    /// The catalog's projects its sets put in: one not there now was removed
    /// by the player, and does not come back.
    pub projects: Vec<String>,
    /// Blocks the player said "No, thanks" to: never offered again.
    pub declined: Vec<String>,
    /// When a block was last offered, Unix seconds; the making of the
    /// installation counts as one, so the first comes a week after it.
    pub offered_at: i64,
    /// The block offered then, while it is still shown.
    pub offered: Option<String>,
}

impl MoodMemory {
    /// What an installation remembers after its set went in.
    pub fn new(
        mood: &str,
        set: &MoodSet,
        blocks: &[String],
        projects: Vec<String>,
        now: i64,
    ) -> Self {
        Self {
            schema_version: crate::storage::document::SCHEMA_VERSION,
            mood: mood.to_owned(),
            game: set.game.clone(),
            loader: set.loader,
            blocks: blocks.to_vec(),
            projects,
            declined: Vec::new(),
            offered_at: now.max(0),
            offered: None,
        }
    }

    /// Every part as the launcher writes it; anything else is junk.
    pub fn sound(&self) -> bool {
        let keys = |list: &[String], max: usize| {
            let mut seen = HashSet::new();
            list.len() <= max && list.iter().all(|k| collection_key(k) && seen.insert(k))
        };
        let mut projects = HashSet::new();
        self.schema_version == crate::storage::document::SCHEMA_VERSION
            && collection_key(&self.mood)
            && game_ok(&self.game)
            && loader_kind(self.loader.as_str()).is_some()
            && !self.blocks.is_empty()
            && keys(&self.blocks, MAX_CHOSEN)
            && keys(&self.declined, MAX_DECLINED)
            && self.projects.len() <= MAX_SET * 2
            && self
                .projects
                .iter()
                .all(|p| our_id(p) && projects.insert(p))
            && self.offered_at >= 0
            && self.offered.as_deref().is_none_or(collection_key)
    }
}

fn memory_path(root: &DataRoot, id: InstanceId) -> std::path::PathBuf {
    root.instance_dir(id).join(MEMORY_FILE)
}

/// The installation's mood; None when it has none, or the file is not one
/// the launcher wrote (it is kept aside as corrupt, and the installation
/// goes on as one without a mood).
pub fn load_memory(root: &DataRoot, id: InstanceId) -> Option<MoodMemory> {
    use crate::storage::document::{Loaded, load_limited};
    match load_limited::<MoodMemory>(&memory_path(root, id), None, MAX_MEMORY_BYTES) {
        Ok(Loaded::Valid(memory)) => Some(memory).filter(MoodMemory::sound),
        _ => None,
    }
}

/// Saves the installation's mood, in its own folder: it goes with it.
pub fn save_memory(root: &DataRoot, id: InstanceId, memory: &MoodMemory) -> LauncherResult<()> {
    if !memory.sound() {
        return Err(LauncherError::internal(
            "The installation’s mood wasn’t fully saved.",
        ));
    }
    crate::storage::document::save(&memory_path(root, id), memory, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving the installation's mood"))
}

/// A catalog version in the installation: the launcher's file of it, as on
/// disk now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub version_id: String,
    /// Pinned by the player: left as it is.
    pub pinned: bool,
}

/// The catalog's projects the launcher put in that are there now, on or
/// off, by project (from the content lock and the folder).
pub fn installed_of(view: &content::ContentView) -> HashMap<String, Installed> {
    view.items
        .iter()
        .filter(|i| matches!(i.folder.as_str(), "mods" | "resourcepacks" | "shaderpacks"))
        .filter_map(|i| {
            Some((
                i.project_id.clone()?,
                Installed {
                    version_id: i.version_id.clone()?,
                    pinned: i.pinned,
                },
            ))
        })
        .collect()
}

/// The projects an installation remembers after a set went in: those it
/// remembered that are there or in the set (one of the set not there was
/// removed by the player, and stays so), and the set's that are there now.
pub fn remembered(
    before: &[String],
    set: &MoodSet,
    installed: &HashMap<String, Installed>,
) -> Vec<String> {
    let in_set = |p: &String| set.picks.iter().any(|pick| pick.project_id == *p);
    let mut seen = HashSet::new();
    before
        .iter()
        .filter(|p| installed.contains_key(*p) || in_set(p))
        .chain(
            set.picks
                .iter()
                .map(|p| &p.project_id)
                .filter(|p| installed.contains_key(*p)),
        )
        .filter(|p| seen.insert(*p))
        .take(MAX_SET * 2)
        .cloned()
        .collect()
}

/// What a set brings that is new to the installation: neither there now (on
/// or off, in whatever version: its update is the set's update, not this)
/// nor removed by the player (remembered, not there).
pub fn new_to(
    set: &MoodSet,
    memory: &MoodMemory,
    installed: &HashMap<String, Installed>,
) -> MoodSet {
    let mut kept = set.clone();
    kept.picks.retain(|p| {
        !installed.contains_key(&p.project_id) && !memory.projects.contains(&p.project_id)
    });
    kept
}

/// Whether `key` could join the installation's blocks: a block of its mood
/// for this game version, not in it, not declined, going with each block in
/// it, not a second that changes worlds, and six blocks at most.
fn fits(memory: &MoodMemory, moods: &Moods, key: &str) -> bool {
    let Some(mood) = moods.moods.iter().find(|m| m.key == memory.mood) else {
        return false;
    };
    let Some(block) = moods.blocks.iter().find(|b| b.key == key) else {
        return false;
    };
    // A block the catalog no longer lists may change worlds.
    let world = |k: &String| {
        moods
            .blocks
            .iter()
            .find(|b| b.key == *k)
            .is_none_or(|b| b.world)
    };
    memory.blocks.len() < MAX_CHOSEN
        && mood.blocks.iter().any(|b| b == key)
        && !memory.blocks.iter().any(|b| b == key)
        && !memory.declined.iter().any(|b| b == key)
        && !moods.apart.iter().any(|[a, b]| {
            (a == key && memory.blocks.contains(b)) || (b == key && memory.blocks.contains(a))
        })
        && !(block.world && memory.blocks.iter().any(world))
}

/// A block to offer the installation now, and whether it is a new offer (to
/// be remembered with the time); None when nothing is due. The catalog's
/// moods must be for the installation's own game version and loader: only
/// blocks it checked there are offered.
pub fn offer<'a>(memory: &MoodMemory, moods: &'a Moods, now: i64) -> Option<(&'a MoodBlock, bool)> {
    if moods.game != memory.game || moods.loader != memory.loader {
        return None;
    }
    let block = |key: &str| moods.blocks.iter().find(|b| b.key == key);
    let since = now.saturating_sub(memory.offered_at);
    // A clock set back a long way does not hold offers off for ever.
    let since = if since < -OFFER_EVERY {
        OFFER_EVERY
    } else {
        since
    };
    if let Some(key) = memory.offered.as_deref()
        && (0..OFFER_SHOWN).contains(&since)
        && fits(memory, moods, key)
    {
        return block(key).map(|b| (b, false));
    }
    if since < OFFER_EVERY {
        return None;
    }
    let mood = moods.moods.iter().find(|m| m.key == memory.mood)?;
    mood.blocks
        .iter()
        .find(|key| fits(memory, moods, key))
        .and_then(|key| block(key))
        .map(|b| (b, true))
}

/// Checks a block asked to be added: only what [`offer`] could offer.
pub fn check_addon(memory: &MoodMemory, moods: &Moods, key: &str) -> LauncherResult<()> {
    if collection_key(key)
        && moods.game == memory.game
        && moods.loader == memory.loader
        && fits(memory, moods, key)
    {
        Ok(())
    } else {
        Err(LauncherError::invalid_input(
            "This block can’t be added to this installation.",
        ))
    }
}

/// What a newer set changes in the installation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetChanges {
    /// In the installation in another version (and not pinned).
    pub newer: Vec<MoodPick>,
    /// New to the installation: neither there nor removed by the player.
    pub new: Vec<MoodPick>,
}

impl SetChanges {
    /// An update is offered when a version of the set is another one than
    /// the installation has.
    pub fn due(&self) -> bool {
        !self.newer.is_empty()
    }
}

/// How the catalog's set differs from what is installed: a project the
/// player removed (remembered, not there) is left out, a pinned one too.
pub fn changes(
    set: &MoodSet,
    memory: &MoodMemory,
    installed: &HashMap<String, Installed>,
) -> SetChanges {
    let mut out = SetChanges::default();
    for pick in &set.picks {
        match installed.get(&pick.project_id) {
            Some(there) if there.version_id != pick.version_id && !there.pinned => {
                out.newer.push(pick.clone());
            }
            Some(_) => {}
            None if memory.projects.contains(&pick.project_id) => {}
            None => out.new.push(pick.clone()),
        }
    }
    out
}

/// What the installation's page shows of its mood: a block to add, and how
/// many of its mods have another version in the catalog's set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodNews {
    pub addon: Option<MoodBlock>,
    /// Mods of the set with another version than the installation has.
    pub updates: u32,
}

/// Whether a version-replacing plan touches only the launcher's own files:
/// ready, nothing turned on, and every file it replaces one the launcher put
/// there and the player did not pin.
fn replaces_only_ours(
    plan: &content::Plan,
    lock: &content::ContentLock,
    pinned: &HashSet<String>,
) -> bool {
    plan.ready()
        && plan.turn_on.is_empty()
        && plan.items.iter().all(|item| match &item.replaces {
            None => true,
            Some(old) => {
                let old = content::enabled_form(old);
                lock.items.iter().any(|l| l.path == old) && !pinned.contains(old)
            }
        })
}

/// Puts a newer set of the installation's blocks in, as a pack's update
/// each version the installation has another of is replaced through
/// the plan a single update takes (`content::checked_plan`, then the
/// installer), only where it replaces the launcher's own unpinned files; each
/// project new to the set goes in as [`put_set`] puts it. Progress and skips
/// as `put_set`.
#[allow(clippy::too_many_arguments)]
pub async fn update_set<C, L, F>(
    catalog: &C,
    installer: &content::Installer,
    root: &DataRoot,
    id: InstanceId,
    target: &content::Target,
    found: &SetChanges,
    identified: &[content::Identified],
    local: L,
    cancel: &crate::download::CancelToken,
    emit: &(dyn Fn(content::Progress) + Send + Sync),
    each: &(dyn Fn(u32, u32) + Send + Sync),
) -> LauncherResult<MoodReport>
where
    C: Catalog,
    L: Fn() -> F,
    F: std::future::Future<Output = LauncherResult<Vec<content::LocalJar>>>,
{
    let newer = u32::try_from(found.newer.len()).unwrap_or(u32::MAX);
    let total = newer.saturating_add(u32::try_from(found.new.len()).unwrap_or(u32::MAX));
    let mut report = MoodReport::default();
    let game = root.game_dir(id);
    each(0, total);
    for (n, pick) in found.newer.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(LauncherError::new(
                ErrorCode::OperationCancelled,
                "The download was cancelled.",
            ));
        }
        let jars = local().await?;
        let mut lock = content::load_lock(root, id);
        content::follow_joins(catalog, &mut lock).await;
        let wanted = content::Wanted {
            version: &pick.version_id,
            world: None,
            replaces: None,
        };
        let plan = content::checked_plan(catalog, &game, target, &lock, &wanted, identified, &jars)
            .await?;
        let pinned = content::pinned_now(&game, &lock);
        let skipped = if plan.items.iter().all(|i| i.present) {
            Some("there")
        } else if replaces_only_ours(&plan, &lock, &pinned) {
            None
        } else {
            Some("in_the_way")
        };
        match skipped {
            None => {
                installer
                    .install(catalog, root, id, plan, cancel, emit)
                    .await?;
                report.added += 1;
            }
            Some(reason) => report.skipped.push(MoodSkipped {
                title: pick.title.clone(),
                reason: reason.to_owned(),
            }),
        }
        each(u32::try_from(n + 1).unwrap_or(u32::MAX), total);
    }
    if let Some(loader) = target.loader
        && !found.new.is_empty()
    {
        let new = MoodSet {
            game: target.game.clone(),
            loader,
            picks: found.new.clone(),
            mods: 0,
            total_bytes: 0,
        };
        let after = |done: u32, _: u32| each(newer.saturating_add(done), total);
        let added = put_set(
            catalog, installer, root, id, target, &new.picks, identified, local, cancel, emit,
            &after,
        )
        .await?;
        report.added += added.added;
        report.skipped.extend(added.skipped);
        report.projects.extend(added.projects);
    }
    Ok(report)
}
