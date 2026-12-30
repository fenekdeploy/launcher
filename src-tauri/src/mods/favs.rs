//! The player's own favourites in the catalog: folders of catalog
//! projects with a note per project.
//!
//! The folders live in `favourites.json` in the data folder. Signed in to
//! the launcher account, the catalog keeps them too (services/mods favs.rs),
//! so they are the same on every computer: a change is made here at once and
//! kept as an operation until the catalog has it, so it works offline and
//! changes from two computers join. Signed out, the folders stay here, and
//! the operations made meanwhile go to the account the next time one signs in.
//! A copy that belongs to another account is dropped when one signs in.
//!
//! A folder holds only the catalog's project ids, their order and notes:
//! nothing is installed from a folder that has not passed the catalog and the
//! usual install checks. Names and notes are the player's text: cleaned,
//! bounded, shown as plain text, never written to logs or statistics.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Runtime};

use super::{Client, Hit, MAX_ANSWER_BYTES, our_id, server};
use crate::error::{LauncherError, LauncherResult};
use crate::storage::paths::DataRoot;

/// Folders kept (the catalog's own bound).
pub const MAX_FOLDERS: usize = 50;
/// Projects in one folder.
pub const MAX_ITEMS: usize = 500;
/// Operations sent in one request.
pub const MAX_OPS: usize = 100;
/// A folder's name, in characters.
pub const MAX_NAME: usize = 40;
/// A folder's description and a note, in characters.
pub const MAX_TEXT: usize = 200;
/// Operations waiting to be sent at most: a player offline for long keeps
/// their folders here; past this the oldest are let go.
const MAX_PENDING: usize = 5000;
/// Projects whose cards are asked for at once (in requests of [`MAX_ITEMS`]).
pub const MAX_CARDS: usize = 2000;
/// Versions put into an installation at once.
pub const MAX_INSTALL: usize = 100;

/// A version of a folder the player chose to put in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FavPick {
    pub project_id: String,
    pub version_id: String,
    pub title: String,
}
/// Friends' folders followed (the catalog's own bound).
pub const MAX_FOLLOWS: usize = 50;
/// The account's folder codes (the catalog's own bound).
pub const MAX_CODES: usize = 20;
/// Versions waited for (the catalog's own bound).
pub const MAX_WAITS: usize = 100;

const FILE: &str = "favourites.json";
const SCHEMA: u64 = 1;
/// 50 folders of 500 ids and the notes fit well under this.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// A change to the folders, as the catalog takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum FavOp {
    Folder {
        id: String,
        name: String,
        #[serde(default)]
        about: String,
    },
    Drop {
        id: String,
    },
    Add {
        folder: String,
        project: String,
    },
    Remove {
        folder: String,
        project: String,
    },
    Note {
        project: String,
        note: String,
    },
    Order {
        folder: String,
        projects: Vec<String>,
    },
    Folders {
        ids: Vec<String>,
    },
    /// Follows a friend's folder by its code (stage 3).
    Follow {
        code: String,
    },
    Unfollow {
        code: String,
    },
    /// Waits for a version of a project for an installation (stage 4).
    Wait {
        project: String,
        game: String,
        #[serde(default)]
        loader: String,
    },
    Unwait {
        project: String,
        game: String,
        #[serde(default)]
        loader: String,
    },
}

/// A loader a wait may name: any the launcher installs, as its file names it.
fn is_loader(loader: &str) -> bool {
    serde_json::from_value::<crate::loader::LoaderKind>(serde_json::Value::from(loader)).is_ok()
}

/// An installation a version is waited for: its game version and loader
/// (empty for none), as kept; `None` for anything else.
fn wait_target(game: &str, loader: &str) -> Option<(String, String)> {
    let game_ok = (1..=32).contains(&game.len())
        && game
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'));
    let loader = loader.to_ascii_lowercase();
    (game_ok && (loader.is_empty() || is_loader(&loader)))
        .then(|| (game.to_ascii_lowercase(), loader))
}

