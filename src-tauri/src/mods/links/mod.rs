//! What each mod of an installation needs and which mods need it, read
//! from the jars the way the loaders read them (`mod_meta`), for the "Links"
//! dialog of the installed list and for the search for a broken mod.
//!
//! - A jar is read once: what it says is kept by its SHA-256, and its hash by
//!   path, size and time, so a second look at the folder reads nothing and the
//!   same jar in another installation is not read again.
//! - Jars come from anywhere: at most [`MAX_JARS`] jars, [`MAX_NEEDS_PER_JAR`]
//!   needs of one jar and [`MAX_EDGES`] needs in all are taken, IDs are cleaned
//!   ([`clean_id`]) and names are cut ([`clean_name`]). What cannot be read is
//!   shown without links, never guessed.
//! - Only reads: turning a mod on or adding one goes through the commands that
//!   do that already.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::content::{ContentLock, DISABLED, enabled_form};
use crate::sync::lock;

/// The most jars taken from one folder.
pub const MAX_JARS: usize = 2000;
/// The most needs kept for one jar.
pub const MAX_NEEDS_PER_JAR: usize = 256;
/// The most needs kept in all.
pub const MAX_EDGES: usize = 64 * 1024;
/// The longest mod ID taken from a jar.
const MAX_ID: usize = 128;
/// The longest name or version shown.
pub const MAX_NAME: usize = 64;
/// The largest jar read.
pub const MAX_JAR_BYTES: u64 = 256 * 1024 * 1024;
/// Jars kept in the cache; past that it starts again.
const MAX_CACHED: usize = 8192;

/// IDs every mod may need that no jar gives: the game, Java and the loaders.
/// They are never links.
const HIDDEN: &[&str] = &[
    "minecraft",
    "java",
    "fabricloader",
    "fabric-loader",
    "quilt_loader",
    "forge",
    "neoforge",
    "javafml",
    "lowcodefml",
    "mcp",
    "fml",
];
/// Given by today's loaders, unless a jar gives it.
const FROM_LOADER: &[&str] = &["mixinextras"];

/// A mod ID as the loaders compare them: lower case, letters, digits and
/// `_-.`, at most [`MAX_ID`] bytes.
pub(crate) fn clean_id(id: &str) -> Option<String> {
    let id = id.trim().to_ascii_lowercase();
    (!id.is_empty()
        && id.len() <= MAX_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')))
    .then_some(id)
}

/// Whether a character changes how text around it is laid out or shown:
/// direction marks and isolates, and the game's colour sign.
fn hidden_char(c: char) -> bool {
    c.is_control()
        || c == '§'
        || matches!(c,
            '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{061C}')
}

/// A name or version from a jar or the catalog as it may be shown: without
/// control, direction or zero-width characters and `§`, spaces joined, at most
/// [`MAX_NAME`] characters. `None` when nothing is left.
pub fn clean_name(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut count = 0;
    let mut space = false;
    for c in text.chars().filter(|c| !hidden_char(*c)) {
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            if count + 1 >= MAX_NAME {
                break;
            }
            out.push(' ');
            count += 1;
            space = false;
        }
        if count >= MAX_NAME {
            break;
        }
        out.push(c);
        count += 1;
    }
    (!out.is_empty()).then_some(out)
}

// ----- reading jars -----

/// What one jar says, as read.
#[derive(Debug, Clone)]
pub struct JarRead {
    pub sha256: String,
    pub size: u64,
    pub manifests: Arc<Vec<mod_meta::Manifest>>,
}

type Stamp = (u64, Option<SystemTime>);

#[derive(Default)]
struct Cache {
    hashes: HashMap<PathBuf, (Stamp, String)>,
    reads: HashMap<String, Arc<Vec<mod_meta::Manifest>>>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// The SHA-256 and size of a file, at most [`MAX_JAR_BYTES`].
pub fn sha256_of(path: &Path) -> std::io::Result<(String, u64)> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > MAX_JAR_BYTES {
            return Err(std::io::Error::other("too large"));
        }
        hasher.update(&buffer[..n]);
    }
    Ok((hex::encode(hasher.finalize()), size))
}

