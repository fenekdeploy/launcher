//! Takes the game's file apart without Java, for Forge and NeoForge before game version
//! 26.1: the game's own classes in one jar, its libraries and pictures in another.
//!
//! Nothing in this step is heavy, but the Java tool writes the jars' headers a byte at a
//! time, about two million writes for one game. A computer does not notice; on a phone
//! the step took one and a half to four minutes, most of the whole installation. The jars
//! are the tool's own, byte for byte, as the next steps and Forge's declared hashes need.

use std::path::{Path, PathBuf};

use super::binpatch::Outcome;
use super::jar::{self, DosTime, GAME, Jar, Made};
use super::names::Mapping;
use crate::download::CancelToken;
use crate::storage::paths::is_within;

#[derive(Debug, PartialEq)]
struct Job {
    game: PathBuf,
    names: PathBuf,
    /// The jar with the classes that the names list.
    slim: PathBuf,
    /// The jar with everything else.
    extra: PathBuf,
    /// The time every file gets.
    time: DosTime,
}

/// Runs the step of `tool` (its Maven coordinate) if it is one of ours.
pub(super) fn run(tool: &str, args: &[String], maven_root: &Path, cancel: &CancelToken) -> Outcome {
    let ours = |job: &Job| {
        job.slim != job.extra
            && [&job.slim, &job.extra].map(|f| is_within(maven_root, f)) == [true; 2]
    };
    let Some(job) = job(tool, args).filter(ours) else {
        return Outcome::NotOurs;
    };
    let made = match split(&job, cancel) {
        Ok(Some([slim, extra])) => {
            jar::put(&job.slim, &slim).and_then(|()| jar::put(&job.extra, &extra))
        }
        Ok(None) => return Outcome::Cancelled,
        Err(reason) => Err(reason),
    };
    match made {
        Ok(()) => Outcome::Done,
        Err(reason) => Outcome::Failed(reason),
    }
}

pub(super) fn knows(tool: &str, args: &[String]) -> bool {
    job(tool, args).is_some()
}

/// Reads the step's settings; `None` for any that is not known here.
fn job(tool: &str, args: &[String]) -> Option<Job> {
    let time = match super::tools::like(tool)?.as_str() {
        "splitter-1.1.0" => DosTime::EPOCH,
        "splitter-1.1.2" => DosTime::FORGE,
        _ => return None,
    };
    let mut files = [None, None, None, None];
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let file = match arg.as_str() {
            "--input" => &mut files[0],
            "--srg" => &mut files[1],
            "--slim" => &mut files[2],
            "--extra" => &mut files[3],
            _ => return None,
        };
        if file.replace(PathBuf::from(rest.next()?)).is_some() {
            return None;
        }
    }
    let [game, names, slim, extra] = files;
    Some(Job {
        game: game?,
        names: names?,
        slim: slim?,
        extra: extra?,
        time,
    })
}

/// The two jars, or `None` when cancelled.
fn split(job: &Job, cancel: &CancelToken) -> Made<Option<[Vec<u8>; 2]>> {
    let names = Mapping::open(&job.names, false)?;
    let file = std::fs::File::open(&job.game).map_err(|_| GAME)?;
    let mut game = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| GAME)?;
    let (mut slim, mut extra) = (Jar::new(false), Jar::new(false));
    for index in jar::order(&mut game, false).ok_or(GAME)? {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        let mut entry = game.by_index(index).map_err(|_| GAME)?;
        let name = entry.name().map_err(|_| GAME)?.into_owned();
        let named = (name.strip_suffix(".class")).is_some_and(|class| names.has_class(class));
        let data = jar::read(&mut entry).ok_or(GAME)?;
        let part = if named { &mut slim } else { &mut extra };
        part.add(&name, &data, job.time)?;
    }
    Ok(Some([slim.finish()?, extra.finish()?]))
}

#[cfg(test)]
#[path = "splitter_tests.rs"]
mod tests;
