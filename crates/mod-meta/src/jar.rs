//! Reading a jar's descriptors, and those of the jars inside it.

use std::collections::HashSet;
use std::io::{Cursor, Read, Seek};

use serde_json::Value;

use crate::{Loader, Manifest, Need, Provided, Side};

/// Largest descriptor read (`fabric.mod.json`, `mods.toml`, the manifest).
const MAX_TEXT: u64 = 1024 * 1024;
/// Largest jar inside a jar that is opened, how many are opened in all, how
/// many bytes they unpack to together, and how deep.
const MAX_NESTED_SIZE: u64 = 32 * 1024 * 1024;
/// A jar inside a mod that is read for its native libraries: rocksdbjni alone has 34 MB.
const MAX_LIBRARY_JAR: u64 = 96 * 1024 * 1024;
const MAX_NESTED: usize = 256;
const MAX_NESTED_TOTAL: u64 = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 3;
/// Most entry names of one jar looked through for a library.
const MAX_LIBRARY_ENTRIES: usize = 100_000;
/// Most libraries told of one mod, the jars inside it counted.
const MAX_LIBRARIES_FOUND: usize = 4096;
/// Most mods, needs and ranges kept from one jar.
const MAX_MODS: usize = 512;
const MAX_NEEDS: usize = 4096;
const MAX_RANGES: usize = 16;
const MAX_RANGE: usize = 512;
/// Forge's and NeoForge's language providers a `mods.toml` names in `modLoader`, whose
/// version is FML's (Forge's own major version on Forge).
pub const LANGUAGE_PROVIDERS: &[&str] = &["javafml", "lowcodefml"];
const MAX_VERSION: usize = 128;
/// The most characters of a mod's own name.
const MAX_NAME: usize = 64;
const MAX_PATH: usize = 512;

/// [`read`] of a jar in memory.
pub fn read_bytes(jar: &[u8]) -> Vec<Manifest> {
    read(Cursor::new(jar))
}

/// [`read_bytes`] spending the jars inside from a budget the caller shares
/// between several jars (a pack's), so their reading is bounded together.
pub fn read_bytes_within(jar: &[u8], budget: &mut Budget) -> Vec<Manifest> {
    read_within(Cursor::new(jar), budget)
}

/// A jar's descriptors, one for each loader it is made for; none for what is
/// not a mod (a library, junk).
pub fn read<R: Read + Seek>(jar: R) -> Vec<Manifest> {
    read_within(jar, &mut Budget::new(MAX_NESTED, MAX_NESTED_TOTAL))
}

fn read_within<R: Read + Seek>(jar: R, budget: &mut Budget) -> Vec<Manifest> {
    let Ok(mut zip) = crate::archive::open(jar) else {
        return Vec::new();
    };
    let mut out: Vec<Manifest> = Vec::new();
    for descriptor in [
        "quilt.mod.json",
        "fabric.mod.json",
        "META-INF/neoforge.mods.toml",
        "META-INF/mods.toml",
        "mcmod.info",
    ] {
        let mut manifest = Manifest {
            loader: Loader::Forge,
            mcmod: false,
            mods: Vec::new(),
            needs: Vec::new(),
            breaks: Vec::new(),
        };
        let mut reader = Reader::new(&mut *budget, &mut manifest);
        let loader = match descriptor {
            "quilt.mod.json" => reader.quilt(&mut zip, false, 0).then_some(Loader::Quilt),
            "fabric.mod.json" => reader.fabric(&mut zip, false, 0).then_some(Loader::Fabric),
            "mcmod.info" => reader
                .mcmod(&mut zip, out.is_empty())
                .then_some(Loader::Forge),
            toml => reader.mods_toml(&mut zip, toml, false, 0),
        };
        // `mods.toml` beside `neoforge.mods.toml` counts for Forge only. `mcmod.info`
        // is kept beside a Forge `mods.toml` too, marked: Forge before 1.13 reads it
        // alone, and a jar made for both says nothing of the old games in its toml.
        let mcmod = descriptor == "mcmod.info";
        if let Some(loader) = loader
            && !out
                .iter()
                .any(|m| m.loader == loader && m.loader.maven() && m.mcmod == mcmod)
        {
            manifest.loader = loader;
            manifest.mcmod = mcmod;
            out.push(manifest);
        }
    }
    // Library container jars (`FMLModType: LIBRARY`, e.g. `kotlinforforge-5.x-all.jar`)
    // carry no root `mods.toml` and ship their actual mod jar(s) inside
    // `META-INF/jarjar/metadata.json`. Because the outer jar declares no mod of its
    // own, top-level mods found in its jarjar entries count as its own (`nested: false`).
    if out.is_empty() {
        let paths = jarjar_paths(&mut zip);
        if !paths.is_empty() {
            read_jarjar_container(&mut zip, paths, budget, &mut out);
        }
    }
    // OptiFine names itself nowhere a loader reads, but other mods do not
    // start with it: it goes by `optifine` for Forge and, through
    // OptiFabric, for Fabric.
    if out.is_empty() && optifine(&zip) {
        for loader in [Loader::Forge, Loader::Fabric] {
            out.push(Manifest {
                loader,
                mcmod: false,
                mods: vec![Provided {
                    id: OPTIFINE.to_owned(),
                    version: None,
                    name: Some("OptiFine".to_owned()),
                    nested: false,
                    side: Side::Client,
                    alias: false,
                }],
                needs: Vec::new(),
                breaks: Vec::new(),
            });
        }
    }
    out
}

