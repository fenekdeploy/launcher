//! Lays Forge's and NeoForge's changes over the game without Java.
//!
//! Their installers end with a Java tool that reads the changes (`data/client.lzma`)
//! and writes the changed game: the step a phone short on memory lost most often. This
//! does the same work inside the launcher, with little memory. The loader's own tool
//! stays the other way: it runs for a step this does not know, when this fails, and
//! for everyone once the update server says so ([`OWN_STEP`]). Which versions of the tools
//! it stands in for: [`super::tools`].
//!
//! The jar is the one the tool writes, byte for byte ([`super::deflate`]), so the hash
//! that Forge declares and the one an installation recorded hold for both ways.
//!
//! Two forms of changes are read:
//! - `binarypatcher`: a jar of `.binpatch` files, one for each class;
//! - `installertools` of NeoForge 1.21.11 and newer (`PROCESS_MINECRAFT_JAR`): one bundle.
//!
//! Before 26.1 the game's classes get other names first ([`super::renamer`]): in a step of
//! its own, or on NeoForge 1.21.11 in this one. Before that the game's classes are taken
//! out of its file ([`super::splitter`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use sha2::Digest as _;

use super::jar::{
    DosTime, GAME, Jar, MAX_ENTRY, Made, is_signature, order, put, read, sound_name,
    without_signatures,
};
use super::names::{Mapping, NAMES, java_place, java_room};
use crate::download::CancelToken;
use crate::install::descriptor::validate_relative_path;
use crate::signed_data::tuning::Knob;
use crate::storage::paths::is_within;

/// Whether the launcher does the step itself (1) or Java tools do all of them (0): the
/// way back to the loaders' own installers without a new launcher.
pub const OWN_STEP: Knob = Knob {
    name: "forgeOwnStep",
    built_in: 1,
    min: 0,
    max: 1,
};

/// Whether the launcher does the step itself now.
pub fn on() -> bool {
    OWN_STEP.get() == 1
}

/// The changes, unpacked (7 to 9 MB today).
const MAX_CHANGES: usize = 64 * 1024 * 1024;

/// How the step went.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Another tool's step, or one with settings this does not know.
    NotOurs,
    Cancelled,
    /// Why it did not work, in words for the console.
    Failed(&'static str),
}

/// The libraries in a dedicated server's file (40 to 80, and 60 MB, today).
const MAX_LIBRARIES: usize = 512;
const MAX_UNPACKED: usize = 512 * 1024 * 1024;

const DAMAGED: &str = "the changes can't be read";
const OTHER_GAME: &str = "the changes are for another game file";

/// What a step asks for.
#[derive(Debug, PartialEq, Eq)]
struct Job {
    game: PathBuf,
    changes: PathBuf,
    output: PathBuf,
    form: Form,
}

#[derive(Debug, PartialEq, Eq)]
enum Form {
    Jar(JarForm),
    Bundle(BundleForm),
}

#[derive(Debug, PartialEq, Eq)]
struct BundleForm {
    /// The time new files get.
    created: DosTime,
    /// The classes get other names first, in the same step (NeoForge 1.21.11), and the game
    /// is described as a mod.
    names: Option<NameFiles>,
    /// Where the libraries inside a dedicated server's file go.
    libraries: Option<PathBuf>,
}

/// Where the classes' names come from.
#[derive(Debug, PartialEq, Eq)]
struct NameFiles {
    /// Mojang's own names, from the new ones to the old.
    mojang: PathBuf,
    /// NeoForge's names of parameters, packed.
    parameters: PathBuf,
}

impl NameFiles {
    fn read(&self) -> Made<Mapping> {
        let bytes = |path: &Path| {
            let size = std::fs::metadata(path).map_err(|_| NAMES)?.len();
            (size <= MAX_CHANGES as u64).then_some(()).ok_or(NAMES)?;
            std::fs::read(path).map_err(|_| NAMES)
        };
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).map_err(|_| NAMES);
        let mut names = Mapping::read(&text(bytes(&self.mojang)?)?, true).ok_or(NAMES)?;
        let packed = bytes(&self.parameters)?;
        let more = super::lzma::unpack(&packed, MAX_CHANGES).ok_or(NAMES)?;
        names.merge(Mapping::read(&text(more)?, false).ok_or(NAMES)?);
        Ok(names)
    }
}

