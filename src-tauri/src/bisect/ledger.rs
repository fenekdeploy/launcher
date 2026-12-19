//! `bisect.json`: what was on before a search, and where the search is.
//!
//! Written (through a temporary file and a rename, with the last good copy kept
//! beside it) before the first file is renamed and after every run, so a
//! launcher closed in the middle puts every file back, or goes on. A search
//! only ever renames the jars it lists, adding or taking away `.disabled`; it
//! deletes and downloads nothing. After putting them back it checks every one
//! by name and SHA-256 before the file goes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::mods::links::sha256_of;

use super::groups::{Graph, MAX_UNITS, UnitInfo, clean_id};
use super::search::Search;

pub const FILE: &str = "bisect.json";
const BACKUP: &str = "bisect.json.bak";
/// The ledger lists up to [`MAX_UNITS`] files with their mod IDs.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const DISABLED: &str = ".disabled";
/// The skins mod is the launcher's own and is never turned off.
const OURS: &str = "fenekskins-";
/// Bounds of reading the jars before a search.
const MAX_JAR_BYTES: u64 = crate::mods::links::MAX_JAR_BYTES;
const MAX_READ: Duration = Duration::from_secs(90);
/// Mod IDs and the name kept for one jar.
const MAX_IDS: usize = 16;
const MAX_NAME: usize = 96;
const MAX_SIGNATURE: usize = 300;

/// One jar a search may turn off, as it was before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    /// The file name in `mods/` when on.
    pub file: String,
    pub sha256: String,
    pub size: u64,
    /// The mods it gives, for a run that says one is missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// The first mod's own version (`0.6.2`), for the known broken versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// What the player sees: the catalog's title or the mod's ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The catalog project it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ledger {
    pub schema_version: u64,
    pub started_at: i64,
    /// The crash searched for (signature) and its kind.
    pub signature: String,
    pub kind: String,
    pub files: Vec<Entry>,
    pub graph: Graph,
    pub search: Search,
    /// Runs made and their time, in seconds.
    pub runs: u32,
    pub seconds: u64,
    /// Runs that showed neither the crash nor the menu.
    #[serde(default)]
    pub unclear: u32,
    /// Needs learned from runs.
    #[serde(default)]
    pub learned: u32,
    /// How long the game took to crash before the search, in seconds: a run
    /// waits a few times that for the menu.
    pub wait_seconds: u32,
    /// The run whose crash is searched for, so a report can name it.
    #[serde(default)]
    pub crash_run: Option<String>,
    /// "Find the culprit in this world": each run plays a copy of this world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<super::world::World>,
}