/// The player's text as kept: one line without control or direction marks,
/// at most `max` characters.
pub fn text(raw: &str, max: usize) -> String {
    crate::shelf::clean(raw)
        .chars()
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn id_ok(id: &str) -> bool {
    our_id(id)
}

impl FavOp {
    /// The operation with its texts cleaned; `None` when an id is not one,
    /// a name is empty or a list too long.
    pub fn checked(self) -> Option<Self> {
        Some(match self {
            FavOp::Folder { id, name, about } => {
                let name = text(&name, MAX_NAME);
                (id_ok(&id) && !name.is_empty()).then_some(())?;
                FavOp::Folder {
                    id: id.to_ascii_lowercase(),
                    name,
                    about: text(&about, MAX_TEXT),
                }
            }
            FavOp::Drop { id } => FavOp::Drop {
                id: id_ok(&id).then(|| id.to_ascii_lowercase())?,
            },
            FavOp::Add { folder, project } => {
                (id_ok(&folder) && id_ok(&project)).then_some(())?;
                FavOp::Add {
                    folder: folder.to_ascii_lowercase(),
                    project: project.to_ascii_lowercase(),
                }
            }
            FavOp::Remove { folder, project } => {
                (id_ok(&folder) && id_ok(&project)).then_some(())?;
                FavOp::Remove {
                    folder: folder.to_ascii_lowercase(),
                    project: project.to_ascii_lowercase(),
                }
            }
            FavOp::Note { project, note } => FavOp::Note {
                project: id_ok(&project).then(|| project.to_ascii_lowercase())?,
                note: text(&note, MAX_TEXT),
            },
            FavOp::Order { folder, projects } => {
                (id_ok(&folder)
                    && projects.len() <= MAX_ITEMS
                    && projects.iter().all(|p| id_ok(p)))
                .then_some(())?;
                FavOp::Order {
                    folder: folder.to_ascii_lowercase(),
                    projects: projects.iter().map(|p| p.to_ascii_lowercase()).collect(),
                }
            }
            FavOp::Folders { ids } => {
                (ids.len() <= MAX_FOLDERS && ids.iter().all(|p| id_ok(p))).then_some(())?;
                FavOp::Folders {
                    ids: ids.iter().map(|p| p.to_ascii_lowercase()).collect(),
                }
            }
            FavOp::Follow { code } => FavOp::Follow {
                code: super::share::read_code(&code)?,
            },
            FavOp::Unfollow { code } => FavOp::Unfollow {
                code: super::share::read_code(&code)?,
            },
            FavOp::Wait {
                project,
                game,
                loader,
            } => {
                let (game, loader) = wait_target(&game, &loader)?;
                FavOp::Wait {
                    project: id_ok(&project).then(|| project.to_ascii_lowercase())?,
                    game,
                    loader,
                }
            }
            FavOp::Unwait {
                project,
                game,
                loader,
            } => {
                let (game, loader) = wait_target(&game, &loader)?;
                FavOp::Unwait {
                    project: id_ok(&project).then(|| project.to_ascii_lowercase())?,
                    game,
                    loader,
                }
            }
        })
    }
}

/// A folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub about: String,
    /// The catalog's project ids, in the folder's order.
    #[serde(default)]
    pub projects: Vec<String>,
}

/// A code the account gave one of its folders (stage 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavCode {
    pub code: String,
    pub folder: String,
    /// The notes show with the folder.
    #[serde(default)]
    pub notes: bool,
}

/// A version waited for: a project with no file yet for an installation's
/// game version and loader (empty for none).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavWait {
    pub project: String,
    pub game: String,
    #[serde(default)]
    pub loader: String,
}

impl FavWait {
    /// The mods' loaders the installation runs, as the catalog asks them.
    pub fn loaders(&self) -> Vec<String> {
        let kind =
            serde_json::from_value::<crate::loader::LoaderKind>(Value::from(self.loader.as_str()))
                .ok();
        super::content::Target {
            game: self.game.clone(),
            loader: kind,
            loader_version: None,
        }
        .mod_loaders()
        .iter()
        .map(|l| (*l).to_owned())
        .collect()
    }
}

/// All the folders and the notes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Favs {
    #[serde(default)]
    pub folders: Vec<FavFolder>,
    /// By project id.
    #[serde(default)]
    pub notes: BTreeMap<String, String>,
    /// The folders' codes; only the catalog makes them.
    #[serde(default)]
    pub codes: Vec<FavCode>,
    /// Friends' folders followed, by their codes.
    #[serde(default)]
    pub follows: Vec<String>,
    /// Versions waited for (stage 4).
    #[serde(default)]
    pub waits: Vec<FavWait>,
}

/// Puts the rows named first in that order and the rest after, as they were.
fn reorder<T>(rows: &mut Vec<T>, first: &[String], id: impl Fn(&T) -> &str) {
    let mut taken: Vec<Option<T>> = std::mem::take(rows).into_iter().map(Some).collect();
    let mut seen = HashSet::new();
    for wanted in first {
        if !seen.insert(wanted.as_str()) {
            continue;
        }
        if let Some(slot) = taken
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|row| id(row) == wanted))
            && let Some(row) = slot.take()
        {
            rows.push(row);
        }
    }
    rows.extend(taken.into_iter().flatten());
}

impl Favs {
    /// Applies a checked operation as the catalog does; `false` when it does
    /// not fit (no such folder, a folder full, too many folders).
    pub fn apply(&mut self, op: &FavOp) -> bool {
        match op {
            FavOp::Folder { id, name, about } => {
                if let Some(folder) = self.folders.iter_mut().find(|f| f.id == *id) {
                    folder.name.clone_from(name);
                    folder.about.clone_from(about);
                } else {
                    if self.folders.len() >= MAX_FOLDERS {
                        return false;
                    }
                    self.folders.push(FavFolder {
                        id: id.clone(),
                        name: name.clone(),
                        about: about.clone(),
                        projects: Vec::new(),
                    });
                }
            }
            FavOp::Drop { id } => {
                let before = self.folders.len();
                self.folders.retain(|f| f.id != *id);
                if self.folders.len() == before {
                    return false;
                }
                self.codes.retain(|c| c.folder != *id);
                self.forget_loose_notes();
            }
            FavOp::Add { folder, project } => {
                let Some(folder) = self.folders.iter_mut().find(|f| f.id == *folder) else {
                    return false;
                };
                if folder.projects.contains(project) {
                    return true;
                }
                if folder.projects.len() >= MAX_ITEMS {
                    return false;
                }
                folder.projects.push(project.clone());
            }
            FavOp::Remove { folder, project } => {
                let Some(folder) = self.folders.iter_mut().find(|f| f.id == *folder) else {
                    return false;
                };
                folder.projects.retain(|p| p != project);
                self.forget_loose_notes();
            }
            FavOp::Note { project, note } => {
                if note.is_empty() {
                    self.notes.remove(project);
                } else if self.saved(project) {
                    self.notes.insert(project.clone(), note.clone());
                } else {
                    return false;
                }
            }
            FavOp::Order { folder, projects } => {
                let Some(folder) = self.folders.iter_mut().find(|f| f.id == *folder) else {
                    return false;
                };
                reorder(&mut folder.projects, projects, String::as_str);
            }
            FavOp::Folders { ids } => reorder(&mut self.folders, ids, |f| f.id.as_str()),
            FavOp::Follow { code } => {
                if self.follows.contains(code) {
                    return true;
                }
                if self.follows.len() >= MAX_FOLLOWS || self.codes.iter().any(|c| c.code == *code) {
                    return false;
                }
                self.follows.push(code.clone());
            }
            FavOp::Unfollow { code } => self.follows.retain(|c| c != code),
            FavOp::Wait {
                project,
                game,
                loader,
            } => {
                let wait = FavWait {
                    project: project.clone(),
                    game: game.clone(),
                    loader: loader.clone(),
                };
                if self.waits.contains(&wait) {
                    return true;
                }
                if self.waits.len() >= MAX_WAITS {
                    return false;
                }
                self.waits.push(wait);
            }
            FavOp::Unwait {
                project,
                game,
                loader,
            } => self
                .waits
                .retain(|w| !(w.project == *project && w.game == *game && w.loader == *loader)),
        }
        true
    }