/// Reads a jar (a plain file, not a link, at most [`MAX_JAR_BYTES`]): its hash
/// and what it says. Kept, so it is read again only once it changed.
pub fn read(path: &Path) -> Option<JarRead> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_JAR_BYTES {
        return None;
    }
    let stamp: Stamp = (meta.len(), meta.modified().ok());
    let known = lock(cache())
        .hashes
        .get(path)
        .filter(|(s, _)| *s == stamp)
        .map(|(_, sha)| sha.clone());
    let sha256 = match known {
        Some(sha) => sha,
        None => {
            let (sha, size) = sha256_of(path).ok()?;
            if size != stamp.0 {
                return None;
            }
            let mut cache = lock(cache());
            if cache.hashes.len() >= MAX_CACHED {
                cache.hashes.clear();
            }
            cache
                .hashes
                .insert(path.to_path_buf(), (stamp, sha.clone()));
            sha
        }
    };
    let kept = lock(cache()).reads.get(&sha256).cloned();
    let manifests = match kept {
        Some(m) => m,
        None => {
            let file = std::fs::File::open(path).ok()?;
            let read = Arc::new(mod_meta::read(std::io::BufReader::new(file)));
            let mut cache = lock(cache());
            if cache.reads.len() >= MAX_CACHED {
                cache.reads.clear();
            }
            cache.reads.insert(sha256.clone(), Arc::clone(&read));
            read
        }
    };
    Some(JarRead {
        sha256,
        size: stamp.0,
        manifests,
    })
}

// ----- the needs graph -----

/// What one jar is, for the graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitInfo {
    /// The mods it gives (its own and those nested in it).
    pub ids: Vec<String>,
    /// The mod IDs it needs to start.
    pub needs: Vec<String>,
    /// The catalog project it came from, and the projects that file requires.
    pub project: Option<String>,
    pub requires: Vec<String>,
}

/// For each unit, the units it needs, by the mod IDs they give and the catalog
/// projects they are; IDs and projects nobody gives are left out, and so is a
/// unit needing itself. Bounded by [`MAX_JARS`], [`MAX_NEEDS_PER_JAR`] and
/// [`MAX_EDGES`].
pub fn needs_of(units: &[UnitInfo]) -> Vec<Vec<u32>> {
    let n = units.len().min(MAX_JARS);
    let units = &units[..n];
    let mut givers: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut projects: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    for (i, unit) in units.iter().enumerate() {
        let i = i as u32;
        for id in unit.ids.iter().filter_map(|id| clean_id(id)) {
            let list = givers.entry(id).or_default();
            if !list.contains(&i) {
                list.push(i);
            }
        }
        if let Some(project) = unit.project.as_deref() {
            projects.entry(project).or_default().push(i);
        }
    }
    let mut needs: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); n];
    let mut edges = 0usize;
    for (i, unit) in units.iter().enumerate() {
        let wanted = unit
            .needs
            .iter()
            .filter_map(|id| clean_id(id))
            .filter_map(|id| givers.get(&id))
            .chain(
                unit.requires
                    .iter()
                    .filter_map(|p| projects.get(p.as_str())),
            );
        for list in wanted {
            for &to in list {
                if to as usize != i
                    && needs[i].len() < MAX_NEEDS_PER_JAR
                    && edges < MAX_EDGES
                    && needs[i].insert(to)
                {
                    edges += 1;
                }
            }
        }
    }
    needs.into_iter().map(|s| s.into_iter().collect()).collect()
}

// ----- one mod's links -----

/// How a mod at the other end of a link stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkState {
    On,
    /// Its file is turned off.
    Off,
    /// No file gives it.
    Missing,
    /// There and on, but not a version the mod that needs it takes.
    Wrong,
}

