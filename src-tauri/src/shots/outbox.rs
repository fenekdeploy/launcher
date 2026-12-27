//! The shots this launcher sent and keeps for its friends to fetch: one
//! rebuilt PNG per SHA-256 and a note of when it went and to whom, kept seven
//! days or until everyone it went to has it. While any shot waits, the
//! launcher serves them with one tunnel key of its own, kept beside them; the
//! key goes with the last shot, and the next shot gets a new one, so keys do
//! not tie one week's shots to another's.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use iroh::SecretKey;
use serde::{Deserialize, Serialize};

use super::{KEEP_SECONDS, MAX_BYTES, hash_of};
use crate::sync::lock;

/// Held while the outbox's files change: a shot is two files, and the sweep on
/// another thread would take a picture whose note is still being written.
static CHANGING: Mutex<()> = Mutex::new(());

/// Shots kept at once; the oldest goes first when there are more.
pub const MAX_KEPT: usize = 200;
/// Messages one shot may be in (the same picture sent to several chats).
const MAX_MESSAGES: usize = 32;
/// People one message of a shot may wait for: a group's members.
const MAX_WAITING: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Unix time it was first sent.
    pub sent: i64,
    pub messages: Vec<Sent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    pub id: i64,
    /// The accounts that have not fetched it yet.
    pub waiting: Vec<String>,
}

pub struct Outbox {
    dir: PathBuf,
}

impl Outbox {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn picture(&self, sha256: &str) -> PathBuf {
        self.dir.join(format!("{sha256}.png"))
    }

    fn note_path(&self, sha256: &str) -> PathBuf {
        self.dir.join(format!("{sha256}.json"))
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join("key")
    }

    /// The hashes kept, each with its note; files of any other name are
    /// left alone.
    pub fn notes(&self) -> Vec<(String, Note)> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let sha = name.strip_suffix(".json")?;
                hash_of(sha)?;
                let bytes = fs::read(entry.path())
                    .ok()
                    .filter(|b| b.len() <= 64 * 1024)?;
                let note: Note = serde_json::from_slice(&bytes).ok()?;
                Some((sha.to_owned(), note))
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.notes().is_empty()
    }

    /// The key the shots are served with: the one kept, or a new one.
    pub fn key(&self) -> std::io::Result<SecretKey> {
        let _changing = lock(&CHANGING);
        if let Ok(bytes) = fs::read(self.key_path())
            && let Ok(bytes) = <[u8; 32]>::try_from(bytes.as_slice())
        {
            return Ok(SecretKey::from_bytes(&bytes));
        }
        fs::create_dir_all(&self.dir)?;
        let key = SecretKey::generate();
        crate::storage::atomic::write_private(&self.key_path(), &key.to_bytes())?;
        Ok(key)
    }

    /// Keeps a shot before its message goes out; a picture kept already is
    /// kept seven days more, for the new message.
    pub fn keep(&self, sha256: &str, png: &[u8], now: i64) -> std::io::Result<()> {
        if hash_of(sha256).is_none() || png.len() as u64 > MAX_BYTES {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let _changing = lock(&CHANGING);
        fs::create_dir_all(&self.dir)?;
        crate::storage::atomic::write_private(&self.picture(sha256), png)?;
        let messages = self.note(sha256).map_or_else(Vec::new, |n| n.messages);
        self.write_note(
            sha256,
            &Note {
                sent: now,
                messages,
            },
        )?;
        self.sweep(now);
        Ok(())
    }

    fn write_note(&self, sha256: &str, note: &Note) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(note).map_err(|_| std::io::ErrorKind::InvalidData)?;
        crate::storage::atomic::write_private(&self.note_path(sha256), &bytes)
    }

    fn note(&self, sha256: &str) -> Option<Note> {
        let bytes = fs::read(self.note_path(sha256)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// The shot's message went out, to these accounts.
    pub fn sent(&self, sha256: &str, message: i64, waiting: Vec<String>) -> std::io::Result<()> {
        let _changing = lock(&CHANGING);
        let mut note = self.note(sha256).ok_or(std::io::ErrorKind::NotFound)?;
        note.messages.retain(|m| m.id != message);
        if note.messages.len() >= MAX_MESSAGES {
            note.messages.remove(0);
        }
        let mut waiting = waiting;
        waiting.truncate(MAX_WAITING);
        note.messages.push(Sent {
            id: message,
            waiting,
        });
        self.write_note(sha256, &note)
    }

    /// The shot's message did not go out: a shot in no message goes.
    pub fn unsent(&self, sha256: &str) {
        let _changing = lock(&CHANGING);
        if self.note(sha256).is_some_and(|n| n.messages.is_empty()) {
            self.forget(sha256);
        }
    }

    /// The bytes of a shot kept.
    pub fn get(&self, sha256: &str) -> Option<Vec<u8>> {
        hash_of(sha256)?;
        self.note(sha256)?;
        let bytes = fs::read(self.picture(sha256)).ok()?;
        (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
    }

    /// Someone fetched the shot of a message: a shot everyone has goes.
    pub fn got(&self, message: i64, account: &str) {
        let _changing = lock(&CHANGING);
        for (sha, mut note) in self.notes() {
            let Some(sent) = note.messages.iter_mut().find(|m| m.id == message) else {
                continue;
            };
            sent.waiting.retain(|a| a != account);
            if note.messages.iter().all(|m| m.waiting.is_empty()) {
                self.forget(&sha);
            } else {
                let _ = self.write_note(&sha, &note);
            }
        }
    }

    fn forget(&self, sha256: &str) {
        let _ = fs::remove_file(self.picture(sha256));
        let _ = fs::remove_file(self.note_path(sha256));
    }

    /// Lets go of shots older than seven days and of the oldest past
    /// [`MAX_KEPT`]; the key goes with the last one.
    pub fn prune(&self, now: i64) {
        let _changing = lock(&CHANGING);
        self.sweep(now);
    }

    /// [`Self::prune`], with [`CHANGING`] held.
    fn sweep(&self, now: i64) {
        let mut notes = self.notes();
        notes.sort_by_key(|(_, note)| std::cmp::Reverse(note.sent));
        for (index, (sha, note)) in notes.iter().enumerate() {
            if index >= MAX_KEPT || note.sent + KEEP_SECONDS <= now || note.sent > now + 86_400 {
                self.forget(sha);
            }
        }
        // Pictures without a note (a crash between the two writes).
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some(sha) = name.strip_suffix(".png")
                    && !self.note_path(sha).exists()
                {
                    let _ = fs::remove_file(entry.path());
                }
                if name.ends_with(".part") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        if self.is_empty() {
            let _ = fs::remove_file(self.key_path());
        }
    }
}