/// A run id as the launcher writes it: a lowercase hyphenated UUID.
pub fn run_id(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok_and(|u| u.hyphenated().to_string() == s)
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn plain_word(s: &str, max: usize) -> bool {
    s.len() <= max && !s.chars().any(char::is_control)
}

/// A jar of the player's a search may rename: a plain name, not ours.
pub fn searchable(name: &str) -> bool {
    crate::launch::crash::fix::plain_jar(name)
        && !name.to_ascii_lowercase().starts_with(OURS)
        && !crate::skins_mod::was_ours(name)
        // No NTFS stream (`a.jar:b.jar`), device or name Windows would trim.
        && !name.contains([':', '<', '>', '"', '|', '?', '*'])
        && !name.ends_with([' ', '.'])
        && !name.chars().any(char::is_control)
}

impl Ledger {
    /// Whether it is one this launcher could have written: every bound and index
    /// checked, so a damaged or planted file is never followed.
    pub fn is_sound(&self) -> bool {
        let mut names = BTreeSet::new();
        self.schema_version == crate::storage::document::SCHEMA_VERSION
            && !self.files.is_empty()
            && self.files.len() <= MAX_UNITS
            && self.files.iter().all(|e| {
                searchable(&e.file)
                    && names.insert(e.file.to_ascii_lowercase())
                    && hex64(&e.sha256)
                    && e.ids.len() <= MAX_IDS
                    && e.ids
                        .iter()
                        .all(|id| clean_id(id).as_deref() == Some(id.as_str()))
                    && e.title
                        .as_deref()
                        .is_none_or(|t| plain_word(t, MAX_NAME * 4))
                    && e.project.as_deref().is_none_or(|p| plain_word(p, 64))
            })
            && plain_word(&self.signature, MAX_SIGNATURE)
            && plain_word(&self.kind, 64)
            && self.graph.is_sound(self.files.len())
            && self.search.is_sound(self.graph.groups.len())
            && self.runs <= 1000
            && self.crash_run.as_deref().is_none_or(run_id)
            && self
                .world
                .as_ref()
                .is_none_or(super::world::World::is_sound)
    }

    pub fn path(instance_dir: &Path) -> PathBuf {
        instance_dir.join(FILE)
    }

    pub fn save(&self, instance_dir: &Path) -> std::io::Result<()> {
        crate::storage::document::save(
            &Self::path(instance_dir),
            self,
            Some(&instance_dir.join(BACKUP)),
        )
    }

    /// The ledger of an installation: `Ok(None)` when no search was left.
    /// A ledger that fails [`Ledger::is_sound`] counts as damaged.
    pub fn load(instance_dir: &Path) -> Result<Option<Self>, Damaged> {
        use crate::storage::document::{Loaded, load_limited};
        let backup = instance_dir.join(BACKUP);
        match load_limited::<Self>(&Self::path(instance_dir), Some(&backup), MAX_BYTES) {
            Ok(Loaded::Missing) => Ok(None),
            Ok(Loaded::Valid(l) | Loaded::RecoveredFromBackup { value: l, .. }) if l.is_sound() => {
                Ok(Some(l))
            }
            _ => {
                // The backup may still be whole when the primary was not sound.
                match load_limited::<Self>(&backup, None, MAX_BYTES) {
                    Ok(Loaded::Valid(l)) if l.is_sound() => Ok(Some(l)),
                    _ => Err(Damaged),
                }
            }
        }
    }

    /// Whether a ledger or its copy is there, sound or not: the search is not
    /// over until its files are back (or a damaged ledger is dismissed).
    pub fn exists(instance_dir: &Path) -> bool {
        [Self::path(instance_dir), instance_dir.join(BACKUP)]
            .iter()
            .any(|p| std::fs::symlink_metadata(p).is_ok())
    }

    /// Removes the ledger and its copy.
    pub fn remove(instance_dir: &Path) {
        let _ = std::fs::remove_file(Self::path(instance_dir));
        let _ = std::fs::remove_file(instance_dir.join(BACKUP));
    }

    /// The unit that gives the mod `id`, when one does.
    pub fn giver(&self, id: &str) -> Option<u32> {
        let id = clean_id(id)?;
        let mut found = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, e)| e.ids.contains(&id))
            .map(|(i, _)| i as u32);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }
}

/// `bisect.json` and its copy are both damaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Damaged;

/// The jars of a search, as read before it.
pub struct Scan {
    pub files: Vec<Entry>,
    pub units: Vec<UnitInfo>,
}

/// Reads the jars that are on in `mods/`: their hashes, what each gives and
/// needs. Ours, the player's turned-off jars and a jar whose turned-off twin is
/// there too stay as they are. `None` when there are too many or the read takes
/// too long.
/// A file in `mods`, for [`crate::sandbox::plain_way`].
const MODS_WAY: &str = "mods/x";

pub fn scan(
    game: &Path,
    lock: &crate::mods::content::ContentLock,
    loader: Option<mod_meta::Loader>,
    version: &str,
) -> Option<Scan> {
    // A link the game put in place of `mods` is never followed.
    if !crate::sandbox::plain_way(game, Path::new(MODS_WAY)) {
        return None;
    }
    let mods = game.join("mods");
    let started = Instant::now();
    let mut names: Vec<String> = std::fs::read_dir(&mods)
        .ok()?
        .take(MAX_UNITS * 4)
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| searchable(n))
        .collect();
    names.sort();
    if names.len() > MAX_UNITS {
        return None;
    }
    let mut files = Vec::with_capacity(names.len());
    let mut units = Vec::with_capacity(names.len());
    for name in names {
        if started.elapsed() > MAX_READ {
            return None;
        }
        let path = mods.join(&name);
        if std::fs::symlink_metadata(mods.join(format!("{name}{DISABLED}"))).is_ok() {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_JAR_BYTES {
            continue;
        }
        // Read once and kept by SHA-256, shared with the "Links" dialog.
        let Some(crate::mods::links::JarRead {
            sha256,
            size,
            manifests,
        }) = crate::mods::links::read(&path)
        else {
            continue;
        };
        let manifest = match loader {
            Some(loader) => mod_meta::for_loader(&manifests, loader, version),
            None => manifests.first(),
        };
        let mut ids: Vec<String> = Vec::new();
        let mut needs: Vec<String> = Vec::new();
        if let Some(m) = manifest {
            for p in &m.mods {
                if let Some(id) = clean_id(&p.id)
                    && !ids.contains(&id)
                    && ids.len() < MAX_IDS
                {
                    ids.push(id);
                }
            }
            needs.extend(
                m.needs
                    .iter()
                    .filter(|n| n.side.applies(mod_meta::Side::Client))
                    .filter_map(|n| clean_id(&n.id)),
            );
        }
        let own_version = manifest
            .and_then(|m| m.mods.first())
            .and_then(|p| p.version.as_deref())
            .filter(|v| crate::mods::broken::version(v))
            .map(str::to_owned);
        let path_in_lock = format!("mods/{name}");
        let item = lock.items.iter().find(|i| i.path == path_in_lock);
        let title = item
            .map(|i| i.title.as_str())
            .or_else(|| manifest.and_then(|m| m.mods.first()).map(|p| p.id.as_str()))
            .map(|t| {
                t.chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_NAME)
                    .collect::<String>()
            })
            .filter(|t| !t.trim().is_empty());
        let project = item
            .map(|i| i.project_id.clone())
            .filter(|p| plain_word(p, 64) && !p.is_empty());
        units.push(UnitInfo {
            ids: ids.clone(),
            needs,
            project: project.clone(),
            requires: item
                .and_then(|i| i.requires.clone())
                .unwrap_or_default()
                .into_iter()
                .take(64)
                .collect(),
        });
        files.push(Entry {
            file: name,
            sha256,
            size,
            ids,
            version: own_version,
            title,
            project,
        });
    }
    Some(Scan { files, units })
}

