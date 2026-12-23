//! The files of one step of an installation, as the console's "Steps" view lists them
//! which are being downloaded, which are tried again and which are in.
//! In memory only and bounded; never written to a log.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;

/// Files kept; the oldest go first.
pub const MAX_FILES: usize = 2_000;
/// The files shown without being asked for all, and those of them still on their way.
const NEWEST: usize = 5;
const COMING: usize = 2;
/// The longest name kept, in characters.
const MAX_NAME: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    Now,
    /// It did not come and is tried again.
    Again,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileNote {
    /// The file's place in the step, from 0: a name can come twice.
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub state: FileState,
}

#[derive(Default)]
struct Inner {
    changes: u64,
    next: u64,
    notes: VecDeque<FileNote>,
}

/// The list, shared by the downloads that write it and the window that reads it.
#[derive(Default)]
pub struct FileLog(Mutex<Inner>);

impl FileLog {
    fn change(&self) -> MutexGuard<'_, Inner> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.changes += 1;
        inner
    }

    /// A file begins to download; the answer names it from now on.
    pub fn begin(&self, name: &str, size: u64) -> u64 {
        let mut inner = self.change();
        if inner.notes.len() >= MAX_FILES {
            inner.notes.pop_front();
        }
        let id = inner.next;
        inner.next += 1;
        inner.notes.push_back(FileNote {
            id,
            name: name.chars().take(MAX_NAME).collect(),
            size,
            state: FileState::Now,
        });
        id
    }

    pub fn set(&self, id: u64, state: FileState) {
        let mut inner = self.change();
        // The files being downloaded are near the end.
        if let Some(note) = inner.notes.iter_mut().rev().find(|n| n.id == id) {
            note.state = state;
        }
    }

    /// A file whose download was stopped: it neither came nor failed.
    pub fn forget(&self, id: u64) {
        self.change().notes.retain(|n| n.id != id);
    }

    /// The step is over: nothing downloads any more.
    pub fn close(&self) {
        self.change()
            .notes
            .retain(|n| matches!(n.state, FileState::Done | FileState::Failed));
    }

    pub fn clear(&self) {
        self.change().notes = VecDeque::new();
    }

    /// Grows with each change.
    pub fn changes(&self) -> u64 {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .changes
    }

    /// All files, those not in yet first, then the newest.
    pub fn all(&self) -> Vec<FileNote> {
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let newest = || inner.notes.iter().rev();
        newest()
            .filter(|n| n.state != FileState::Done)
            .chain(newest().filter(|n| n.state == FileState::Done))
            .cloned()
            .collect()
    }

    /// [`NEWEST`] of the files, and how many the list holds: what went wrong first, then
    /// [`COMING`] of those on their way, then what came last. Many small files download at
    /// once, and what came tells more than what is about to.
    pub fn newest(&self) -> (Vec<FileNote>, usize) {
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let of = |state| inner.notes.iter().rev().filter(move |n| n.state == state);
        let done = of(FileState::Done).count().min(NEWEST);
        let coming = COMING.max(NEWEST - done);
        let files = of(FileState::Failed)
            .chain(of(FileState::Again).take(COMING))
            .chain(of(FileState::Now).take(coming))
            .chain(of(FileState::Done))
            .take(NEWEST)
            .cloned()
            .collect();
        (files, inner.notes.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(files: &[FileNote]) -> Vec<&str> {
        files.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn trouble_comes_first_and_the_newest_done_after_those_on_their_way() {
        let log = FileLog::default();
        let ids: Vec<u64> = ["a", "b", "c", "d", "e", "f"]
            .iter()
            .map(|name| log.begin(name, 1))
            .collect();
        // Nothing came yet: the room is for those on their way.
        assert_eq!(names(&log.newest().0), ["f", "e", "d", "c", "b"]);
        log.set(ids[0], FileState::Again);
        log.set(ids[1], FileState::Done);
        log.set(ids[2], FileState::Done);
        assert_eq!(names(&log.newest().0), ["a", "f", "e", "d", "c"]);
        log.set(ids[3], FileState::Done);
        log.set(ids[4], FileState::Failed);
        assert_eq!(names(&log.newest().0), ["e", "a", "f", "d", "c"]);
        assert_eq!(names(&log.all()), ["f", "e", "a", "d", "c", "b"]);
        assert_eq!(log.newest().1, 6);
        log.close();
        assert_eq!(names(&log.all()), ["e", "d", "c", "b"]);
    }

    #[test]
    fn the_list_is_bounded() {
        let log = FileLog::default();
        let first = log.begin("first", 1);
        for i in 0..MAX_FILES {
            log.begin(&format!("{i}"), 0);
        }
        assert_eq!(log.newest().1, MAX_FILES);
        // The one pushed out is changed no more, and nothing else is.
        log.set(first, FileState::Failed);
        assert!(log.all().iter().all(|f| f.state == FileState::Now));
    }

    #[test]
    fn a_long_name_is_cut_on_a_character() {
        let log = FileLog::default();
        log.begin(&"é".repeat(500), 1);
        assert_eq!(log.all()[0].name.chars().count(), MAX_NAME);
    }
}