    /// Whether some folder keeps the project.
    pub fn saved(&self, project: &str) -> bool {
        self.folders
            .iter()
            .any(|f| f.projects.iter().any(|p| p == project))
    }

    fn forget_loose_notes(&mut self) {
        let saved: HashSet<&str> = self
            .folders
            .iter()
            .flat_map(|f| f.projects.iter().map(String::as_str))
            .collect();
        self.notes
            .retain(|project, _| saved.contains(project.as_str()));
    }

    /// The folders as the catalog answers them, read strictly: ids checked,
    /// texts cleaned, lists bounded; anything else is left out.
    fn from_answer(value: &Value) -> Self {
        let mut favs = Favs::default();
        let mut ids = HashSet::new();
        for folder in value["folders"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_FOLDERS)
        {
            let Some(id) = folder["id"].as_str().filter(|i| id_ok(i)) else {
                continue;
            };
            let name = text(folder["name"].as_str().unwrap_or_default(), MAX_NAME);
            if name.is_empty() || !ids.insert(id.to_owned()) {
                continue;
            }
            let mut seen = HashSet::new();
            let projects = folder["projects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|p| id_ok(p) && seen.insert(p.to_owned()))
                .take(MAX_ITEMS)
                .map(str::to_owned)
                .collect();
            favs.folders.push(FavFolder {
                id: id.to_owned(),
                name,
                about: text(folder["about"].as_str().unwrap_or_default(), MAX_TEXT),
                projects,
            });
        }
        if let Some(notes) = value["notes"].as_object() {
            for (project, note) in notes.iter().take(MAX_FOLDERS * MAX_ITEMS) {
                let note = text(note.as_str().unwrap_or_default(), MAX_TEXT);
                if id_ok(project) && !note.is_empty() && favs.saved(project) {
                    favs.notes.insert(project.clone(), note);
                }
            }
        }
        let mut codes = HashSet::new();
        for found in value["codes"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_CODES)
        {
            let code = found["code"].as_str().and_then(super::share::read_code);
            let folder = found["folder"].as_str().filter(|f| ids.contains(*f));
            if let (Some(code), Some(folder)) = (code, folder)
                && codes.insert(code.clone())
                && !favs.codes.iter().any(|c| c.folder == folder)
            {
                favs.codes.push(FavCode {
                    code,
                    folder: folder.to_owned(),
                    notes: found["notes"] == true,
                });
            }
        }
        let mut followed = HashSet::new();
        favs.follows = value["follows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(super::share::read_code)
            .filter(|c| !codes.contains(c) && followed.insert(c.clone()))
            .take(MAX_FOLLOWS)
            .collect();
        let mut waited = HashSet::new();
        favs.waits = value["waits"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| {
                let project = w["project"].as_str().filter(|p| id_ok(p))?;
                let (game, loader) = wait_target(
                    w["game"].as_str()?,
                    w["loader"].as_str().unwrap_or_default(),
                )?;
                Some(FavWait {
                    project: project.to_ascii_lowercase(),
                    game,
                    loader,
                })
            })
            .filter(|w| waited.insert(w.clone()))
            .take(MAX_WAITS)
            .collect();
        favs
    }

    /// The file's folders, made sound: what the catalog would not keep goes.
    fn sound(mut self) -> Self {
        let value = serde_json::to_value(&self).unwrap_or(Value::Null);
        self = Self::from_answer(&value);
        self
    }
}

/// What `favourites.json` keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stored {
    #[serde(default)]
    pub schema_version: u64,
    /// The launcher account these folders are a copy of; none while they
    /// were never synced.
    #[serde(default)]
    pub account: Option<String>,
    /// The account's revision the copy is of.
    #[serde(default)]
    pub rev: i64,
    #[serde(default)]
    pub favs: Favs,
    /// Changes the catalog has not taken yet, oldest first.
    #[serde(default)]
    pub pending: Vec<FavOp>,
}

fn path(root: &DataRoot) -> PathBuf {
    root.path().join(FILE)
}

/// The folders kept here; none when there is no file or it is not one the
/// launcher wrote (it is kept aside as corrupt).
pub fn load(root: &DataRoot) -> Stored {
    use crate::storage::document::{Loaded, load_limited};
    match load_limited::<Stored>(&path(root), None, MAX_FILE_BYTES) {
        Ok(Loaded::Valid(mut stored)) => {
            stored.favs = stored.favs.sound();
            stored.pending = stored
                .pending
                .into_iter()
                .filter_map(FavOp::checked)
                .collect();
            stored.account = stored.account.filter(|a| id_ok(a));
            stored
        }
        _ => Stored::default(),
    }
}

pub fn save(root: &DataRoot, stored: &Stored) -> LauncherResult<()> {
    let mut stored = stored.clone();
    stored.schema_version = SCHEMA;
    // A file not read this time was taken for none: it is not written over.
    if let Some(e) = crate::storage::document::kept_from_writing(&path(root), MAX_FILE_BYTES) {
        return Err(LauncherError::from_io(&e, "Saving favourites"));
    }
    crate::storage::document::save(&path(root), &stored, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving favourites"))
}

/// Changes the folders here and keeps the changes to send; the operations
/// are checked already. Returns how many applied.
pub fn change(stored: &mut Stored, ops: &[FavOp]) -> usize {
    let mut applied = 0;
    // A project that found no room in its new folder stays where it was: a move is
    // an add and a remove, and the remove waits on the add.
    let mut not_added: Vec<&str> = Vec::new();
    for op in ops {
        if let FavOp::Remove { project, .. } = op
            && not_added.contains(&project.as_str())
        {
            continue;
        }
        if !stored.favs.apply(op) {
            if let FavOp::Add { project, .. } = op {
                not_added.push(project);
            }
            continue;
        }
        applied += 1;
        // A new order says all of it: one waiting for the same folder (or of the
        // folders) goes.
        match op {
            FavOp::Order { folder, .. } => stored
                .pending
                .retain(|p| !matches!(p, FavOp::Order { folder: f, .. } if f == folder)),
            FavOp::Folders { .. } => {
                stored
                    .pending
                    .retain(|p| !matches!(p, FavOp::Folders { .. }));
            }
            _ => {}
        }
        stored.pending.push(op.clone());
    }
    if stored.pending.len() > MAX_PENDING {
        let extra = stored.pending.len() - MAX_PENDING;
        stored.pending.drain(..extra);
    }
    applied
}

/// What the interface shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavsView {
    pub folders: Vec<FavFolder>,
    pub notes: BTreeMap<String, String>,
    pub codes: Vec<FavCode>,
    pub follows: Vec<String>,
    pub waits: Vec<FavWait>,
    /// Kept in the launcher account (signed in).
    pub signed_in: bool,
    /// Changes not in the account yet (offline, or signed out).
    pub waiting: usize,
}

pub fn view(stored: &Stored, signed_in: bool) -> FavsView {
    FavsView {
        folders: stored.favs.folders.clone(),
        notes: stored.favs.notes.clone(),
        codes: stored.favs.codes.clone(),
        follows: stored.favs.follows.clone(),
        waits: stored.favs.waits.clone(),
        signed_in,
        waiting: stored.pending.len(),
    }
}

/// What the catalog said to a request of changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub before: i64,
    pub rev: i64,
    pub skipped: usize,
}