/// A rename the search could not make.
#[derive(Debug)]
pub struct Blocked {
    pub file: String,
}

/// Turns on exactly the `on` units of the ledger and turns the others off.
pub fn apply(game: &Path, ledger: &Ledger, on: &BTreeSet<u32>) -> Result<(), Blocked> {
    let mods = game.join("mods");
    for (i, entry) in ledger.files.iter().enumerate() {
        let want_on = on.contains(&(i as u32));
        let on_path = mods.join(&entry.file);
        let off_path = mods.join(format!("{}{DISABLED}", entry.file));
        let (is_on, is_off) = (
            std::fs::symlink_metadata(&on_path).is_ok_and(|m| m.is_file()),
            std::fs::symlink_metadata(&off_path).is_ok_and(|m| m.is_file()),
        );
        let blocked = || Blocked {
            file: entry.file.clone(),
        };
        // The game ran since the last look: never through a link it left.
        if !crate::sandbox::plain_way(game, Path::new(MODS_WAY)) {
            return Err(blocked());
        }
        match (want_on, is_on, is_off) {
            (true, true, false) | (false, false, true) => {}
            (true, false, true) => {
                crate::storage::atomic::rename(&off_path, &on_path).map_err(|_| blocked())?;
            }
            (false, true, false) => {
                crate::storage::atomic::rename(&on_path, &off_path).map_err(|_| blocked())?;
            }
            // Gone, or both names there: the player changed the folder.
            _ => return Err(blocked()),
        }
    }
    Ok(())
}

/// What putting the files back found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restored {
    /// Files no longer there under either name.
    pub missing: Vec<String>,
    /// Files there but not as they were (another hash).
    pub changed: Vec<String>,
    /// Files still off: renaming them back failed (another program holds them).
    pub stuck: Vec<String>,
}

impl Restored {
    pub fn is_clean(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty() && self.stuck.is_empty()
    }
}

/// Turns every file of the ledger on again and checks each one.
pub fn restore(game: &Path, ledger: &Ledger) -> Restored {
    let mods = game.join("mods");
    let mut out = Restored::default();
    for entry in &ledger.files {
        // Never through a link the game left in place of `mods`.
        if !crate::sandbox::plain_way(game, Path::new(MODS_WAY)) {
            out.stuck.push(entry.file.clone());
            continue;
        }
        let on_path = mods.join(&entry.file);
        let off_path = mods.join(format!("{}{DISABLED}", entry.file));
        let is_on = std::fs::symlink_metadata(&on_path).is_ok_and(|m| m.is_file());
        let is_off = std::fs::symlink_metadata(&off_path).is_ok_and(|m| m.is_file());
        if !is_on && is_off && crate::storage::atomic::rename(&off_path, &on_path).is_err() {
            out.stuck.push(entry.file.clone());
            continue;
        }
        if !is_on && !is_off {
            out.missing.push(entry.file.clone());
            continue;
        }
        match sha256_of(&on_path) {
            Ok((sha, size)) if sha == entry.sha256 && size == entry.size => {}
            _ => out.changed.push(entry.file.clone()),
        }
    }
    out
}
