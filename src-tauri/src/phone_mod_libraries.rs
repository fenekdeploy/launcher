//! Android builds of the native libraries that mods carry for computers only
//! Distant Horizons was the case (2026-12-28): its
//! zstd and SQLite are built for Linux with glibc, which Android has not, and the game
//! closed at start.
//!
//! What a phone can take is in `shared/phone-mod-libraries.json`, built in and signed from
//! the update server (kind `phone-mod-libraries`): each library names our build of
//! it and the mods' own files it stands in for, by name, SHA-256 and size. Before a game
//! with mods the launcher looks for those files in its jars, by name and size alone, and
//! has our builds ready as it does native patches (`crate::phone_natives`: the same
//! address, folders and checks). The game process then loads ours only for a file with the
//! listed sum (`android/game/host/libraries.c`). The mods' jars are not changed.
//!
//! sqlite-jdbc sees by itself that it runs on Android and never asks for the Linux file:
//! where a mod left the Android one out, it stops with "No native library found". Such an
//! entry names the Java properties that mod reads its library's place from, and the game
//! gets them pointing at our build. The list gives only a property's name and which part of
//! the place it takes ([`Place`]), never a value.
//!
//! The folders of our builds are also on the game's library path (`GameActivity.kt`): a mod
//! that asks for a library by its plain name, or has none for ARM at all, finds ours by its
//! file name.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::download::CancelToken;
use crate::download::transport::HttpTransport;
use crate::launch::crash::fix::{MAX_JAR_BYTES, jars_in, open_jar};
use crate::launch::phone::jvm_option_allowed;
use crate::phone_mesa::sha256_ok;
use crate::phone_natives::{self, MAX_FILE_BYTES, NativeFile, Patch, numbers};
use crate::storage::paths::DataRoot;

/// The list the launcher is built with.
const LIST: &str = include_str!("../../shared/phone-mod-libraries.json");
pub const MAX_LIBRARIES: usize = 256;
pub const MAX_REPLACES: usize = 32;
pub const MAX_PROPERTIES: usize = 4;
/// The Java options that the libraries of one game's mods add.
const MAX_GAME_OPTIONS: usize = 64;
/// The most files one game watches for (`MAX_LIBRARIES` in `android/game/host/libraries.c`).
pub const MAX_WATCHED: usize = 128;
const MAX_ABOUT: usize = 2048;

/// What a property of [`Library::properties`] is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// The folder our build is in.
    Folder,
    /// Its file name.
    Name,
    /// Its whole path.
    File,
}

/// One library: our build, at `/phone-natives/<id>/<name>`, and the files of mods it
/// stands in for.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub id: String,
    pub file: NativeFile,
    pub replaces: Vec<NativeFile>,
    /// The Java properties the mod reads its library's place from, for a mod that would not
    /// ask for the file it carries.
    #[serde(default)]
    pub properties: BTreeMap<String, Place>,
    /// The first launcher version the mod runs on with this library, when the mod needs a
    /// change of the launcher too: an older one leaves the library out and says so. None:
    /// every launcher that reads the list.
    #[serde(default)]
    pub since: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    about: String,
    /// Read one by one: an entry this launcher cannot read, such as one with a field that
    /// came later, is left out alone. The engine's fixes are entries of their own shape
    /// (`crate::phone_engine`).
    libraries: Vec<serde_json::Value>,
}

/// One file the game process loads ours for: the mod's own, by size and sum, and the path
/// of our build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Swap {
    pub size: u64,
    pub sha256: String,
    pub path: PathBuf,
}

/// What the libraries of a game's mods come to.
#[derive(Debug, Default)]
pub struct Ready {
    pub swaps: Vec<Swap>,
    /// The Java options that show a mod our build ([`Library::properties`]).
    pub options: Vec<String>,
    /// Our builds that could not be had.
    pub missing: Vec<String>,
}