/// How a version of `binarypatcher` writes its jar.
#[derive(Debug, PartialEq, Eq)]
struct JarForm {
    /// Files that are not classes come along.
    data: bool,
    /// Classes without a change come along.
    unpatched: bool,
    store: bool,
    marker: Option<String>,
    /// New classes come in the order of Java's `HashMap` (1.0 and 1.1), not by name.
    hashed: bool,
    /// The time every file gets.
    time: DosTime,
    /// Signatures are taken out of the manifest (since 1.3).
    unsigned: bool,
    /// The game's files come in the order of the jar's list, not as they lie in it.
    listed: bool,
}

/// Runs the step of `tool` (its Maven coordinate) if it is one of ours.
pub fn run(tool: &str, args: &[String], maven_root: &Path, cancel: &CancelToken) -> Outcome {
    let Some(mut job) = job(tool, args) else {
        return match super::renamer::run(tool, args, maven_root, cancel) {
            Outcome::NotOurs => super::splitter::run(tool, args, maven_root, cancel),
            outcome => outcome,
        };
    };
    if let Form::Bundle(form) = &mut job.form {
        form.libraries = (form.libraries.take())
            .filter(|folder| folder == maven_root || is_within(maven_root, folder));
    }
    if !is_within(maven_root, &job.output) {
        return Outcome::NotOurs;
    }
    match build(&job, cancel) {
        Ok(Some(jar)) => match put(&job.output, &jar) {
            Ok(()) => Outcome::Done,
            Err(reason) => Outcome::Failed(reason),
        },
        Ok(None) => Outcome::Cancelled,
        Err(reason) => Outcome::Failed(reason),
    }
}

/// Whether the launcher does this step itself: the nightly check of loader builds
/// (`tests/live_loader_builds.rs`) looks for steps it does not know yet.
pub fn knows(tool: &str, args: &[String]) -> bool {
    job(tool, args).is_some()
        || super::renamer::knows(tool, args)
        || super::splitter::knows(tool, args)
        || super::tools::plain_names(tool, args)
}

/// Reads the step's settings; `None` for any that is not known here.
fn job(tool: &str, args: &[String]) -> Option<Job> {
    let like = super::tools::like(tool)?;
    let mut values: BTreeMap<&str, &str> = BTreeMap::new();
    let mut flags = HashSet::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let known = match arg.as_str() {
            "--clean"
            | "--input"
            | "--output"
            | "--apply"
            | "--apply-patches"
            | "--marker"
            | "--task"
            | "--input-mappings"
            | "--neoform-data"
            | "--extract-libraries-to" => values.insert(arg, rest.next()?).is_none(),
            "--data" | "--unpatched" | "--store" | "--no-mod-manifest" => {
                flags.insert(arg.as_str())
            }
            _ => false,
        };
        if !known {
            return None;
        }
    }
    let mut value = |name: &str| values.remove(name);
    let output = PathBuf::from(value("--output")?);
    let one_step = like == "neoforge-bundle-4.0.6";
    let job = if one_step || like == "neoforge-bundle-4" {
        let known = if one_step {
            flags.is_empty()
        } else {
            flags.len() == 1 && flags.contains("--no-mod-manifest")
        };
        if !known || value("--task")? != "PROCESS_MINECRAFT_JAR" {
            return None;
        }
        let libraries = value("--extract-libraries-to").map(PathBuf::from);
        let names = if one_step {
            Some(NameFiles {
                mojang: value("--input-mappings")?.into(),
                parameters: value("--neoform-data")
                    .filter(|p| p.ends_with(".lzma"))?
                    .into(),
            })
        } else {
            None
        };
        Job {
            game: value("--input")?.into(),
            changes: value("--apply-patches")?.into(),
            output,
            form: Form::Bundle(BundleForm {
                created: DosTime::of_new_files()?,
                names,
                libraries,
            }),
        }
    } else {
        let (hashed, unsigned, listed, time) = match like.as_str() {
            "forge-patcher-1.0.5" => (true, false, false, DosTime::EPOCH),
            "forge-patcher-1.0.6" => (true, false, false, DosTime::FORGE_1_0_6),
            "forge-patcher-1.0.7" => (true, false, false, DosTime::FORGE),
            "forge-patcher-1.2" | "neoforge-patcher-2" => (false, false, false, DosTime::FORGE),
            "forge-patcher-1.3" => (false, true, false, DosTime::FORGE),
            "neoforge-patcher-3" => (false, false, true, DosTime::FORGE),
            _ => return None,
        };
        if flags.contains("--no-mod-manifest") {
            return None;
        }
        Job {
            game: value("--clean")?.into(),
            changes: value("--apply")?.into(),
            output,
            form: Form::Jar(JarForm {
                data: flags.contains("--data"),
                unpatched: flags.contains("--unpatched"),
                store: flags.contains("--store"),
                marker: value("--marker").map(str::to_owned),
                hashed,
                time,
                unsigned,
                listed,
            }),
        }
    };
    values.is_empty().then_some(job)
}

