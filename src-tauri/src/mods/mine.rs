//! "Mine" in Mods (stage 4): what the player shared, from the catalog's
//! list of their own projects and codes, matched with the installations and
//! files on this computer, and what they could share next.
//!
//! An installation remembers a print of its files when it is shared
//! ([`print`]): when the print now differs, its row says "Changed" and offers
//! the update. A player's own file is found on disk by its SHA-1.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::OwnPack;
use super::content::{self, ContentItem, Installer};
use super::share::Share;
use crate::storage::paths::{DataRoot, InstanceId};

/// Rows of each list at most.
pub const MAX_ROWS: usize = 100;
/// Installations whose files are read for "Changed" and own files at most.
const MAX_INSTALLATIONS: usize = 60;
/// Own files hashed per installation at most.
const MAX_OWN_FILES: usize = 40;

/// One thing the player shared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shared {
    pub project: String,
    pub title: String,
    /// `modpack`, or an own file's kind.
    pub kind: String,
    /// friends, link or all.
    pub who: String,
    /// ready, hidden, removed, importing, unlisted, or `room` for a pack
    /// shared by a code.
    pub status: String,
    pub downloads: u64,
    pub icon: Option<String>,
    pub checking: bool,
    /// Its latest version number.
    pub latest: Option<String>,
    /// The code friends and a link use.
    pub code: Option<String>,
    /// The installation it came from, on this computer.
    pub instance_id: Option<String>,
    /// An own file's path in that installation.
    pub path: Option<String>,
    /// The installation's files changed since it was shared.
    pub changed: bool,
}

/// Something of the player's that could be shared: an installation with
/// mods, or an own file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ready {
    /// `modpack` for an installation, or the file's kind.
    pub kind: String,
    pub title: String,
    pub instance_id: String,
    /// An own file's path; `None` for the installation itself.
    pub path: Option<String>,
    /// For an installation: its mods, resource packs and shaders, and how
    /// many of them are the player's own.
    pub files: u32,
    pub own: u32,
    pub size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mine {
    pub shared: Vec<Shared>,
    pub ready: Vec<Ready>,
}

/// What this computer knows of one installation.
pub struct Local {
    pub id: InstanceId,
    pub name: String,
    pub items: Vec<ContentItem>,
    /// Its own files' SHA-1, by path.
    pub own: Vec<(String, String)>,
    /// The print of its files now.
    pub print: String,
    /// The pack it was shared as, and the print then: by a code
    /// (`share::Record`) or to everyone (`ContentLock::published`).
    pub room: Option<(String, String)>,
    pub shown: Option<(String, String)>,
    /// Who the code's pack went to: friends or link.
    pub room_who: Option<String>,
}

/// The kind an own file shares as, by its folder.
pub fn file_kind(folder: &str) -> Option<&'static str> {
    match folder {
        "mods" => Some("mod"),
        "resourcepacks" => Some("resourcepack"),
        "shaderpacks" => Some("shader"),
        _ => None,
    }
}

/// Whether an own file can go as one, as `own_file::resolve` takes it: switched
/// on, a `.jar` in `mods/` or a `.zip` in the packs' folders, within the size.
fn shareable(item: &ContentItem) -> bool {
    let Some(kind) = file_kind(&item.folder) else {
        return false;
    };
    let wanted = if kind == "mod" { ".jar" } else { ".zip" };
    item.enabled
        && !item.directory
        && !content::is_launcher_mod(&item.path)
        && item.path.to_ascii_lowercase().ends_with(wanted)
        && item.size > 0
        && item.size <= super::own_file::MAX_FILE
}

/// A print of what an installation would pass on: each catalog file by its
/// SHA-256 and each own file by its SHA-1 (or size), turned off ones left
/// out. Sixteen hex digits; equal files, equal print.
pub fn print(
    lock: &content::ContentLock,
    items: &[ContentItem],
    own: &[(String, String)],
) -> String {
    use sha2::Digest as _;
    let own: HashMap<&str, &str> = own.iter().map(|(p, h)| (p.as_str(), h.as_str())).collect();
    let mut lines: Vec<String> = items
        .iter()
        .filter(|i| i.enabled && !content::is_launcher_mod(&i.path))
        .map(|i| {
            let sum = lock
                .at(content::enabled_form(&i.path))
                .map(|l| l.sha256.clone())
                .or_else(|| own.get(i.path.as_str()).map(|h| (*h).to_owned()))
                .unwrap_or_else(|| format!("size:{}", i.size));
            format!("{}\t{sum}", i.path)
        })
        .collect();
    lines.sort();
    let digest = sha2::Sha256::digest(lines.join("\n").as_bytes());
    hex::encode(&digest[..8])
}

/// Reads one installation: its content, own files' SHA-1 and its print.
pub fn local(installer: &Installer, root: &DataRoot, id: InstanceId, name: &str) -> Local {
    let lock = content::load_lock(root, id);
    let items = content::list(root, id).items;
    let game = root.game_dir(id);
    let own: Vec<(String, String)> = items
        .iter()
        .filter(|i| i.project_id.is_none() && shareable(i))
        .take(MAX_OWN_FILES)
        .filter_map(|i| Some((i.path.clone(), installer.sha1_of(&game, &i.path)?)))
        .collect();
    let print = print(&lock, &items, &own);
    // A co-author's record names the owner's pack, not one of the player's.
    let record = super::share::record(root, id).filter(|r| !r.author);
    let room_who = record.as_ref().map(|r| r.who.clone());
    let room = record.map(|r| (r.project, r.print));
    let shown = lock
        .published
        .clone()
        .map(|p| (p, lock.published_print.clone().unwrap_or_default()));
    Local {
        id,
        name: name.to_owned(),
        items,
        own,
        print,
        room,
        shown,
        room_who,
    }
}