/// The ID OptiFine's jar goes by here.
pub const OPTIFINE: &str = "optifine";

/// Whether a jar with no descriptor is OptiFine, by its classes.
fn optifine<R: Read + Seek>(zip: &zip::ZipArchive<R>) -> bool {
    zip.file_names()
        .flatten()
        .any(|name| name.starts_with("net/optifine/") || name.starts_with("optifine/"))
}

/// Nested jar paths declared by Forge / NeoForge `META-INF/jarjar/metadata.json`.
fn jarjar_paths<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Vec<String> {
    let Some(meta) = text(zip, "META-INF/jarjar/metadata.json") else {
        return Vec::new();
    };
    let Some(value) = crate::json::read(&meta) else {
        return Vec::new();
    };
    value["jars"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|j| j["path"].as_str().map(str::to_owned))
        .take(MAX_NESTED)
        .collect()
}

/// Whether a mod's jar carries the library that is the Java module `module` among the
/// jars inside it. The library goes by its file name, read as Java names a module after
/// a file (`kotlin-stdlib-jdk7-2.0.0.jar` is `kotlin.stdlib.jdk7`); a build for one
/// platform adds a word (`kotlinx-coroutines-core-jvm`).
pub fn carries_module<R: Read + Seek>(reader: R, module: &str) -> bool {
    let Ok(mut zip) = crate::archive::open(reader) else {
        return false;
    };
    !module.is_empty()
        && jarjar_paths(&mut zip).iter().any(|path| {
            module_of_file(path)
                .strip_prefix(module)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
}

/// Shorter names of libraries stand in too many others to tell a mod by.
const MIN_LIBRARY_STEM: usize = 6;

/// Whether a mod's jar, or a jar inside it, carries the native library the game loaded
/// from `file`. A mod unpacks its library under its own name with something added: a
/// number after it (`libzstd-jni_dh-1.6.0-1214.so`) or words before it
/// (`libtmp1libjunixsocket-native-2.6.2.so`).
pub fn carries_library<R: Read + Seek>(reader: R, file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    libraries(reader).iter().any(|(name, _)| {
        if !crate::natives::is_library_name(name) {
            return false;
        }
        let stem = name
            .rsplit_once('.')
            .map_or(name.as_str(), |(stem, _)| stem);
        stem.len() >= MIN_LIBRARY_STEM && file.contains(&stem.to_ascii_lowercase())
    })
}

/// The endings of an archive a mod may pack its native libraries into (Sable:
/// `sable_rapier_binaries.zip.l4z`).
const PACKED: [&str; 10] = [
    ".zip", ".l4z", ".lz4", ".zst", ".xz", ".gz", ".br", ".7z", ".tar", ".bin",
];

/// The native libraries of a mod's jar and of the jars inside it, and the archives that may
/// hold some, which nobody opens here: the file name and the size of each, unpacked.
pub fn libraries<R: Read + Seek>(reader: R) -> Vec<(String, u64)> {
    libraries_within(reader, &mut Budget::new(MAX_NESTED, MAX_NESTED_TOTAL))
}

/// [`libraries`] spending the jars inside from a budget the caller shares between all the
/// mods of a game. Once it is spent, the jars inside stay closed.
pub fn libraries_within<R: Read + Seek>(reader: R, budget: &mut Budget) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    if let Ok(mut zip) = crate::archive::open(reader) {
        libraries_in(&mut zip, 0, budget, &mut found);
    }
    found
}

fn libraries_in<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    depth: usize,
    budget: &mut Budget,
    found: &mut Vec<(String, u64)>,
) {
    let mut inside = Vec::new();
    let mut natives = Vec::new();
    for name in zip.file_names().flatten().take(MAX_LIBRARY_ENTRIES) {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".jar") {
            inside.push(name.to_string());
        } else if crate::natives::is_library_name(&lower)
            || PACKED.iter().any(|end| lower.ends_with(end))
        {
            natives.push(name.to_string());
        }
    }
    for path in natives {
        if found.len() >= MAX_LIBRARIES_FOUND {
            return;
        }
        if path.len() <= MAX_PATH
            && let Ok(entry) = zip.by_name(&path)
        {
            let name = path.rsplit('/').next().unwrap_or(&path);
            found.push((name.to_owned(), entry.size()));
        }
    }
    if depth + 1 >= MAX_DEPTH {
        return;
    }
    for path in inside {
        if budget.spent() {
            return;
        }
        budget.jars -= 1;
        let left = budget.bytes;
        let Some(jar) = budget.bytes(zip, &path, MAX_LIBRARY_JAR) else {
            // Left closed for what others took: the answer is not the whole one.
            if left < MAX_LIBRARY_JAR && zip.by_name(&path).is_ok_and(|jar| jar.size() > left) {
                budget.bytes = 0;
            }
            continue;
        };
        if let Ok(mut inner) = crate::archive::open(Cursor::new(jar)) {
            libraries_in(&mut inner, depth + 1, budget, found);
        }
    }
}