/// A mod at the other end of a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// Its file, as on disk now relative to the game folder; `None` when
    /// missing.
    pub path: Option<String>,
    /// The mod ID that ties the two, as the jar says it.
    pub mod_id: String,
    /// What to call it when nothing better is known: the catalog's title the
    /// launcher noted, else the mod ID.
    pub name: String,
    pub state: LinkState,
    /// The versions the mod that needs it takes, in the loader's words.
    pub wanted: Option<String>,
    /// The version there.
    pub have: Option<String>,
}

/// One mod's links: what it needs and what needs it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    /// The jar could be read; when not, it is shown without links.
    pub read: bool,
    /// The mods it gives.
    pub mod_ids: Vec<String>,
    pub needs: Vec<Link>,
    pub needed_by: Vec<Link>,
}

/// A jar of the folder, as the links see it.
#[derive(Debug, Clone)]
pub struct Jar {
    /// As on disk now, relative to the game folder.
    pub path: String,
    pub on: bool,
    /// What it says for this installation's loader; `None`: unread.
    pub manifest: Option<mod_meta::Manifest>,
}

impl Jar {
    /// A jar of `mods/` and the manifest for `setup` (the first one without).
    pub fn of(
        path: String,
        manifests: &[mod_meta::Manifest],
        setup: Option<&mod_meta::Setup<'_>>,
    ) -> Self {
        let manifest = match setup {
            Some(s) => mod_meta::for_loader(manifests, s.loader, s.game),
            None => manifests.first(),
        }
        .cloned();
        Self {
            on: !path.ends_with(DISABLED),
            path,
            manifest,
        }
    }
}

/// A need, cleaned: the ID, the versions taken and the loader that compares.
struct CleanNeed {
    id: String,
    versions: Vec<String>,
    loader: mod_meta::Loader,
}

/// A mod a jar gives.
struct Given {
    id: String,
    version: Option<String>,
    /// Inside another jar of it.
    nested: bool,
}

struct Seen {
    /// The mods each jar gives.
    gives: Vec<Vec<Given>>,
    /// What each jar needs (bounded).
    needs: Vec<Vec<CleanNeed>>,
    /// Who gives each ID.
    givers: BTreeMap<String, Vec<usize>>,
}

fn see(jars: &[Jar]) -> Seen {
    let jars = &jars[..jars.len().min(MAX_JARS)];
    let mut gives = Vec::with_capacity(jars.len());
    let mut needs = Vec::with_capacity(jars.len());
    let mut givers: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut edges = 0usize;
    for (i, jar) in jars.iter().enumerate() {
        let mut own: Vec<Given> = Vec::new();
        let mut wants: Vec<CleanNeed> = Vec::new();
        if let Some(m) = &jar.manifest {
            for p in m
                .mods
                .iter()
                .filter(|p| p.side.applies(mod_meta::Side::Client))
            {
                if let Some(id) = clean_id(&p.id)
                    && !own.iter().any(|o| o.id == id)
                {
                    givers.entry(id.clone()).or_default().push(i);
                    own.push(Given {
                        id,
                        version: p.version.clone(),
                        nested: p.nested,
                    });
                }
            }
            for need in m
                .needs
                .iter()
                .filter(|n| n.side.applies(mod_meta::Side::Client))
            {
                if wants.len() >= MAX_NEEDS_PER_JAR || edges >= MAX_EDGES {
                    break;
                }
                let Some(id) = clean_id(&need.id) else {
                    continue;
                };
                if HIDDEN.contains(&id.as_str())
                    || own.iter().any(|o| o.id == id)
                    || wants.iter().any(|w| w.id == id)
                {
                    continue;
                }
                edges += 1;
                wants.push(CleanNeed {
                    id,
                    versions: need.versions.clone(),
                    loader: m.loader,
                });
            }
        }
        gives.push(own);
        needs.push(wants);
    }
    Seen {
        gives,
        needs,
        givers,
    }
}

impl Seen {
    fn given(&self, jar: usize, id: &str) -> Option<&Given> {
        self.gives[jar].iter().find(|g| g.id == id)
    }