/// The changed game, or `None` when cancelled.
fn build(job: &Job, cancel: &CancelToken) -> Made<Option<Vec<u8>>> {
    let packed = std::fs::read(&job.changes).map_err(|_| DAMAGED)?;
    let changes = super::lzma::unpack(&packed, MAX_CHANGES).ok_or(DAMAGED)?;
    drop(packed);
    let file = std::fs::File::open(&job.game).map_err(|_| GAME)?;
    let file: Box<dyn Source> = Box::new(std::io::BufReader::new(file));
    let mut game = zip::ZipArchive::new(file).map_err(|_| GAME)?;
    match &job.form {
        Form::Jar(form) => from_jar(&changes, &mut game, form, cancel),
        Form::Bundle(form) => from_bundle(&changes, &mut game, form, cancel),
    }
}

/// The game's file, or the one inside a server's.
trait Source: std::io::Read + std::io::Seek {}
impl<T: std::io::Read + std::io::Seek> Source for T {}
type Game = zip::ZipArchive<Box<dyn Source>>;

/// One class's change in a `binarypatcher` jar.
struct Change<'a> {
    exists: bool,
    checksum: u32,
    data: &'a [u8],
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Made<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(DAMAGED)?;
        self.0 = rest;
        Ok(taken)
    }

    fn u8(&mut self) -> Made<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Made<u16> {
        Ok(u16::from_be_bytes(
            self.take(2)?.try_into().map_err(|_| DAMAGED)?,
        ))
    }

    fn u32(&mut self) -> Made<u32> {
        Ok(u32::from_be_bytes(
            self.take(4)?.try_into().map_err(|_| DAMAGED)?,
        ))
    }

    fn name(&mut self) -> Made<&'a str> {
        let length = usize::from(self.u16()?);
        let name = std::str::from_utf8(self.take(length)?).map_err(|_| DAMAGED)?;
        sound_name(name).then_some(name).ok_or(DAMAGED)
    }
}