/// The largest picture of itself a mod's jar is read for.
pub const MAX_ICON: u64 = 512 * 1024;

/// The picture a mod shows of itself in a list of mods, a PNG as its descriptor names it
/// (`icon` of Fabric and Quilt, the smallest of at least 64 pixels where there are several;
/// `logoFile` of Forge and NeoForge; `logoFile` of `mcmod.info`). None when it names none,
/// or it is not a PNG, or it is too large.
pub fn icon<R: Read + Seek>(jar: R) -> Option<Vec<u8>> {
    let mut zip = crate::archive::open(jar).ok()?;
    let path = icon_path(&mut zip)?;
    let path = path.trim_start_matches("./").trim_start_matches('/');
    let png = bytes(&mut zip, path, MAX_ICON)?;
    png.starts_with(b"\x89PNG\r\n\x1a\n").then_some(png)
}

fn icon_path<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Option<String> {
    let json = |zip: &mut zip::ZipArchive<R>, name: &str| crate::json::read(&text(zip, name)?);
    let one = |icon: &Value| match icon {
        Value::String(path) => Some(path.clone()),
        Value::Object(sizes) => {
            let mut sizes: Vec<(u32, &str)> = sizes
                .iter()
                .filter_map(|(size, path)| Some((size.parse().ok()?, path.as_str()?)))
                .collect();
            sizes.sort_unstable();
            sizes
                .iter()
                .find(|(size, _)| *size >= 64)
                .or(sizes.last())
                .map(|(_, path)| (*path).to_owned())
        }
        _ => None,
    };
    if let Some(path) = json(zip, "fabric.mod.json").and_then(|m| one(&m["icon"])) {
        return Some(path);
    }
    if let Some(path) =
        json(zip, "quilt.mod.json").and_then(|m| one(&m["quilt_loader"]["metadata"]["icon"]))
    {
        return Some(path);
    }
    for name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        let Some(table) = text(zip, name).and_then(|t| toml::from_str::<toml::Table>(&t).ok())
        else {
            continue;
        };
        let logo = |of: &toml::Table| Some(of.get("logoFile")?.as_str()?.to_owned());
        let own = table
            .get("mods")
            .and_then(toml::Value::as_array)
            .and_then(|mods| mods.first()?.as_table())
            .and_then(logo);
        if let Some(path) = own.or_else(|| logo(&table)) {
            return Some(path);
        }
    }
    let info = json(zip, "mcmod.info")?;
    let first = info
        .as_array()
        .or_else(|| info["modList"].as_array())?
        .first()?;
    first["logoFile"].as_str().map(str::to_owned)
}

fn module_of_file(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.strip_suffix(".jar").unwrap_or(file);
    let version = stem.match_indices('-').find_map(|(at, _)| {
        stem[at + 1..]
            .starts_with(|c: char| c.is_ascii_digit())
            .then_some(at)
    });
    stem[..version.unwrap_or(stem.len())]
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(".")
}

