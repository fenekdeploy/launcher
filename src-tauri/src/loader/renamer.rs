//! Gives the game's classes readable names without Java, for Forge and NeoForge before
//! game version 26.1.
//!
//! The step is the heaviest of an installation: the Java tool holds the whole game in
//! memory several times over, and a phone short on memory ends it. This holds one class
//! at a time beside the finished jar. The next step names every class by a checksum and
//! Forge declares the hash of the jar, so the result is the tool's own, byte for byte
//! ([`super::classfile`]).

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::binpatch::Outcome;
use super::classfile::{AnnotationFix, Change, Work, Written, rewrite};
use super::jar::{self, DosTime, GAME, Jar, Made};
use super::names::{AnnotationValues, Habits, Mapping, NAMES, Names};
use crate::download::CancelToken;
use crate::storage::paths::is_within;

const CLASS: &str = "a class of the game is of a kind this does not know";
const TWICE: &str = "two files of the game get one name";

/// The names of abstract methods' parameters, for a decompiler.
const PARAMETERS: &str = "fernflower_abstract_parameter_names.txt";
const MANIFEST: &str = "META-INF/MANIFEST.MF";

/// What the versions of the tool do differently.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Version {
    /// The first pass begins with the constants of the old class.
    keep_constants: bool,
    annotations: AnnotationFix,
    /// A record without parts is marked as one.
    mark_records: bool,
    habits: Habits,
}

#[derive(Debug, PartialEq)]
struct Job {
    game: PathBuf,
    names: PathBuf,
    output: PathBuf,
    reverse: bool,
    way: Way,
}

/// How the classes are renamed and written.
#[derive(Debug, PartialEq)]
pub(super) struct Way {
    version: Version,
    annotations: bool,
    records: bool,
    variables: bool,
    source: bool,
    unsigned: bool,
    /// Every folder on the way to a file is written, not only the one it is in.
    every_folder: bool,
    /// The manifest counts as a new file when it names a class that got another name.
    new_manifest: bool,
}

impl Way {
    /// As NeoForge's tool that renames and changes the game in one step does it
    /// (`installertools` 4.0.6 with the renaming tool 2.0.16 inside).
    pub(super) fn in_one_step() -> Self {
        Self {
            version: new(AnnotationValues::Renamed),
            annotations: true,
            records: true,
            variables: true,
            source: true,
            unsigned: true,
            every_folder: false,
            new_manifest: true,
        }
    }
}

/// Runs the step of `tool` (its Maven coordinate) if it is one of ours.
pub(super) fn run(tool: &str, args: &[String], maven_root: &Path, cancel: &CancelToken) -> Outcome {
    let Some(job) = job(tool, args).filter(|job| is_within(maven_root, &job.output)) else {
        return Outcome::NotOurs;
    };
    match build(&job, cancel) {
        Ok(Some(jar)) => match jar::put(&job.output, &jar) {
            Ok(()) => Outcome::Done,
            Err(reason) => Outcome::Failed(reason),
        },
        Ok(None) => Outcome::Cancelled,
        Err(reason) => Outcome::Failed(reason),
    }
}

pub(super) fn knows(tool: &str, args: &[String]) -> bool {
    job(tool, args).is_some()
}

fn new(annotation_values: AnnotationValues) -> Version {
    Version {
        keep_constants: false,
        annotations: AnnotationFix::Counted,
        mark_records: true,
        habits: Habits {
            keep_inner: true,
            annotation_values,
        },
    }
}

/// Reads the step's settings; `None` for any that is not known here.
fn job(tool: &str, args: &[String]) -> Option<Job> {
    let old = |keep_constants| Version {
        keep_constants,
        annotations: AnnotationFix::Every,
        mark_records: false,
        habits: Habits::default(),
    };
    let version = match super::tools::like(tool)?.as_str() {
        "renamer-0.1.17" => old(true),
        "renamer-0.1.25" => old(false),
        "renamer-1.0" => new(AnnotationValues::Kept),
        "renamer-2.0.11" => new(AnnotationValues::OutsidePackages),
        _ => return None,
    };
    let mut files = [None, None, None];
    let mut flags = HashSet::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let file = match arg.as_str() {
            "--input" => &mut files[0],
            "--names" => &mut files[1],
            "--output" => &mut files[2],
            "--ann-fix" | "--ids-fix" | "--src-fix" | "--record-fix" | "--strip-sigs"
            | "--reverse"
                if flags.insert(arg.as_str()) =>
            {
                continue;
            }
            _ => return None,
        };
        if file.replace(PathBuf::from(rest.next()?)).is_some() {
            return None;
        }
    }
    let [game, names, output] = files;
    Some(Job {
        game: game?,
        names: names?,
        output: output?,
        reverse: flags.contains("--reverse"),
        way: Way {
            version,
            annotations: flags.contains("--ann-fix"),
            records: flags.contains("--record-fix"),
            variables: flags.contains("--ids-fix"),
            source: flags.contains("--src-fix"),
            unsigned: flags.contains("--strip-sigs"),
            every_folder: true,
            new_manifest: false,
        },
    })
}

/// The game with its new names, or `None` when cancelled.
fn build(job: &Job, cancel: &CancelToken) -> Made<Option<Vec<u8>>> {
    let mapping = Mapping::open(&job.names, job.reverse)?;
    let file = std::fs::File::open(&job.game).map_err(|_| GAME)?;
    let mut game = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| GAME)?;
    let made = rename(
        &mut game,
        mapping,
        &job.way,
        &mut |_, data| Ok(Some(data)),
        cancel,
    )?;
    made.map(|(jar, _)| jar.finish()).transpose()
}

/// The jar so far, and the folders in it.
type Renamed = (Jar, HashSet<String>);