impl Library {
    /// Whether the mod still fails on a launcher of version `launcher`, which has to be
    /// updated first.
    pub fn needs_newer(&self, launcher: &str) -> bool {
        self.since
            .as_deref()
            .is_some_and(|since| match (numbers(since), numbers(launcher)) {
                (Some(since), Some(launcher)) => launcher < since,
                _ => true,
            })
    }

    /// Whether a mod carries a file this one stands in for. `carried` is what its jar has,
    /// by name and size (`mod_meta::libraries`).
    fn carried_in(&self, carried: &[(String, u64)]) -> bool {
        self.replaces.iter().any(|file| {
            carried
                .iter()
                .any(|(name, size)| *name == file.name && *size == file.size)
        })
    }

    /// The library as a patch of one file, which is how it is downloaded, kept and checked.
    pub fn patch(&self) -> Patch {
        Patch {
            id: self.id.clone(),
            games: Vec::new(),
            below: None,
            files: vec![self.file.clone()],
        }
    }
}

/// The file name of a mod's own library, as its author named it.
fn mods_name_ok(name: &str) -> bool {
    (1..=96).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+-.".contains(&b))
}

/// A Java property's name, `dh_sqlite.lib.path`: at least two words, and never one the game
/// process refuses (`java.`, `jdk.`).
fn property_ok(name: &str) -> bool {
    (3..=96).contains(&name.len())
        && name.contains('.')
        && name.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic())
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        && jvm_option_allowed(&format!("-D{name}="))
}

/// A library as the launcher takes it: a patch in shape, and one to [`MAX_REPLACES`] files
/// it stands in for, none of them itself.
fn library_ok(library: &Library) -> bool {
    phone_natives::patch_ok(&library.patch())
        && (1..=MAX_REPLACES).contains(&library.replaces.len())
        && library.replaces.iter().all(|file| {
            mods_name_ok(&file.name)
                && sha256_ok(&file.sha256)
                && (1..=MAX_FILE_BYTES).contains(&file.size)
                && file.sha256 != library.file.sha256
        })
        && library
            .since
            .as_deref()
            .is_none_or(|v| v.len() <= 16 && numbers(v).is_some() && !v.contains(['-', '+']))
        && library.properties.len() <= MAX_PROPERTIES
        && library.properties.keys().all(|name| property_ok(name))
}

/// Reads a list: None when it is not right as a whole; a library that is not right is
/// left out.
pub fn parse(text: &str) -> Option<Vec<Library>> {
    raw(text).map(libraries)
}

fn libraries(entries: Vec<serde_json::Value>) -> Vec<Library> {
    entries
        .into_iter()
        .filter_map(|library| serde_json::from_value(library).ok())
        .filter(library_ok)
        .collect()
}

/// A list's entries as they are; None when it is not right as a whole.
fn raw(text: &str) -> Option<Vec<serde_json::Value>> {
    let raw: Raw = serde_json::from_str(text).ok()?;
    (raw.about.len() <= MAX_ABOUT && raw.libraries.len() <= MAX_LIBRARIES).then_some(raw.libraries)
}

/// The entries of the list in use: the signed one while it holds and is right, else the
/// built-in one.
pub(crate) fn entries() -> Vec<serde_json::Value> {
    if let Some(data) = crate::signed_data::current(crate::signed_data::PHONE_MOD_LIBRARIES)
        && let Ok(text) = serde_json::to_string(&*data)
        && let Some(entries) = raw(&text)
    {
        return entries;
    }
    raw(LIST).unwrap_or_default()
}

/// The libraries of the list in use.
pub fn list() -> Vec<Library> {
    libraries(entries())
}

/// The libraries a game on this device takes from us: the list on a phone, none elsewhere.
pub fn on_this_device() -> Vec<Library> {
    if cfg!(target_os = "android") {
        list()
    } else {
        Vec::new()
    }
}

/// Whether a mod whose jar carries these libraries runs on this phone with a build of ours,
/// so that nothing calls it a mod for computers only.
pub fn runs_with_ours(list: &[Library], carried: &[(String, u64)]) -> bool {
    list.iter()
        .any(|l| !l.needs_newer(env!("CARGO_PKG_VERSION")) && l.carried_in(carried))
}