/// Reads a Forge/NeoForge library container jar that has no root `mods.toml`
/// (such as `kotlinforforge-5.x-all.jar`), collecting top-level mods from its
/// `META-INF/jarjar/metadata.json` entries into NeoForge and/or Forge manifests.
fn read_jarjar_container<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    paths: Vec<String>,
    budget: &mut Budget,
    out: &mut Vec<Manifest>,
) {
    let mut neoforge = Manifest {
        loader: Loader::NeoForge,
        mcmod: false,
        mods: Vec::new(),
        needs: Vec::new(),
        breaks: Vec::new(),
    };
    let mut forge = Manifest {
        loader: Loader::Forge,
        mcmod: false,
        mods: Vec::new(),
        needs: Vec::new(),
        breaks: Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        if budget.spent() {
            break;
        }
        budget.jars -= 1;
        let Some(inner_bytes) = budget.bytes(zip, &path, MAX_NESTED_SIZE) else {
            continue;
        };
        let Ok(mut inner) = crate::archive::open(Cursor::new(inner_bytes)) else {
            continue;
        };
        let had_neo_toml = {
            let mut neo_reader = Reader::new(&mut *budget, &mut neoforge);
            neo_reader
                .mods_toml(&mut inner, "META-INF/neoforge.mods.toml", false, 1)
                .is_some()
        };
        let mut tmp = Manifest {
            loader: Loader::Forge,
            mcmod: false,
            mods: Vec::new(),
            needs: Vec::new(),
            breaks: Vec::new(),
        };
        let mods_loader = {
            let mut tmp_reader = Reader::new(&mut *budget, &mut tmp);
            tmp_reader.mods_toml(&mut inner, "META-INF/mods.toml", false, 1)
        };
        if let Some(loader) = mods_loader {
            let target = if !had_neo_toml && loader == Loader::NeoForge {
                &mut neoforge
            } else {
                &mut forge
            };
            merge_manifest(target, tmp);
        }
    }
    if !neoforge.mods.is_empty() {
        out.push(neoforge);
    }
    if !forge.mods.is_empty() {
        out.push(forge);
    }
}

fn merge_manifest(into: &mut Manifest, from: Manifest) {
    let mut seen = Seen::of(into);
    for m in from.mods {
        if into.mods.len() < MAX_MODS && seen.mods.insert((m.id.clone(), m.version.clone())) {
            into.mods.push(m);
        }
    }
    for n in from.needs {
        if into.needs.len() < MAX_NEEDS && seen.needs.insert(n.clone()) {
            into.needs.push(n);
        }
    }
    for b in from.breaks {
        if into.breaks.len() < MAX_NEEDS && seen.breaks.insert(b.clone()) {
            into.breaks.push(b);
        }
    }
}

/// Descriptors read together: a Quilt jar may hold Fabric jars, a Forge jar
/// NeoForge's, never across.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Quilt,
    Fabric,
    Forge,
}

/// What is left for the jars inside: how many may be opened and how many
/// bytes they may unpack to.
pub struct Budget {
    jars: usize,
    bytes: u64,
}

impl Budget {
    pub fn new(jars: usize, bytes: u64) -> Self {
        Self { jars, bytes }
    }

    /// Nothing more inside may be opened.
    pub fn spent(&self) -> bool {
        self.jars == 0 || self.bytes == 0
    }

    /// A jar inside, of at most `most` bytes and what is left. What it unpacked to counts
    /// also when it does not read to its end.
    fn bytes<R: Read + Seek>(
        &mut self,
        zip: &mut zip::ZipArchive<R>,
        name: &str,
        most: u64,
    ) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let whole = read_into(zip, name, most.min(self.bytes), &mut out);
        self.bytes = self.bytes.saturating_sub(out.len() as u64);
        whole.map(|()| out)
    }
}

struct Reader<'a> {
    budget: &'a mut Budget,
    manifest: &'a mut Manifest,
    /// What the manifest already holds, so a descriptor naming one need
    /// thousands of times costs a lookup each, never a pass over the list.
    seen: Seen,
}

#[derive(Default)]
struct Seen {
    mods: HashSet<(String, Option<String>)>,
    needs: HashSet<Need>,
    breaks: HashSet<Need>,
}

impl Seen {
    fn of(manifest: &Manifest) -> Self {
        Self {
            mods: manifest
                .mods
                .iter()
                .map(|m| (m.id.clone(), m.version.clone()))
                .collect(),
            needs: manifest.needs.iter().cloned().collect(),
            breaks: manifest.breaks.iter().cloned().collect(),
        }
    }
}

fn text<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let entry = zip.by_name(name).ok()?;
    if entry.size() > MAX_TEXT {
        return None;
    }
    let mut out = Vec::new();
    entry.take(MAX_TEXT).read_to_end(&mut out).ok()?;
    // Some descriptors start with a byte order mark.
    let text = String::from_utf8_lossy(&out);
    Some(text.trim_start_matches('\u{feff}').to_owned())
}

fn bytes<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str, most: u64) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    read_into(zip, name, most, &mut out).map(|()| out)
}

/// Reads an entry of at most `most` bytes into `out`, which keeps what was read when it is
/// longer or broken.
fn read_into<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    most: u64,
    out: &mut Vec<u8>,
) -> Option<()> {
    if name.len() > MAX_PATH {
        return None;
    }
    let entry = zip.by_name(name).ok()?;
    if entry.size() > most {
        return None;
    }
    entry.take(most + 1).read_to_end(out).ok()?;
    (out.len() as u64 <= most).then_some(())
}