/// The installations to read, newest first, at most [`MAX_INSTALLATIONS`].
pub fn installations(snapshot: &[crate::state::dto::InstanceSummary]) -> Vec<(InstanceId, String)> {
    let mut list: Vec<_> = snapshot
        .iter()
        .map(|i| (i.id, i.display_name.clone(), i.created_at))
        .collect();
    list.sort_by_key(|b| std::cmp::Reverse(b.2));
    list.into_iter()
        .take(MAX_INSTALLATIONS)
        .map(|(id, name, _)| (id, name))
        .collect()
}

/// Joins the catalog's lists with this computer's installations.
pub fn join(own: Vec<OwnPack>, codes: Vec<Share>, locals: &[Local]) -> Mine {
    let mut shared: Vec<Shared> = Vec::new();
    // Own files already shared, by SHA-1: a copy in another installation is the same file.
    let mut sent: HashSet<String> = HashSet::new();
    for pack in own.into_iter().filter(|p| p.status != "removed") {
        if let Some(sha1) = &pack.sha1 {
            sent.insert(sha1.clone());
        }
        let who = pack.who.clone().unwrap_or_else(|| "all".to_owned());
        shared.push(Shared {
            project: pack.id,
            title: pack.title,
            kind: pack.kind,
            who,
            status: pack.status,
            downloads: pack.downloads,
            icon: pack.icon,
            checking: pack.checking,
            latest: pack.latest,
            code: None,
            instance_id: None,
            path: None,
            changed: false,
        });
        if let (Some(sha1), Some(row)) = (pack.sha1, shared.last_mut())
            && let Some((local, path)) = locals.iter().find_map(|l| {
                l.own
                    .iter()
                    .find(|(_, h)| *h == sha1)
                    .map(|(p, _)| (l, p.clone()))
            })
        {
            row.instance_id = Some(local.id.to_string());
            row.path = Some(path);
        }
    }
    // A code leads to an own file listed above, or to a pack for friends.
    let mut seen: HashSet<String> = HashSet::new();
    for code in codes {
        if !seen.insert(code.project.clone()) {
            continue;
        }
        if let Some(row) = shared.iter_mut().find(|r| r.project == code.project) {
            row.code = Some(code.code);
            continue;
        }
        let kind = code
            .file
            .as_ref()
            .map_or_else(|| "modpack".to_owned(), |f| f.kind.clone());
        shared.push(Shared {
            project: code.project,
            title: code.title,
            kind,
            who: "link".to_owned(),
            status: "room".to_owned(),
            downloads: 0,
            icon: code.file.as_ref().and_then(|f| f.icon.clone()),
            checking: code.file.as_ref().is_some_and(|f| f.checking),
            latest: None,
            code: Some(code.code),
            instance_id: None,
            path: None,
            changed: false,
        });
    }
    // Packs: the installation they came from, and whether it changed since.
    for row in shared.iter_mut().filter(|r| r.kind == "modpack") {
        let found = locals.iter().find_map(|l| {
            let (by, then) = if row.status == "room" {
                &l.room
            } else {
                &l.shown
            }
            .as_ref()?;
            (*by == row.project).then_some((l, then))
        });
        if let Some((local, then)) = found {
            row.instance_id = Some(local.id.to_string());
            row.changed = !then.is_empty() && *then != local.print;
            if row.status == "room"
                && let Some(who) = &local.room_who
            {
                row.who.clone_from(who);
            }
        }
    }
    // What could be shared is read from the whole list, before it is cut to its rows.
    let ready = ready(&shared, &sent, locals);
    shared.truncate(MAX_ROWS);
    Mine { ready, shared }
}

/// Installations with mods never shared, and own files not shared yet.
fn ready(shared: &[Shared], sent: &HashSet<String>, locals: &[Local]) -> Vec<Ready> {
    let mut offered: HashSet<&str> = HashSet::new();
    let files: HashSet<(&str, &str)> = shared
        .iter()
        .filter_map(|r| Some((r.instance_id.as_deref()?, r.path.as_deref()?)))
        .collect();
    let mut out = Vec::new();
    for local in locals {
        let id = local.id.to_string();
        let counted: Vec<&ContentItem> = local
            .items
            .iter()
            .filter(|i| i.enabled && !content::is_launcher_mod(&i.path))
            .collect();
        let pack_shared = shared
            .iter()
            .any(|r| r.kind == "modpack" && r.instance_id.as_deref() == Some(id.as_str()));
        if !pack_shared && !counted.is_empty() {
            out.push(Ready {
                kind: "modpack".to_owned(),
                title: local.name.clone(),
                instance_id: id.clone(),
                path: None,
                files: u32::try_from(counted.len()).unwrap_or(u32::MAX),
                own: u32::try_from(local.own.len()).unwrap_or(u32::MAX),
                size: 0,
            });
        }
        for (path, sha1) in &local.own {
            if files.contains(&(id.as_str(), path.as_str()))
                || sent.contains(sha1)
                || !offered.insert(sha1.as_str())
            {
                continue;
            }
            let Some(item) = local.items.iter().find(|i| &i.path == path) else {
                continue;
            };
            let Some(kind) = file_kind(&item.folder) else {
                continue;
            };
            out.push(Ready {
                kind: kind.to_owned(),
                title: item.title.clone().unwrap_or_else(|| item.name.clone()),
                instance_id: id.clone(),
                path: Some(path.clone()),
                files: 0,
                own: 0,
                size: item.size,
            });
        }
    }
    out.truncate(MAX_ROWS);
    out
}

#[cfg(test)]
#[path = "mine_tests.rs"]
mod tests;