    /// How much of `id` the jar's own mod ID shares from the start.
    fn kin(&self, jar: usize, id: &str) -> usize {
        self.gives[jar].iter().find(|g| !g.nested).map_or(0, |own| {
            own.id
                .bytes()
                .zip(id.bytes())
                .take_while(|(a, b)| a == b)
                .count()
        })
    }

    /// The jar that gives what `needer` needs, as the loader would take it: a
    /// turned-on one before a turned-off one, one whose version fits, the mod
    /// itself before a copy carried inside another jar, then the newest. With
    /// whether its version fits. `None`: nobody gives it.
    fn giver(&self, jars: &[Jar], needer: usize, need: &CleanNeed) -> Option<(usize, bool)> {
        let list = self.givers.get(&need.id)?;
        list.iter()
            .copied()
            .filter(|&j| j != needer)
            .map(|j| {
                let given = self.given(j, &need.id);
                let fit = fits(need, given.and_then(|g| g.version.as_deref()));
                (j, fit, given)
            })
            .max_by(|(a, fit_a, ga), (b, fit_b, gb)| {
                let rank = |j: usize, fit: bool, g: &Option<&Given>| {
                    (jars[j].on, fit, !g.is_some_and(|g| g.nested))
                };
                rank(*a, *fit_a, ga)
                    .cmp(&rank(*b, *fit_b, gb))
                    .then_with(|| {
                        let version = |g: &Option<&Given>| g.and_then(|g| g.version.clone());
                        match (version(ga), version(gb)) {
                            (Some(x), Some(y)) => {
                                mod_meta::compare(&x, &y).unwrap_or(std::cmp::Ordering::Equal)
                            }
                            _ => std::cmp::Ordering::Equal,
                        }
                    })
                    // A copy inside the jar of its own family (Fabric API's modules in
                    // Fabric API) before one another mod carries.
                    .then_with(|| self.kin(*a, &need.id).cmp(&self.kin(*b, &need.id)))
                    // The first in the folder's order, as a tie.
                    .then_with(|| b.cmp(a))
            })
            .map(|(j, fit, _)| (j, fit))
    }
}

fn shown_version(v: Option<&str>) -> Option<String> {
    v.and_then(clean_name)
}

fn wanted_text(versions: &[String]) -> Option<String> {
    clean_name(&versions.join(" | "))
}

/// Whether the version a jar gives fits a need: `false` only when the loader
/// would say no.
fn fits(need: &CleanNeed, version: Option<&str>) -> bool {
    match version {
        None => true,
        Some(v) => mod_meta::allows(need.loader, &need.versions, v) != Some(false),
    }
}

/// The name a jar goes by when nothing better is known.
fn name_of(jar: &Jar, gives: &[Given], lock: &ContentLock) -> String {
    lock.at(enabled_form(&jar.path))
        .and_then(|i| clean_name(&i.title))
        .or_else(|| gives.iter().find(|g| !g.nested).map(|g| g.id.clone()))
        .or_else(|| gives.first().map(|g| g.id.clone()))
        .or_else(|| {
            let file = jar.path.rsplit('/').next().unwrap_or(&jar.path);
            clean_name(enabled_form(file))
        })
        .unwrap_or_default()
}