/// A mod ID as the loaders accept it.
pub(crate) fn clean_id(id: &str) -> Option<String> {
    let id = id.trim();
    let ok = (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b));
    ok.then(|| id.to_owned())
}

/// A mod's own name as a player may read it: one line, no placeholder,
/// no control or direction marks, at most `MAX_NAME` characters.
fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    let ok = !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && !name.contains("${")
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\u{00ad}'
                        | '\u{061c}'
                        | '\u{180e}'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}'
                        | '\u{feff}'
                )
        });
    ok.then(|| name.to_owned())
}

fn clean_version(version: &str) -> Option<String> {
    let version = version.trim();
    let ok = !version.is_empty()
        && version.len() <= MAX_VERSION
        && !version.contains("${")
        && !version.chars().any(char::is_control);
    ok.then(|| version.to_owned())
}

/// Whether a manifest is one [`read`] could give: IDs, versions and ranges
/// as it cleans them, within its bounds.
pub(crate) fn clean(manifest: &Manifest) -> bool {
    let id = |id: &str| clean_id(id).as_deref() == Some(id);
    let version = |v: &Option<String>| {
        v.as_deref()
            .is_none_or(|v| clean_version(v).as_deref() == Some(v))
    };
    let need = |n: &Need| {
        id(&n.by)
            && id(&n.id)
            && n.versions.len() <= MAX_RANGES
            && n.versions
                .iter()
                .all(|r| r.len() <= MAX_RANGE && !r.chars().any(char::is_control))
    };
    (1..=MAX_MODS).contains(&manifest.mods.len())
        && manifest.needs.len() <= MAX_NEEDS
        && manifest.breaks.len() <= MAX_NEEDS
        && manifest.mods.iter().all(|p| {
            id(&p.id)
                && version(&p.version)
                && p.name
                    .as_deref()
                    .is_none_or(|n| clean_name(n).as_deref() == Some(n))
        })
        && manifest.needs.iter().chain(&manifest.breaks).all(need)
}

/// The ranges of a need: a string, a list of them (any one), or Quilt's
/// `{"any": […]}` and `{"all": […]}`. `None` for anything else.
fn ranges(value: &Value) -> Option<Vec<String>> {
    let list: Vec<String> = match value {
        Value::Null => Vec::new(),
        Value::String(s) => vec![s.clone()],
        Value::Array(items) => items
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<_>>()?,
        Value::Object(o) if o.len() == 1 && o.contains_key("any") => ranges(&o["any"])?,
        Value::Object(o) if o.len() == 1 && o.contains_key("all") => {
            vec![ranges(&o["all"])?.join(" ")]
        }
        _ => return None,
    };
    let ok = list.len() <= MAX_RANGES
        && list
            .iter()
            .all(|r| r.len() <= MAX_RANGE && !r.chars().any(char::is_control));
    // `*` alone is any version, as no range at all.
    let list = if list.iter().any(|r| r.trim() == "*") {
        Vec::new()
    } else {
        list
    };
    ok.then_some(list)
}

fn side_of(value: &Value) -> Side {
    match value.as_str() {
        Some("client") => Side::Client,
        Some("server" | "dedicated_server") => Side::Server,
        _ => Side::Both,
    }
}

impl<'a> Reader<'a> {
    fn new(budget: &'a mut Budget, manifest: &'a mut Manifest) -> Self {
        let seen = Seen::of(manifest);
        Self {
            budget,
            manifest,
            seen,
        }
    }

    fn add_mod(
        &mut self,
        id: String,
        version: Option<String>,
        name: Option<String>,
        nested: bool,
        side: Side,
        alias: bool,
    ) {
        if self.manifest.mods.len() < MAX_MODS
            && self.seen.mods.insert((id.clone(), version.clone()))
        {
            self.manifest.mods.push(Provided {
                id,
                version,
                name,
                nested,
                side,
                alias,
            });
        }
    }

    fn add_need(&mut self, breaks: bool, need: Need) {
        let (list, seen) = if breaks {
            (&mut self.manifest.breaks, &mut self.seen.breaks)
        } else {
            (&mut self.manifest.needs, &mut self.seen.needs)
        };
        if list.len() < MAX_NEEDS && seen.insert(need.clone()) {
            list.push(need);
        }
    }