fn from_jar(
    changes: &[u8],
    game: &mut Game,
    form: &JarForm,
    cancel: &CancelToken,
) -> Made<Option<Vec<u8>>> {
    let mut patches = zip::ZipArchive::new(Cursor::new(changes)).map_err(|_| DAMAGED)?;
    let mut files = Vec::new();
    let mut total = 0;
    for index in order(&mut patches, false).ok_or(DAMAGED)? {
        let mut entry = patches.by_index(index).map_err(|_| DAMAGED)?;
        if !entry.name().is_ok_and(|name| name.ends_with(".binpatch")) {
            continue;
        }
        let bytes = read(&mut entry).ok_or(DAMAGED)?;
        total += bytes.len();
        if total > MAX_CHANGES {
            return Err(DAMAGED);
        }
        files.push(bytes);
    }
    let mut names = Vec::new();
    let mut by_class: HashMap<&str, Vec<Change<'_>>> = HashMap::new();
    for file in &files {
        let mut reader = Reader(file);
        if reader.u8()? != 1 {
            return Err(DAMAGED);
        }
        let class = reader.name()?;
        reader.name()?;
        let exists = reader.u8()? != 0;
        let checksum = if exists { reader.u32()? } else { 0 };
        let length = usize::try_from(reader.u32()?).map_err(|_| DAMAGED)?;
        let change = Change {
            exists,
            checksum,
            data: reader.take(length)?,
        };
        let all = by_class.entry(class).or_default();
        if all.is_empty() {
            names.push(class);
        }
        all.push(change);
    }
    let apply = |mut data: Vec<u8>, class: &str| -> Made<Option<Vec<u8>>> {
        let Some(all) = by_class.get(class) else {
            return Ok(None);
        };
        for change in all {
            if change.exists == data.is_empty() || adler32(&data) != change.checksum {
                return Err(OTHER_GAME);
            }
            data = if change.data.is_empty() {
                Vec::new()
            } else {
                changed(&data, change.data)?
            };
        }
        Ok(Some(data))
    };

    let mut jar = Jar::new(form.store);
    let mut done = HashSet::new();
    let time = form.time;
    for index in order(game, form.listed).ok_or(GAME)? {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        let mut entry = game.by_index(index).map_err(|_| GAME)?;
        let name = entry.name().map_err(|_| GAME)?.into_owned();
        if let Some(class) = name.strip_suffix(".class") {
            if by_class.contains_key(class) {
                let data = read(&mut entry).ok_or(GAME)?;
                let data = apply(data, class)?.unwrap_or_default();
                if !data.is_empty() {
                    jar.add(&name, &data, time)?;
                }
                done.insert(class.to_owned());
            } else if form.unpatched {
                jar.add(&name, &read(&mut entry).ok_or(GAME)?, time)?;
            }
        } else if form.data {
            if form.unsigned && is_signature(&name) {
                continue;
            }
            let mut data = read(&mut entry).ok_or(GAME)?;
            if form.unsigned && name.eq_ignore_ascii_case("META-INF/MANIFEST.MF") {
                data = without_signatures(data).ok_or(GAME)?;
            }
            jar.add(&name, &data, time)?;
        }
    }
    if form.hashed {
        in_hash_order(&mut names);
    } else {
        names.sort_unstable();
    }
    for class in names {
        if done.contains(class) {
            continue;
        }
        let data = apply(Vec::new(), class)?.unwrap_or_default();
        if !data.is_empty() {
            jar.add(&format!("{class}.class"), &data, time)?;
        }
    }
    if let Some(marker) = &form.marker {
        if !sound_name(marker) {
            return Err(DAMAGED);
        }
        jar.add_stored(marker, &[], time)?;
    }
    jar.finish().map(Some)
}

/// NeoForge's bundle: `NFPATCHBUNDLE001`, the count, the sides, then each change.
const BUNDLE: &[u8] = b"NFPATCHBUNDLE001";
const CLIENT: u8 = 1;
const SERVER: u8 = 2;

enum Kind {
    New,
    Change(u32),
    Remove,
}

/// The changes of one side.
struct Bundle<'c> {
    names: Vec<&'c str>,
    by_name: HashMap<&'c str, (Kind, &'c [u8])>,
    /// How many found their file.
    done: usize,
}

impl<'c> Bundle<'c> {
    fn read(changes: &'c [u8], side: u8) -> Made<Self> {
        let mut reader = Reader(changes);
        if reader.take(BUNDLE.len())? != BUNDLE {
            return Err(DAMAGED);
        }
        let count = reader.u32()?;
        if reader.u8()? & side == 0 {
            return Err(OTHER_GAME);
        }
        let mut names = Vec::new();
        let mut by_name = HashMap::new();
        for _ in 0..count {
            let flags = reader.u8()?;
            let name = reader.name()?;
            let kind = match flags & 0x18 {
                0x00 => Kind::New,
                0x08 => Kind::Change(reader.u32()?),
                0x10 => Kind::Remove,
                _ => return Err(DAMAGED),
            };
            let length = usize::try_from(reader.u32()?).map_err(|_| DAMAGED)?;
            let data = reader.take(length)?;
            if flags & side == 0 {
                continue;
            }
            if by_name.insert(name, (kind, data)).is_some() {
                return Err(DAMAGED);
            }
            names.push(name);
        }
        Ok(Self {
            names,
            by_name,
            done: 0,
        })
    }

    /// The file as the changes leave it, or `None` when they take it out.
    fn change(&mut self, name: &str, clean: Vec<u8>) -> Made<Option<Vec<u8>>> {
        let Some((kind, data)) = self.by_name.get(name) else {
            return Ok(Some(clean));
        };
        self.done += 1;
        match kind {
            Kind::New => Err(OTHER_GAME),
            Kind::Remove => Ok(None),
            Kind::Change(checksum) if adler32(&clean) != *checksum => Err(OTHER_GAME),
            Kind::Change(_) => changed(&clean, data).map(Some),
        }
    }