impl Sent {
    fn from(value: &Value) -> Option<Self> {
        Some(Self {
            before: value["before"].as_i64()?,
            rev: value["rev"].as_i64()?,
            skipped: value["skipped"].as_array()?.len(),
        })
    }
}

/// The newest version of a project for an installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavFit {
    pub version_id: String,
    pub number: String,
}

/// A project of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavCard {
    #[serde(flatten)]
    pub hit: Hit,
    /// With an installation: the version that fits it, if one does.
    pub fit: Option<FavFit>,
    /// With an installation: the launcher put the project in it already.
    pub installed: bool,
}

/// The cards of a folder's projects.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavCards {
    pub cards: Vec<FavCard>,
    /// Projects the catalog does not show any more.
    pub gone: Vec<String>,
}

fn fit_of(value: &Value) -> Option<FavFit> {
    let version_id = value["id"].as_str().filter(|v| our_id(v))?.to_owned();
    Some(FavFit {
        version_id,
        number: super::line(value["number"].as_str().unwrap_or_default(), 64),
    })
}

/// The cards in a catalog answer, in its order.
pub fn cards_of(value: &Value, cards: &mut FavCards) {
    for found in value["projects"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_ITEMS)
    {
        if let Some(hit) = Hit::from(found) {
            cards.cards.push(FavCard {
                hit,
                fit: fit_of(&found["fit"]),
                installed: false,
            });
        }
    }
    cards.gone.extend(
        value["gone"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|p| id_ok(p))
            .take(MAX_ITEMS)
            .map(str::to_owned),
    );
}