    /// Jars inside, read as `family` too.
    fn nested<R: Read + Seek>(
        &mut self,
        zip: &mut zip::ZipArchive<R>,
        paths: Vec<String>,
        family: Family,
        depth: usize,
    ) {
        if depth >= MAX_DEPTH {
            return;
        }
        // A path listed again is not unpacked again.
        let mut seen = std::collections::HashSet::new();
        for path in paths {
            if !seen.insert(path.clone()) {
                continue;
            }
            if self.budget.spent() {
                return;
            }
            self.budget.jars -= 1;
            let Some(inner) = self.budget.bytes(zip, &path, MAX_NESTED_SIZE) else {
                continue;
            };
            let Ok(mut inner) = crate::archive::open(Cursor::new(inner)) else {
                continue;
            };
            match family {
                Family::Quilt => {
                    if !self.quilt(&mut inner, true, depth + 1) {
                        self.fabric(&mut inner, true, depth + 1);
                    }
                }
                Family::Fabric => {
                    self.fabric(&mut inner, true, depth + 1);
                }
                Family::Forge => {
                    if self
                        .mods_toml(&mut inner, "META-INF/neoforge.mods.toml", true, depth + 1)
                        .is_none()
                    {
                        self.mods_toml(&mut inner, "META-INF/mods.toml", true, depth + 1);
                    }
                }
            }
        }
    }

    fn fabric<R: Read + Seek>(
        &mut self,
        zip: &mut zip::ZipArchive<R>,
        nested: bool,
        depth: usize,
    ) -> bool {
        let Some(json) = text(zip, "fabric.mod.json") else {
            return false;
        };
        let Some(value) = crate::json::read(&json) else {
            return false;
        };
        let Some(id) = value["id"].as_str().and_then(clean_id) else {
            return false;
        };
        let version = value["version"].as_str().and_then(clean_version);
        let side = side_of(&value["environment"]);
        let name = value["name"].as_str().and_then(clean_name);
        self.add_mod(id.clone(), version.clone(), name, nested, side, false);
        for other in value["provides"].as_array().into_iter().flatten() {
            if let Some(other) = other.as_str().and_then(clean_id) {
                self.add_mod(other, version.clone(), None, nested, side, true);
            }
        }
        for (key, breaks) in [("depends", false), ("breaks", true)] {
            for (other, range) in value[key].as_object().into_iter().flatten() {
                if let (Some(other), Some(versions)) = (clean_id(other), ranges(range)) {
                    self.add_need(
                        breaks,
                        Need {
                            by: id.clone(),
                            id: other,
                            versions,
                            side,
                        },
                    );
                }
            }
        }
        let paths = value["jars"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|j| j["file"].as_str().map(str::to_owned))
            .take(MAX_NESTED)
            .collect();
        self.nested(zip, paths, Family::Fabric, depth);
        true
    }

    fn quilt<R: Read + Seek>(
        &mut self,
        zip: &mut zip::ZipArchive<R>,
        nested: bool,
        depth: usize,
    ) -> bool {
        let Some(json) = text(zip, "quilt.mod.json") else {
            return false;
        };
        let Some(value) = crate::json::read(&json) else {
            return false;
        };
        let meta = &value["quilt_loader"];
        let Some(id) = meta["id"].as_str().and_then(clean_id) else {
            return false;
        };
        let version = meta["version"].as_str().and_then(clean_version);
        let side = side_of(&value["minecraft"]["environment"]);
        let name = meta["metadata"]["name"].as_str().and_then(clean_name);
        self.add_mod(id.clone(), version.clone(), name, nested, side, false);
        for other in meta["provides"].as_array().into_iter().flatten() {
            let (other, given) = match other {
                Value::String(s) => (clean_id(s), version.clone()),
                o => (
                    o["id"].as_str().and_then(clean_id),
                    o["version"]
                        .as_str()
                        .and_then(clean_version)
                        .or_else(|| version.clone()),
                ),
            };
            if let Some(other) = other {
                self.add_mod(other, given, None, nested, side, true);
            }
        }
        for (key, breaks) in [("depends", false), ("breaks", true)] {
            for need in meta[key].as_array().into_iter().flatten() {
                let (other, versions) = match need {
                    Value::String(s) => (s.as_str(), Some(Vec::new())),
                    o => {
                        // Optional needs and those with conditions are not checked.
                        if o["optional"].as_bool() == Some(true) || !o["unless"].is_null() {
                            continue;
                        }
                        (o["id"].as_str().unwrap_or_default(), ranges(&o["versions"]))
                    }
                };
                // `group:id` names the mod by its ID.
                let other = other.rsplit(':').next().and_then(clean_id);
                if let (Some(other), Some(versions)) = (other, versions) {
                    self.add_need(
                        breaks,
                        Need {
                            by: id.clone(),
                            id: other,
                            versions,
                            side,
                        },
                    );
                }
            }
        }
        let paths = meta["jars"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|j| j.as_str().map(str::to_owned))
            .take(MAX_NESTED)
            .collect();
        self.nested(zip, paths, Family::Quilt, depth);
        true
    }