/// What happens to a file once it is renamed: `None` takes it out.
type Then<'c> = dyn FnMut(&str, Vec<u8>) -> Made<Option<Vec<u8>>> + 'c;

/// Writes the game with its new names. `change` is given every file with its new name and
/// says what is written: other bytes, or nothing. `None` when cancelled.
pub(super) fn rename<R: std::io::Read + std::io::Seek>(
    game: &mut zip::ZipArchive<R>,
    mapping: Mapping,
    way: &Way,
    change: &mut Then<'_>,
    cancel: &CancelToken,
) -> Made<Option<Renamed>> {
    let mut entries = Vec::new();
    for index in jar::order(game, true).ok_or(GAME)? {
        let entry = game.by_index(index).map_err(|_| GAME)?;
        let name = entry.name().map_err(|_| GAME)?.into_owned();
        if name.ends_with('/') || name == PARAMETERS || (way.unsigned && jar::is_signature(&name)) {
            continue;
        }
        let is_class = name.ends_with(".class");
        // A class for one version of Java only: no game has them.
        if !jar::sound_name(&name) || (is_class && name.starts_with("META-INF/")) {
            return Err(GAME);
        }
        entries.push((name, index, DosTime::of(&entry)?));
    }
    let classes = entries
        .iter()
        .filter(|(name, _, _)| name.ends_with(".class"));
    let classes = classes.map(|(_, index, _)| {
        if cancel.is_cancelled() {
            return None;
        }
        let mut entry = game.by_index(*index).ok()?;
        jar::read(&mut entry).map(Cow::Owned)
    });
    let names = Names::new(mapping, classes, way.version.habits);
    if cancel.is_cancelled() {
        return Ok(None);
    }
    let names = names.ok_or(CLASS)?;

    let mut ordered = Vec::with_capacity(entries.len());
    let mut seen = HashSet::new();
    for (name, index, time) in entries {
        let new = match name.strip_suffix(".class") {
            Some(class) => {
                let new = names.type_name(class.as_bytes()).into_owned();
                String::from_utf8(new).map_err(|_| NAMES)? + ".class"
            }
            None => name,
        };
        if !jar::sound_name(&new) {
            return Err(NAMES);
        }
        if !seen.insert(new.clone()) {
            return Err(TWICE);
        }
        ordered.push((new != MANIFEST, new, index, time));
    }
    ordered.sort();

    let passes = passes(way, &names);
    let mut out = Jar::new(false);
    let mut folders = HashSet::new();
    let mut parameters = Vec::new();
    // The list of parameters has its place among the names, but is known only at the end,
    // so what comes after it is kept until then.
    let after = ordered.partition_point(|(last, name, _, _)| !last || name.as_str() < PARAMETERS);
    let mut kept = Vec::new();
    let mut kept_bytes = 0;
    for (at, (_, name, index, mut time)) in ordered.into_iter().enumerate() {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        let mut entry = game.by_index(index).map_err(|_| GAME)?;
        let mut data = jar::read(&mut entry).ok_or(GAME)?;
        if name.ends_with(".class") {
            for work in &passes {
                match rewrite(&data, work, &mut parameters).ok_or(CLASS)? {
                    Written::Same => {}
                    Written::Class(class) => data = class,
                }
            }
        } else if way.unsigned && name == MANIFEST {
            if way.new_manifest && names_a_renamed_class(&data, &names) {
                time = DosTime::FOLDER;
            }
            data = jar::without_signatures(data).ok_or(GAME)?;
        }
        let Some(data) = change(&name, data)? else {
            continue;
        };
        if at < after {
            if way.every_folder {
                out.add_folders(&name, &mut folders)?;
            } else {
                out.add_folder(&name, &mut folders)?;
            }
            out.add(&name, &data, time)?;
        } else {
            let packed = out.packed(&data);
            kept_bytes += packed.bytes.len() + name.len();
            out.room(kept.len() + 1, kept_bytes)?;
            kept.push((name, packed, time));
        }
    }
    if !parameters.is_empty() {
        parameters.sort_unstable();
        parameters.dedup();
        let list = parameters.join("\n");
        out.add(PARAMETERS, list.as_bytes(), DosTime::FOLDER)?;
    }
    for (name, packed, time) in kept {
        if way.every_folder {
            out.add_folders(&name, &mut folders)?;
        } else {
            out.add_folder(&name, &mut folders)?;
        }
        out.add_packed(&name, &packed, time)?;
    }
    Ok(Some((out, folders)))
}

/// Whether a signed jar's manifest lists a class by a name it no longer has. The tool asks
/// with dots, so it finds only classes without a package.
fn names_a_renamed_class(manifest: &[u8], names: &Names) -> bool {
    manifest.split(|b| *b == b'\n').any(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let class = line
            .strip_prefix(b"Name: ")
            .and_then(|name| name.strip_suffix(b".class"));
        class.is_some_and(|c| !c.contains(&b'/') && *names.type_name(c) != *c)
    })
}

fn passes<'n>(way: &Way, names: &'n Names) -> Vec<Work<'n>> {
    let later = |change| Work {
        keep_constants: true,
        change,
    };
    let mut passes = vec![Work {
        keep_constants: way.version.keep_constants,
        change: Change::Names(names),
    }];
    if way.annotations {
        passes.push(later(Change::Annotations(way.version.annotations)));
    }
    if way.records {
        let mark = way.version.mark_records;
        passes.push(later(Change::Records { mark }));
    }
    if way.variables {
        passes.push(later(Change::Variables));
    }
    if way.source {
        passes.push(later(Change::Source));
    }
    passes
}

#[cfg(test)]
#[path = "renamer_tests.rs"]
mod tests;