impl Client {
    /// The account's folders; `None` when the catalog says they are the same
    /// as at `since`.
    pub async fn favs<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        since: Option<i64>,
    ) -> LauncherResult<Option<(i64, Favs)>> {
        let path = match since {
            Some(rev) => format!("/v1/favs?since={rev}"),
            None => "/v1/favs".to_owned(),
        };
        let value = self
            .with_token(app, self.http.get(Self::url(&path)))
            .await?;
        let rev = value["rev"].as_i64().ok_or_else(server)?;
        if value["same"] == true {
            return Ok(None);
        }
        Ok(Some((rev, Favs::from_answer(&value))))
    }

    /// Sends up to [`MAX_OPS`] changes to the account.
    pub async fn send_favs<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        ops: &[FavOp],
    ) -> LauncherResult<Sent> {
        let body = json!({ "ops": ops });
        let value = self
            .with_token(app, self.http.post(Self::url("/v1/favs")).json(&body))
            .await?;
        Sent::from(&value).ok_or_else(server)
    }

    /// The cards of up to [`MAX_CARDS`] projects, with the version of each
    /// that fits the installation when one is named.
    pub async fn fav_cards(
        &self,
        projects: &[String],
        target: Option<&super::content::Target>,
    ) -> LauncherResult<FavCards> {
        let mut cards = FavCards::default();
        let mut seen = HashSet::new();
        let projects: Vec<&String> = projects
            .iter()
            .filter(|p| id_ok(p) && seen.insert(p.as_str()))
            .take(MAX_CARDS)
            .collect();
        for chunk in projects.chunks(MAX_ITEMS) {
            let mut body = json!({ "projects": chunk });
            if let Some(target) = target {
                body["game"] = target.game.clone().into();
                body["loaders"] = target.mod_loaders().into();
            }
            let value = self
                .send(
                    self.http.post(Self::url("/v1/favs/projects")).json(&body),
                    MAX_ANSWER_BYTES,
                )
                .await?;
            cards_of(&value, &mut cards);
        }
        Ok(cards)
    }
}

/// A friend's folder as its code shows it: never whose it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavShared {
    pub code: String,
    pub name: String,
    pub about: String,
    pub projects: Vec<String>,
    /// Shown only when the owner shows them.
    pub notes: BTreeMap<String, String>,
}

impl FavShared {
    /// The catalog's answer, read as strictly as the account's own folders.
    fn from(code: &str, value: &Value) -> Option<Self> {
        let name = text(value["name"].as_str()?, MAX_NAME);
        if name.is_empty() {
            return None;
        }
        let mut seen = HashSet::new();
        let projects: Vec<String> = value["projects"]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|p| id_ok(p) && seen.insert((*p).to_owned()))
            .take(MAX_ITEMS)
            .map(str::to_owned)
            .collect();
        let notes = value["notes"]
            .as_object()
            .into_iter()
            .flatten()
            .take(MAX_ITEMS)
            .filter_map(|(project, note)| {
                let note = text(note.as_str()?, MAX_TEXT);
                (seen.contains(project) && !note.is_empty()).then(|| (project.clone(), note))
            })
            .collect();
        Some(Self {
            code: code.to_owned(),
            name,
            about: text(value["about"].as_str().unwrap_or_default(), MAX_TEXT),
            projects,
            notes,
        })
    }
}

fn no_folder() -> LauncherError {
    LauncherError::invalid_input("There’s no folder with this code. Check the code and try again.")
}

impl Client {
    /// The folder's code, made when it has none; `notes` says whether the
    /// notes show with it.
    pub async fn fav_code<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        folder: &str,
        notes: bool,
    ) -> LauncherResult<String> {
        if !id_ok(folder) {
            return Err(LauncherError::invalid_input(
                "The launcher can’t change your favorites this way.",
            ));
        }
        let body = json!({ "folder": folder, "notes": notes });
        let value = self
            .with_token(app, self.http.post(Self::url("/v1/favs/codes")).json(&body))
            .await?;
        value["code"]
            .as_str()
            .and_then(super::share::read_code)
            .ok_or_else(server)
    }

    /// Takes a folder's code back: it stops opening at once.
    pub async fn drop_fav_code<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
    ) -> LauncherResult<()> {
        let code = super::share::read_code(code).ok_or_else(no_folder)?;
        self.with_token(
            app,
            self.http
                .delete(Self::url(&format!("/v1/favs/codes/{code}"))),
        )
        .await
        .map(|_| ())
    }

    /// The folder a code leads to; no account is needed to read one.
    pub async fn fav_shared(&self, code: &str) -> LauncherResult<FavShared> {
        let code = super::share::read_code(code).ok_or_else(no_folder)?;
        let (status, value) = Self::answer(
            self.http.get(Self::url(&format!("/v1/favs/codes/{code}"))),
            MAX_ANSWER_BYTES,
        )
        .await?;
        match status {
            200 => FavShared::from(&code, &value).ok_or_else(server),
            404 => Err(no_folder()),
            429 => Err(LauncherError::new(
                crate::error::ErrorCode::RateLimited,
                "You’ve tried too many codes in a short time. Try again in an hour.",
            )),
            _ => Err(server()),
        }
    }
}

/// Marks the cards whose projects the launcher put into the installation.
pub fn mark_installed(cards: &mut FavCards, installed: &HashMap<String, super::mood::Installed>) {
    for card in &mut cards.cards {
        card.installed = installed.contains_key(&card.hit.id);
    }
}

/// The catalog's bound on one request's body, less room for its wrapping.
const MAX_BODY: usize = 30 * 1024;

/// How many of the first waiting changes go in one request: up to [`MAX_OPS`] and
/// [`MAX_BODY`] bytes, and at least one.
fn batch(pending: &[FavOp]) -> usize {
    let mut size = 0;
    let mut take = 0;
    for op in pending.iter().take(MAX_OPS) {
        size += serde_json::to_vec(op).map_or(MAX_BODY, |b| b.len() + 1);
        if take > 0 && size > MAX_BODY {
            break;
        }
        take += 1;
    }
    take
}