    /// A `mods.toml` or `neoforge.mods.toml`: the loader it is for, NeoForge
    /// when it names NeoForge (or is NeoForge's own file name).
    fn mods_toml<R: Read + Seek>(
        &mut self,
        zip: &mut zip::ZipArchive<R>,
        name: &str,
        nested: bool,
        depth: usize,
    ) -> Option<Loader> {
        let table: toml::Table = toml::from_str(&text(zip, name)?).ok()?;
        let mut jar_version: Option<Option<String>> = None;
        let mut ids = Vec::new();
        for entry in table.get("mods")?.as_array()?.iter().take(MAX_MODS) {
            let Some(id) = entry
                .get("modId")
                .and_then(toml::Value::as_str)
                .and_then(clean_id)
            else {
                continue;
            };
            let version = match entry.get("version").and_then(toml::Value::as_str) {
                Some(v) if v.contains("${file.jarVersion}") => jar_version
                    .get_or_insert_with(|| text_of_manifest(zip))
                    .clone(),
                Some(v) => clean_version(v),
                None => None,
            };
            let name = entry
                .get("displayName")
                .and_then(toml::Value::as_str)
                .and_then(clean_name);
            self.add_mod(id.clone(), version, name, nested, Side::Both, false);
            ids.push(id);
        }
        if ids.is_empty() {
            return None;
        }
        // The language provider the jar's mods are written for and the versions it takes
        // (`javafml` 10 is FML 10, NeoForge for 1.21.9 and later): a jar marked for 1.21.x
        // whose provider is too new for the game does not load (Simply Houses, 2026-11-25).
        if let Some(provider) = table
            .get("modLoader")
            .and_then(toml::Value::as_str)
            .map(str::to_ascii_lowercase)
            .filter(|l| LANGUAGE_PROVIDERS.contains(&l.as_str()))
            && let Some(range) = table
                .get("loaderVersion")
                .and_then(toml::Value::as_str)
                .map(str::trim)
                .filter(|r| !r.is_empty() && r.len() <= MAX_RANGE)
                .filter(|r| !r.chars().any(char::is_control))
        {
            self.add_need(
                false,
                Need {
                    by: ids[0].clone(),
                    id: provider,
                    versions: vec![range.to_owned()],
                    side: Side::Both,
                },
            );
        }
        // FML 4 and later (NeoForge's own file name) read only `type`: a dependency
        // without one is required, whatever `mandatory` says (All The Arcanist Gear's
        // Patchouli, 2026-11-25).
        let typed_only = name.ends_with("neoforge.mods.toml");
        let mut neo = typed_only;
        if let Some(deps) = table.get("dependencies").and_then(toml::Value::as_table) {
            // A `mods.toml` is NeoForge's only when it needs NeoForge and names no
            // Forge: a jar for both says so with optional entries for each
            // (Terralith, Packet Fixer), and Forge reads it.
            if !typed_only {
                let entries = || {
                    deps.values()
                        .take(MAX_MODS)
                        .filter_map(toml::Value::as_array)
                        .flatten()
                        .take(MAX_MODS * MAX_NEEDS)
                };
                let named = |dep: &toml::Value, id: &str| {
                    dep.get("modId").and_then(toml::Value::as_str) == Some(id)
                };
                let needs_neo = entries().any(|dep| {
                    named(dep, "neoforge")
                        && dep.get("mandatory").and_then(toml::Value::as_bool) != Some(false)
                        && dep
                            .get("type")
                            .and_then(toml::Value::as_str)
                            .is_none_or(|t| t.eq_ignore_ascii_case("required"))
                });
                neo = needs_neo && !entries().any(|dep| named(dep, "forge"));
            }
            for (owner, list) in deps.iter().take(MAX_MODS) {
                // The loader reads only the tables of the jar's own mods: Farsight's
                // `dependencies.farsight` for its mod `farsight_view` asks for a
                // Cupboard too new, and Forge starts it anyway (All the Mods 9).
                let Some(by) = clean_id(owner).filter(|o| ids.contains(o)) else {
                    continue;
                };
                for dep in list.as_array().into_iter().flatten().take(MAX_NEEDS) {
                    let Some(other) = dep
                        .get("modId")
                        .and_then(toml::Value::as_str)
                        .and_then(clean_id)
                    else {
                        continue;
                    };
                    let kind = match dep.get("type").and_then(toml::Value::as_str) {
                        Some(t) => t.to_ascii_lowercase(),
                        None if !typed_only
                            && dep.get("mandatory").and_then(toml::Value::as_bool)
                                == Some(false) =>
                        {
                            "optional".to_owned()
                        }
                        None => "required".to_owned(),
                    };
                    let breaks = match kind.as_str() {
                        "required" => false,
                        "incompatible" => true,
                        _ => continue,
                    };
                    let side = match dep.get("side").and_then(toml::Value::as_str) {
                        Some(s) if s.eq_ignore_ascii_case("client") => Side::Client,
                        Some(s) if s.eq_ignore_ascii_case("server") => Side::Server,
                        _ => Side::Both,
                    };
                    let versions = match dep.get("versionRange").and_then(toml::Value::as_str) {
                        None => Vec::new(),
                        Some(r) if r.len() > MAX_RANGE || r.chars().any(char::is_control) => {
                            continue;
                        }
                        Some(r) if r.trim().is_empty() || r.trim() == "*" => Vec::new(),
                        Some(r) => vec![r.trim().to_owned()],
                    };
                    self.add_need(
                        breaks,
                        Need {
                            by: by.clone(),
                            id: other,
                            versions,
                            side,
                        },
                    );
                }
            }
        }
        let paths = jarjar_paths(zip);
        if !paths.is_empty() {
            self.nested(zip, paths, Family::Forge, depth);
        }
        Some(if neo { Loader::NeoForge } else { Loader::Forge })
    }