/// The links of `jars[target]`: what it needs and what needs it, with how
/// each stands. Needs come from the jars, and from the catalog's `requires`
/// the launcher noted for the files it put in. A link seen from either end is
/// the same link.
pub fn links_of(jars: &[Jar], lock: &ContentLock, target: usize) -> Links {
    let jars = &jars[..jars.len().min(MAX_JARS)];
    let Some(center) = jars.get(target) else {
        return Links::default();
    };
    let seen = see(jars);
    let mut links = Links {
        read: center.manifest.is_some(),
        mod_ids: seen.gives[target].iter().map(|g| g.id.clone()).collect(),
        ..Links::default()
    };
    let project_of = |jar: &Jar| {
        lock.at(enabled_form(&jar.path))
            .map(|i| i.project_id.as_str())
    };
    let requires_of = |jar: &Jar| -> Vec<&str> {
        lock.at(enabled_form(&jar.path))
            .and_then(|i| i.requires.as_ref())
            .map(|r| r.iter().take(64).map(String::as_str).collect())
            .unwrap_or_default()
    };
    let link_to = |j: usize, mod_id: &str, state: LinkState| Link {
        path: Some(jars[j].path.clone()),
        mod_id: mod_id.to_owned(),
        name: name_of(&jars[j], &seen.gives[j], lock),
        state,
        wanted: None,
        have: None,
    };
    let version_of = |j: usize, id: &str| seen.given(j, id).and_then(|g| g.version.as_deref());
    /// One jar tied by several mods: the worst of them shows.
    fn keep(map: &mut BTreeMap<usize, Link>, j: usize, link: Link) {
        match map.get_mut(&j) {
            Some(old) => {
                if link.state == LinkState::Wrong && old.state != LinkState::Wrong {
                    *old = link;
                }
            }
            None => {
                map.insert(j, link);
            }
        }
    }

    // What it needs.
    let mut needs: BTreeMap<usize, Link> = BTreeMap::new();
    let mut missing: Vec<Link> = Vec::new();
    for need in &seen.needs[target] {
        let Some((giver, fit)) = seen.giver(jars, target, need) else {
            if !FROM_LOADER.contains(&need.id.as_str()) {
                missing.push(Link {
                    path: None,
                    mod_id: need.id.clone(),
                    name: need.id.clone(),
                    state: LinkState::Missing,
                    wanted: wanted_text(&need.versions),
                    have: None,
                });
            }
            continue;
        };
        let state = match (jars[giver].on, fit) {
            (false, _) => LinkState::Off,
            (true, true) => LinkState::On,
            (true, false) => LinkState::Wrong,
        };
        let mut link = link_to(giver, &need.id, state);
        if state == LinkState::Wrong {
            link.wanted = wanted_text(&need.versions);
            link.have = shown_version(version_of(giver, &need.id));
        }
        keep(&mut needs, giver, link);
    }

    // What needs it: every other jar whose need it is the giver of.
    let mut needed_by: BTreeMap<usize, Link> = BTreeMap::new();
    for (j, jar) in jars.iter().enumerate().filter(|(j, _)| *j != target) {
        for need in &seen.needs[j] {
            if seen.given(target, &need.id).is_none() {
                continue;
            }
            let Some((giver, fit)) = seen.giver(jars, j, need) else {
                continue;
            };
            if giver != target {
                continue;
            }
            let state = match (jar.on, fit) {
                (false, _) => LinkState::Off,
                (true, true) => LinkState::On,
                (true, false) => LinkState::Wrong,
            };
            let mut link = link_to(j, &need.id, state);
            if state == LinkState::Wrong {
                link.wanted = wanted_text(&need.versions);
                link.have = shown_version(version_of(target, &need.id));
            }
            keep(&mut needed_by, j, link);
        }
    }

    // What the catalog says each file requires, by project, where the jars said nothing.
    for project in requires_of(center) {
        for (j, jar) in jars.iter().enumerate() {
            if j != target && project_of(jar) == Some(project) && !needs.contains_key(&j) {
                let id = seen.gives[j]
                    .first()
                    .map(|g| g.id.clone())
                    .unwrap_or_default();
                let state = if jar.on {
                    LinkState::On
                } else {
                    LinkState::Off
                };
                needs.insert(j, link_to(j, &id, state));
            }
        }
    }
    if let Some(project) = project_of(center) {
        for (j, jar) in jars.iter().enumerate() {
            if j != target && !needed_by.contains_key(&j) && requires_of(jar).contains(&project) {
                let id = seen.gives[target]
                    .first()
                    .map(|g| g.id.clone())
                    .unwrap_or_default();
                let state = if jar.on {
                    LinkState::On
                } else {
                    LinkState::Off
                };
                needed_by.insert(j, link_to(j, &id, state));
            }
        }
    }

    links.needs = needs.into_values().chain(missing).collect();
    links.needed_by = needed_by.into_values().collect();
    let order = |l: &Link| (l.state == LinkState::On, l.name.to_lowercase());
    links.needs.sort_by_key(order);
    links.needed_by.sort_by_key(order);
    links
}