/// Brings the copy here and the account together: the changes waiting go
/// first, then the account's folders come when they changed. A copy of
/// another account's folders is dropped first. Saves after each step, so a
/// failure halfway loses nothing.
pub async fn sync<R: Runtime>(
    client: &Client,
    app: &AppHandle<R>,
    root: &DataRoot,
    stored: &mut Stored,
    account: &str,
) -> LauncherResult<()> {
    if stored.account.as_deref() != Some(account) {
        if stored.account.is_some() {
            *stored = Stored::default();
        }
        stored.account = Some(account.to_owned());
        stored.rev = -1;
        save(root, stored)?;
    }
    while !stored.pending.is_empty() {
        let take = batch(&stored.pending);
        let sent = match client.send_favs(app, &stored.pending[..take]).await {
            Ok(sent) => sent,
            // The catalog refused these as wrong: sent again they would be refused
            // again, and everything after them would wait for ever.
            Err(e) if e.code == crate::error::ErrorCode::InvalidInput => {
                stored.pending.drain(..take);
                stored.rev = -1;
                save(root, stored)?;
                continue;
            }
            Err(e) => return Err(e),
        };
        stored.pending.drain(..take);
        // Only our own changes since the copy: it is what the account has.
        stored.rev = if sent.before == stored.rev && sent.skipped == 0 {
            sent.rev
        } else {
            -1
        };
        save(root, stored)?;
    }
    let since = (stored.rev >= 0).then_some(stored.rev);
    if let Some((rev, favs)) = client.favs(app, since).await? {
        stored.rev = rev;
        stored.favs = favs;
        save(root, stored)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: &str = "0b9d6a3e-2f4c-4f7e-9a1b-3c5d7e9f1a2b";
    const P: &str = "1b9d6a3e-2f4c-4f7e-9a1b-3c5d7e9f1a2b";
    const Q: &str = "2b9d6a3e-2f4c-4f7e-9a1b-3c5d7e9f1a2b";

    fn folder(id: &str, name: &str) -> FavOp {
        FavOp::Folder {
            id: id.into(),
            name: name.into(),
            about: String::new(),
        }
    }

    #[test]
    fn waiting_orders_merge_and_a_request_stays_under_the_catalogs_bound() {
        let mut stored = Stored::default();
        change(&mut stored, &[folder(F, "Big")]);
        let projects: Vec<String> = (0..400)
            .map(|n| format!("{n:08x}-2f4c-4f7e-9a1b-3c5d7e9f1a2b"))
            .collect();
        let adds: Vec<FavOp> = projects
            .iter()
            .map(|p| FavOp::Add {
                folder: F.into(),
                project: p.clone(),
            })
            .collect();
        change(&mut stored, &adds);
        for turn in 0..10 {
            let mut order = projects.clone();
            order.rotate_left(turn + 1);
            change(
                &mut stored,
                &[FavOp::Order {
                    folder: F.into(),
                    projects: order,
                }],
            );
        }
        let orders = stored
            .pending
            .iter()
            .filter(|p| matches!(p, FavOp::Order { .. }))
            .count();
        assert_eq!(orders, 1);
        let mut left = &stored.pending[..];
        while !left.is_empty() {
            let take = batch(left);
            assert!((1..=MAX_OPS).contains(&take));
            let body = serde_json::to_vec(&serde_json::json!({ "ops": &left[..take] })).unwrap();
            assert!(body.len() <= 32 * 1024, "{}", body.len());
            left = &left[take..];
        }
    }

    #[test]
    fn operations_are_checked_and_cleaned() {
        assert_eq!(
            folder(F, " Optimization\u{202E}\u{0} ").checked(),
            Some(folder(F, "Optimization"))
        );
        assert_eq!(
            FavOp::Drop {
                id: F.to_uppercase()
            }
            .checked(),
            Some(FavOp::Drop { id: F.into() })
        );
        for junk in [
            folder(F, ""),
            folder(F, "\u{202E}\u{200B}"),
            folder("../etc", "x"),
            FavOp::Add {
                folder: F.into(),
                project: "sodium".into(),
            },
            FavOp::Note {
                project: "' OR 1=1 --".into(),
                note: "x".into(),
            },
            FavOp::Order {
                folder: F.into(),
                projects: vec![P.into(); MAX_ITEMS + 1],
            },
            FavOp::Folders {
                ids: vec!["x".into()],
            },
        ] {
            assert_eq!(junk.clone().checked(), None, "{junk:?}");
        }
        let Some(FavOp::Folder { name, .. }) = folder(F, &"x".repeat(500)).checked() else {
            panic!("refused");
        };
        assert_eq!(name.chars().count(), MAX_NAME);
        assert!(serde_json::from_str::<FavOp>(r#"{"op":"drop","id":"x","more":1}"#).is_err());
    }

    #[test]
    fn a_move_into_a_full_folder_leaves_the_project_where_it_was() {
        let mut stored = Stored::default();
        change(&mut stored, &[folder(F, "Full"), folder(Q, "Small")]);
        let adds: Vec<FavOp> = (0..MAX_ITEMS)
            .map(|n| FavOp::Add {
                folder: F.into(),
                project: format!("{n:08x}-2f4c-4f7e-9a1b-3c5d7e9f1a2b"),
            })
            .chain([FavOp::Add {
                folder: Q.into(),
                project: P.into(),
            }])
            .collect();
        change(&mut stored, &adds);
        let moved = [
            FavOp::Add {
                folder: F.into(),
                project: P.into(),
            },
            FavOp::Remove {
                folder: Q.into(),
                project: P.into(),
            },
        ];
        assert_eq!(change(&mut stored, &moved), 0);
        assert_eq!(stored.favs.folders[1].projects, [P]);
    }

    #[test]
    fn folders_change_as_the_catalog_changes_them() {
        let mut stored = Stored::default();
        let ops = [
            folder(F, "Optimization"),
            FavOp::Add {
                folder: F.into(),
                project: P.into(),
            },
            FavOp::Add {
                folder: F.into(),
                project: Q.into(),
            },
            FavOp::Add {
                folder: F.into(),
                project: P.into(),
            },
            FavOp::Note {
                project: P.into(),
                note: "with Lithium".into(),
            },
            FavOp::Note {
                project: F.into(),
                note: "not saved".into(),
            },
            FavOp::Add {
                folder: P.into(),
                project: P.into(),
            },
        ];
        assert_eq!(change(&mut stored, &ops), 5);
        assert_eq!(stored.pending.len(), 5);
        assert_eq!(stored.favs.folders[0].projects, [P, Q]);
        assert_eq!(stored.favs.notes[P], "with Lithium");
        change(
            &mut stored,
            &[FavOp::Order {
                folder: F.into(),
                projects: vec![Q.into(), F.into()],
            }],
        );
        assert_eq!(stored.favs.folders[0].projects, [Q, P]);
        change(
            &mut stored,
            &[FavOp::Remove {
                folder: F.into(),
                project: P.into(),
            }],
        );
        assert!(stored.favs.notes.is_empty());
        // At most 50 folders, 500 projects.
        let mut favs = Favs::default();
        for n in 0..=MAX_FOLDERS {
            let id = format!("00000000-0000-4000-8000-{n:012}");
            assert_eq!(favs.apply(&folder(&id, "x")), n < MAX_FOLDERS);
        }
        let first = favs.folders[0].id.clone();
        for n in 0..=MAX_ITEMS {
            let project = format!("10000000-0000-4000-8000-{n:012}");
            assert_eq!(
                favs.apply(&FavOp::Add {
                    folder: first.clone(),
                    project
                }),
                n < MAX_ITEMS
            );
        }
    }

    #[test]
    fn codes_and_followed_folders_are_read_strictly() {
        let answer = json!({
            "rev": 2,
            "folders": [{ "id": F, "name": "Speed", "projects": [P] }],
            "codes": [
                { "code": "k7qm-3xrp", "folder": F, "notes": true },
                { "code": "K7QM3XRQ", "folder": F },
                { "code": "BADCODE0", "folder": F },
                { "code": "K7QM3XRR", "folder": Q },
            ],
            "follows": ["F4QK7MZR", "f4qk-7mzr", "K7QM3XRP", "' OR 1=1", 7],
        });
        let favs = Favs::from_answer(&answer);
        assert_eq!(
            favs.codes,
            [FavCode {
                code: "K7QM3XRP".into(),
                folder: F.into(),
                notes: true
            }]
        );
        // Each once, never an own code.
        assert_eq!(favs.follows, ["F4QK7MZR"]);
        // The file's copy is made sound the same way.
        assert_eq!(favs.clone().sound(), favs);

        let mut stored = Stored {
            favs,
            ..Stored::default()
        };
        let follow = |code: &str| FavOp::Follow { code: code.into() };
        assert_eq!(follow("f4qk 7mzr").checked(), Some(follow("F4QK7MZR")));
        assert_eq!(follow("../etc").checked(), None);
        assert_eq!(change(&mut stored, &[follow("K7QM3XRP")]), 0);
        assert_eq!(change(&mut stored, &[follow("23456789")]), 1);
        assert_eq!(stored.favs.follows, ["F4QK7MZR", "23456789"]);
        change(
            &mut stored,
            &[FavOp::Unfollow {
                code: "F4QK7MZR".into(),
            }],
        );
        assert_eq!(stored.favs.follows, ["23456789"]);
        // A folder dropped takes its code.
        change(&mut stored, &[FavOp::Drop { id: F.into() }]);
        assert!(stored.favs.codes.is_empty());
    }

    #[test]
    fn a_friends_folder_shows_only_what_it_should() {
        let answer = json!({
            "code": "F4QK7MZR",
            "name": " Speed\u{202E} ",
            "about": "<script>",
            "projects": [P, P, "x", Q],
            "notes": { P: "take\u{0} it", "x": "bad", F: "not in it" },
            "account": "someone",
        });
        let shared = FavShared::from("F4QK7MZR", &answer).unwrap();
        assert_eq!(shared.name, "Speed");
        assert_eq!(shared.about, "<script>");
        assert_eq!(shared.projects, [P, Q]);
        assert_eq!(shared.notes.len(), 1);
        assert_eq!(shared.notes[P], "take it");
        let shown = serde_json::to_string(&shared).unwrap();
        assert!(!shown.contains("someone"));
        assert_eq!(
            FavShared::from("F4QK7MZR", &json!({ "name": "", "projects": [] })),
            None
        );
        assert_eq!(FavShared::from("F4QK7MZR", &json!({ "name": "x" })), None);
    }

    #[test]
    fn the_catalogs_answer_is_read_strictly() {
        let answer = json!({
            "rev": 3,
            "folders": [
                { "id": F, "name": " Opt\u{202E} ", "about": "x".repeat(900), "projects": [P, P, "../x", Q] },
                { "id": F, "name": "twin", "projects": [] },
                { "id": "x", "name": "bad id", "projects": [] },
                { "id": Q, "name": "", "projects": [] },
            ],
            "notes": { P: "note\u{0}", Q: "", "x": "bad", F: "not saved" },
        });
        let favs = Favs::from_answer(&answer);
        assert_eq!(favs.folders.len(), 1);
        assert_eq!(favs.folders[0].name, "Opt");
        assert_eq!(favs.folders[0].about.chars().count(), MAX_TEXT);
        assert_eq!(favs.folders[0].projects, [P, Q]);
        assert_eq!(favs.notes.len(), 1);
        assert_eq!(favs.notes[P], "note");
    }

    #[test]
    fn cards_take_only_the_catalogs_ids_and_pictures() {
        let mut cards = FavCards::default();
        cards_of(
            &json!({
                "projects": [
                    { "id": P, "kind": "mod", "slug": "sodium", "title": "Sodium", "status": "ready",
                      "iconThumb": "https://evil.example/x.png",
                      "fit": { "id": Q, "number": "0.6" } },
                    { "id": Q, "kind": "mod", "slug": "lithium", "title": "Lithium", "status": "ready",
                      "fit": { "id": "../x", "number": "1" } },
                    { "id": "x", "kind": "mod", "slug": "bad" },
                ],
                "gone": [F, "../../etc"],
            }),
            &mut cards,
        );
        assert_eq!(cards.cards.len(), 2);
        assert_eq!(cards.cards[0].hit.icon, None);
        assert_eq!(
            cards.cards[0].fit,
            Some(FavFit {
                version_id: Q.into(),
                number: "0.6".into()
            })
        );
        assert_eq!(cards.cards[1].fit, None);
        assert_eq!(cards.gone, [F]);
    }

    #[test]
    fn a_file_is_read_leniently_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        assert_eq!(load(&root), Stored::default());
        let mut stored = Stored::default();
        change(
            &mut stored,
            &[
                folder(F, "Optimization"),
                FavOp::Add {
                    folder: F.into(),
                    project: P.into(),
                },
            ],
        );
        save(&root, &stored).unwrap();
        let back = load(&root);
        assert_eq!(back.favs, stored.favs);
        assert_eq!(back.pending, stored.pending);
        std::fs::write(dir.path().join(FILE), b"{ not json").unwrap();
        assert_eq!(load(&root), Stored::default());
    }

    #[test]
    fn favourites_of_a_newer_launcher_are_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let newer = br#"{"schemaVersion":9,"folders":"kept"}"#;
        std::fs::write(dir.path().join(FILE), newer).unwrap();
        let read = load(&root);
        assert_eq!(read, Stored::default());
        assert!(save(&root, &read).is_err());
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), newer);
    }

    #[test]
    fn versions_are_waited_for_strictly_and_boundedly() {
        let wait = |game: &str, loader: &str| FavOp::Wait {
            project: P.to_uppercase(),
            game: game.into(),
            loader: loader.into(),
        };
        assert_eq!(
            wait("1.21.1", "Fabric").checked(),
            Some(FavOp::Wait {
                project: P.into(),
                game: "1.21.1".into(),
                loader: "fabric".into(),
            })
        );
        assert!(wait("26.3-snapshot-8", "").checked().is_some());
        // Every loader the launcher installs, the rarer ones too.
        for loader in [
            "liteloader",
            "cleanroom",
            "ornithequilt",
            "lwjgl3ify",
            "labymod",
        ] {
            assert!(wait("1.12.2", loader).checked().is_some(), "{loader}");
        }
        for junk in [
            wait("", "fabric"),
            wait("1.21; DROP TABLE", "fabric"),
            wait(&"1".repeat(40), "fabric"),
            wait("1.21.1", "rift"),
            wait("1.21.1", "fabric\u{202E}"),
            FavOp::Unwait {
                project: "sodium".into(),
                game: "1.21.1".into(),
                loader: String::new(),
            },
        ] {
            assert_eq!(junk.clone().checked(), None, "{junk:?}");
        }

        let mut favs = Favs::default();
        let op = wait("1.21.1", "fabric").checked().unwrap();
        assert!(favs.apply(&op));
        assert!(favs.apply(&op));
        assert_eq!(favs.waits.len(), 1);
        for n in 1..MAX_WAITS {
            assert!(favs.apply(&wait(&format!("1.0.{n}"), "").checked().unwrap()));
        }
        assert!(!favs.apply(&wait("2.0", "").checked().unwrap()));
        assert!(favs.apply(&FavOp::Unwait {
            project: P.into(),
            game: "1.21.1".into(),
            loader: "fabric".into(),
        }));
        assert_eq!(favs.waits.len(), MAX_WAITS - 1);

        // The account's answer is read as strictly as the operations.
        let read = Favs::from_answer(&json!({
            "folders": [],
            "waits": [
                { "project": P, "game": "1.21.1", "loader": "fabric", "added": 1 },
                { "project": P, "game": "1.21.1", "loader": "fabric" },
                { "project": "../x", "game": "1.21.1", "loader": "" },
                { "project": P, "game": "1.21 1", "loader": "" },
                { "project": P, "game": "26.3", "loader": "rift" },
                { "project": P, "game": "26.3" },
            ],
        }));
        assert_eq!(
            read.waits,
            [
                FavWait {
                    project: P.into(),
                    game: "1.21.1".into(),
                    loader: "fabric".into(),
                },
                FavWait {
                    project: P.into(),
                    game: "26.3".into(),
                    loader: String::new(),
                },
            ]
        );
    }
}