    /// Adds the new files after the game's.
    fn finish(mut self, jar: &mut Jar, folders: &mut HashSet<String>, time: DosTime) -> Made<()> {
        for name in &self.names {
            if let Some((Kind::New, data)) = self.by_name.get(name) {
                jar.add_with_folder(name, data, time, folders)?;
                self.done += 1;
            }
        }
        // Every change found its file.
        (self.done == self.by_name.len())
            .then_some(())
            .ok_or(OTHER_GAME)
    }
}

fn from_bundle(
    changes: &[u8],
    game: &mut Game,
    form: &BundleForm,
    cancel: &CancelToken,
) -> Made<Option<Vec<u8>>> {
    let mut inner = server_inside(game, form.libraries.as_deref(), cancel)?;
    let game = inner.as_mut().unwrap_or(game);
    let client = game
        .index_for_name("net/minecraft/client/main/Main.class")
        .is_some();
    let mut bundle = Bundle::read(changes, if client { CLIENT } else { SERVER })?;
    let mut version = Vec::new();
    let (mut jar, mut folders) = match &form.names {
        Some(names) => {
            let mut change = |name: &str, data: Vec<u8>| {
                let data = bundle.change(name, data)?;
                if name == "version.json" {
                    version = data.clone().unwrap_or_default();
                }
                Ok(data)
            };
            let way = super::renamer::Way::in_one_step();
            match super::renamer::rename(game, names.read()?, &way, &mut change, cancel)? {
                Some(made) => made,
                None => return Ok(None),
            }
        }
        None => {
            let mut jar = Jar::new(false);
            let mut folders = HashSet::new();
            for index in order(game, true).ok_or(GAME)? {
                if cancel.is_cancelled() {
                    return Ok(None);
                }
                let mut entry = game.by_index(index).map_err(|_| GAME)?;
                let name = entry.name().map_err(|_| GAME)?.into_owned();
                if name.ends_with('/') || is_signature(&name) {
                    continue;
                }
                let time = DosTime::of(&entry)?;
                let data = read(&mut entry).ok_or(GAME)?;
                if let Some(data) = bundle.change(&name, data)? {
                    jar.add_with_folder(&name, &data, time, &mut folders)?;
                }
            }
            (jar, folders)
        }
    };
    bundle.finish(&mut jar, &mut folders, form.created)?;
    if form.names.is_some() {
        let manifest = mod_manifest(&version)?;
        let name = "META-INF/neoforge.mods.toml";
        jar.add_with_folder(name, manifest.as_bytes(), DosTime::FOLDER, &mut folders)?;
    }
    jar.finish().map(Some)
}

/// What tells NeoForge that the game itself is a mod.
fn mod_manifest(version: &[u8]) -> Made<String> {
    let version: serde_json::Value = serde_json::from_slice(version).map_err(|_| GAME)?;
    let id = version["id"].as_str().ok_or(GAME)?;
    if !super::valid_version(id) {
        return Err(GAME);
    }
    Ok(format!(
        "modLoader=\"minecraft\"\nlicense=\"Minecraft EULA\"\n[[mods]]\nmodId=\"minecraft\"\n\
         version=\"{id}\"\ndisplayName=\"Minecraft\"\nauthors=\"Mojang Studios\"\ndescription=\"\"\n"
    ))
}