    /// `mcmod.info` of Forge before 1.13: the mods, and the mods they need, from
    /// here when `useDependencyInformation` makes Forge read them so, and from
    /// their `@Mod` annotations. Forge loads a mod by its annotation alone: `bare`,
    /// the jar named itself nowhere else, so one without `mcmod.info` (or with one
    /// that names nothing readable) is the mods its annotations say.
    fn mcmod<R: Read + Seek>(&mut self, zip: &mut zip::ZipArchive<R>, bare: bool) -> bool {
        let value = text(zip, "mcmod.info").and_then(|json| crate::json::read(&json));
        let value = match value {
            Some(value) => value,
            _ if bare => Value::Null,
            _ => return false,
        };
        let list = value
            .as_array()
            .or_else(|| value["modList"].as_array())
            .cloned()
            .unwrap_or_default();
        let before = self.manifest.mods.len();
        for entry in list.iter().take(MAX_MODS) {
            if let Some(id) = entry["modid"]
                .as_str()
                .map(str::to_ascii_lowercase)
                .as_deref()
                .and_then(clean_id)
            {
                let version = entry["version"].as_str().and_then(clean_version);
                // Named, not required: a bare Maven version takes any.
                if let Some(game) = entry["mcversion"].as_str().and_then(clean_version) {
                    self.add_need(
                        false,
                        Need {
                            by: id.clone(),
                            id: "minecraft".to_owned(),
                            versions: vec![game],
                            side: Side::Both,
                        },
                    );
                }
                if entry["useDependencyInformation"].as_bool() == Some(true) {
                    let required = entry["requiredMods"].as_array().into_iter().flatten();
                    for need in required.take(MAX_NEEDS).filter_map(Value::as_str) {
                        self.add_old_need(&id, need.split('@').next().unwrap_or_default());
                    }
                }
                let name = entry["name"].as_str().and_then(clean_name);
                self.add_mod(id, version, name, false, Side::Both, false);
            }
        }
        if self.manifest.mods.len() == before && !bare {
            return false;
        }
        // The rest is written in the code of the mods named here; a jar that names
        // none (no `mcmod.info`, or one Forge cannot read) is the mods its code says.
        // A class of a mod a named jar does not list is a shaded copy, not its own.
        let unnamed = self.manifest.mods.len() == before;
        for (by, needs) in crate::old_forge::needs(zip) {
            let Some(by) = clean_id(&by.to_ascii_lowercase()) else {
                continue;
            };
            if unnamed && !self.manifest.mods[before..].iter().any(|m| m.id == by) {
                self.add_mod(by.clone(), None, None, false, Side::Both, false);
            }
            if self.manifest.mods[before..].iter().any(|m| m.id == by) {
                for need in needs {
                    self.add_old_need(&by, &need);
                }
            }
        }
        self.manifest.mods.len() > before
    }

    /// Mod `by` of Forge before 1.13 needs mod `need`, of any version: the
    /// version it asks for is the one the mod's code gives, which its file may not.
    fn add_old_need(&mut self, by: &str, need: &str) {
        let Some(need) = clean_id(&need.trim().to_ascii_lowercase()) else {
            return;
        };
        if OLD_FORGE_OWN.contains(&need.as_str()) || need == by {
            return;
        }
        self.add_need(
            false,
            Need {
                by: by.to_owned(),
                id: need,
                versions: Vec::new(),
                side: Side::Both,
            },
        );
    }
}

/// What Forge before 1.13 gives itself, named in `requiredMods`.
const OLD_FORGE_OWN: [&str; 5] = ["minecraft", "forge", "fml", "mcp", "minecraftforge"];

/// `Implementation-Version` of the jar's manifest, which `${file.jarVersion}`
/// stands for.
fn text_of_manifest<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Option<String> {
    let manifest = text(zip, "META-INF/MANIFEST.MF")?;
    manifest
        .lines()
        .find_map(|l| l.strip_prefix("Implementation-Version:"))
        .and_then(clean_version)
}