/// The most jars inside the jars of one `mods/` that are opened, and the most bytes they
/// unpack to together, for a look at their native libraries.
const MAX_INSIDE: usize = 8192;
const MAX_INSIDE_TOTAL: u64 = 1024 * 1024 * 1024;
/// The most jars whose libraries are remembered.
const MAX_REMEMBERED: usize = 4096;

/// What one look through a `mods/` may open.
pub fn budget() -> mod_meta::Budget {
    mod_meta::Budget::new(MAX_INSIDE, MAX_INSIDE_TOTAL)
}

/// A jar's size and time as its handle said, and the libraries read from it then.
type Remembered = (u64, Option<SystemTime>, Vec<(String, u64)>);
static REMEMBERED: LazyLock<Mutex<HashMap<PathBuf, Remembered>>> = LazyLock::new(Mutex::default);

/// The native libraries of a mod's jar (`mod_meta::libraries`), read again only once the
/// jar at `path`, open as `file`, changed.
pub fn carried(path: &Path, file: File, budget: &mut mod_meta::Budget) -> Vec<(String, u64)> {
    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };
    let (size, modified) = (meta.len(), meta.modified().ok());
    let remembered = || REMEMBERED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((was, time, found)) = remembered().get(path)
        && *was == size
        && *time == modified
    {
        return found.clone();
    }
    let found = mod_meta::libraries_within(std::io::BufReader::new(file), budget);
    // Cut short by the budget, it may miss some: the next look starts anew.
    if !budget.spent() {
        let mut remembered = remembered();
        if remembered.len() >= MAX_REMEMBERED {
            remembered.clear();
        }
        remembered.insert(path.to_owned(), (size, modified, found.clone()));
    }
    found
}

/// The libraries of `list` that a jar in `mods` carries a file for, by its name and size:
/// the game process looks at the file itself. A cancelled start stops before the next jar.
pub fn needed(mods: &Path, list: &[Library], cancel: &CancelToken) -> Vec<Library> {
    let mut left: Vec<&Library> = list.iter().collect();
    let mut found = Vec::new();
    let mut budget = budget();
    for jar in jars_in(mods) {
        if left.is_empty() || cancel.is_cancelled() {
            break;
        }
        let Some(file) = open_jar(mods, &jar, MAX_JAR_BYTES) else {
            continue;
        };
        let carried = carried(&mods.join(&jar), file, &mut budget);
        left.retain(|library| {
            let carries = library.carried_in(&carried);
            if carries {
                found.push((*library).clone());
            }
            !carries
        });
    }
    found
}

/// Our builds of `libraries`, checked and downloaded first where they are missing, as the
/// files the game process loads them for. A library that cannot be had is left out and
/// named among the missing: its mod then fails as it would. `in_use` are the folders of
/// `crate::phone_natives` this start already counts on.
pub async fn have(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    libraries: &[Library],
    in_use: &[String],
    cancel: &CancelToken,
) -> Ready {
    let mut ready = Ready::default();
    let in_use: Vec<String> = in_use
        .iter()
        .cloned()
        .chain(libraries.iter().map(|l| phone_natives::key(&l.patch())))
        .collect();
    for library in libraries {
        let patch = library.patch();
        let Some(dir) = phone_natives::have(root, transport, &patch, &in_use, cancel).await else {
            ready.missing.push(library.file.name.clone());
            continue;
        };
        for (name, place) in &library.properties {
            let value = match place {
                Place::Folder => dir.display().to_string(),
                Place::Name => library.file.name.clone(),
                Place::File => dir.join(&library.file.name).display().to_string(),
            };
            ready.options.push(format!("-D{name}={value}"));
        }
        ready.swaps.extend(library.replaces.iter().map(|file| Swap {
            size: file.size,
            sha256: file.sha256.to_ascii_lowercase(),
            path: dir.join(&library.file.name),
        }));
    }
    ready.swaps.truncate(MAX_WATCHED);
    ready.options.truncate(MAX_GAME_OPTIONS);
    ready
}

#[cfg(test)]
mod tests;