/// The files the launcher added because another mod needed them that no
/// turned-on mod of the player's needs any more, through any chain of
/// turned-on mods, as on disk now. Mods the player chose are never in it.
pub fn unused(jars: &[Jar], lock: &ContentLock) -> Vec<String> {
    let jars = &jars[..jars.len().min(MAX_JARS)];
    let item = |j: usize| lock.at(enabled_form(&jars[j].path));
    let library = |j: usize| item(j).is_some_and(|i| i.dependency);
    if !(0..jars.len()).any(library) {
        return Vec::new();
    }
    let seen = see(jars);
    let mut by_project: HashMap<&str, Vec<usize>> = HashMap::new();
    for j in 0..jars.len() {
        if let Some(i) = item(j) {
            by_project.entry(i.project_id.as_str()).or_default().push(j);
        }
    }
    // From every turned-on mod the player chose, along what turned-on mods need.
    let mut needed = vec![false; jars.len()];
    let mut stack: Vec<usize> = (0..jars.len())
        .filter(|&j| jars[j].on && !library(j))
        .collect();
    for &j in &stack {
        needed[j] = true;
    }
    // And what a resource pack or shader the launcher added needs (a pack's mod).
    let by_packs = lock
        .items
        .iter()
        .filter(|i| i.kind != "mod")
        .flat_map(|i| i.requires.iter().flatten().take(64))
        .filter_map(|p| by_project.get(p.as_str()))
        .flatten()
        .copied()
        .collect::<Vec<_>>();
    for j in by_packs {
        if !needed[j] {
            needed[j] = true;
            stack.push(j);
        }
    }
    while let Some(j) = stack.pop() {
        if !jars[j].on {
            continue;
        }
        let by_id = seen.needs[j]
            .iter()
            .filter_map(|n| seen.givers.get(&n.id))
            .flatten()
            .copied();
        let requires = item(j)
            .and_then(|i| i.requires.as_ref())
            .into_iter()
            .flatten()
            .take(64)
            .filter_map(|p| by_project.get(p.as_str()))
            .flatten()
            .copied();
        for to in by_id.chain(requires).collect::<Vec<_>>() {
            if !needed[to] {
                needed[to] = true;
                stack.push(to);
            }
        }
    }
    let mut out: Vec<String> = (0..jars.len())
        .filter(|&j| library(j) && !needed[j])
        .map(|j| jars[j].path.clone())
        .collect();
    out.sort();
    out
}

/// The jars of the folder read by the content check, as the links see them.
pub fn jars_of(
    local: &[super::content::LocalJar],
    setup: Option<&mod_meta::Setup<'_>>,
) -> Vec<Jar> {
    local
        .iter()
        .take(MAX_JARS)
        .map(|j| Jar::of(j.path.clone(), &j.manifests, setup))
        .collect()
}

/// The links of the mod at `path` (as on disk, in `mods/`) of an
/// installation's folder; every jar of `mods/` is read once and kept.
pub fn in_folder(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    target: &super::content::Target,
    lock: &ContentLock,
    path: &str,
) -> Links {
    let game = root.game_dir(id);
    let setup = target.setup();
    let jars: Vec<Jar> = super::content::list(root, id)
        .items
        .into_iter()
        .filter(|i| i.folder == "mods" && !i.directory)
        .take(MAX_JARS)
        .map(|item| {
            let manifests = super::content::content_path(&game, &item.path)
                .ok()
                .and_then(|p| read(&p))
                .map(|r| r.manifests)
                .unwrap_or_default();
            Jar::of(item.path, &manifests, setup.as_ref())
        })
        .collect();
    match jars.iter().position(|j| j.path == path) {
        Some(at) => links_of(&jars, lock, at),
        None => Links::default(),
    }
}

#[cfg(test)]
mod tests;