/// A dedicated server's file holds the game as a jar inside it, beside its libraries: that
/// jar, once the libraries are in `folder`. Each is checked by the hash its list gives.
fn server_inside(
    game: &mut Game,
    folder: Option<&Path>,
    cancel: &CancelToken,
) -> Made<Option<Game>> {
    let mut text = |name: &str| -> Option<String> {
        String::from_utf8(read(&mut game.by_name(name).ok()?)?).ok()
    };
    let packed = text("META-INF/MANIFEST.MF")
        .is_some_and(|m| m.lines().any(|l| l.trim_end() == "Bundler-Format: 1.0"));
    if !packed {
        return Ok(None);
    }
    let libraries = text("META-INF/libraries.list").ok_or(GAME)?;
    let versions = text("META-INF/versions.list").ok_or(GAME)?;
    let folder = folder.ok_or(GAME)?;
    let mut inside = |kind: &str, line: &str| -> Made<(String, Vec<u8>)> {
        let [hash, _, path] = line.split('\t').collect::<Vec<_>>()[..] else {
            return Err(GAME);
        };
        validate_relative_path(path).map_err(|_| GAME)?;
        let name = format!("META-INF/{kind}/{path}");
        let jar = read(&mut game.by_name(&name).map_err(|_| GAME)?).ok_or(GAME)?;
        (hex::encode(sha2::Sha256::digest(&jar)) == hash)
            .then(|| (path.to_owned(), jar))
            .ok_or(GAME)
    };
    let mut jars = versions.lines().filter(|line| line.ends_with(".jar"));
    let (Some(line), None) = (jars.next(), jars.next()) else {
        return Err(GAME);
    };
    let (_, jar) = inside("versions", line)?;
    let (mut seen, mut unpacked) = (HashSet::new(), 0);
    for line in libraries.lines() {
        if cancel.is_cancelled() {
            break;
        }
        let (path, library) = inside("libraries", line)?;
        unpacked += library.len();
        let file = folder.join(&path);
        if !seen.insert(path) || seen.len() > MAX_LIBRARIES || unpacked > MAX_UNPACKED {
            return Err(GAME);
        }
        put(&file, &library)?;
    }
    let inner: Box<dyn Source> = Box::new(Cursor::new(jar));
    zip::ZipArchive::new(inner).map(Some).map_err(|_| GAME)
}

/// Applies a change in the GDIFF format (W3C, 1997).
fn changed(clean: &[u8], change: &[u8]) -> Made<Vec<u8>> {
    let mut reader = Reader(change);
    if reader.take(5)? != [0xd1, 0xff, 0xd1, 0xff, 4] {
        return Err(DAMAGED);
    }
    let mut out = Vec::with_capacity(clean.len() + change.len());
    loop {
        let command = reader.u8()?;
        let (from, length) = match command {
            0 => return Ok(out),
            1..=248 => {
                let length = match command {
                    247 => usize::from(reader.u16()?),
                    248 => reader.u32()? as usize,
                    short => usize::from(short),
                };
                if out.len() + length > MAX_ENTRY {
                    return Err(DAMAGED);
                }
                out.extend_from_slice(reader.take(length)?);
                continue;
            }
            249 => (u64::from(reader.u16()?), u32::from(reader.u8()?)),
            250 => (u64::from(reader.u16()?), u32::from(reader.u16()?)),
            251 => (u64::from(reader.u16()?), reader.u32()?),
            252 => (u64::from(reader.u32()?), u32::from(reader.u8()?)),
            253 => (u64::from(reader.u32()?), u32::from(reader.u16()?)),
            254 => (u64::from(reader.u32()?), reader.u32()?),
            255 => {
                let high = u64::from(reader.u32()?);
                ((high << 32) | u64::from(reader.u32()?), reader.u32()?)
            }
        };
        let from = usize::try_from(from).map_err(|_| DAMAGED)?;
        let to = from.checked_add(length as usize).ok_or(DAMAGED)?;
        let copied = clean.get(from..to).ok_or(DAMAGED)?;
        if out.len() + copied.len() > MAX_ENTRY {
            return Err(DAMAGED);
        }
        out.extend_from_slice(copied);
    }
}

/// The checksum the changes name a class by; 0 for no class.
fn adler32(data: &[u8]) -> u32 {
    if data.is_empty() {
        return 0;
    }
    let (mut a, mut b) = (1_u32, 0_u32);
    for part in data.chunks(5552) {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    (b << 16) | a
}

/// The order in which Java's `HashMap` gives strings back that were put in one by one.
fn in_hash_order(names: &mut [&str]) {
    // `computeIfAbsent`, which the tools use, makes room one name later, and puts a new name
    // before the others of its place.
    let room = java_room(names.len().saturating_sub(1));
    names.reverse();
    names.sort_by_key(|name| java_place(name.as_bytes(), room));
}

#[cfg(test)]
#[path = "binpatch_tests.rs"]
mod tests;
