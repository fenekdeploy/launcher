//! [Copy] and [To a friend] after the game's "Saved screenshot" line
//! ("Screenshot to a friend", stage 4). When one is clicked the launcher mod writes
//! `shot.json` (`{"seq", "act", "file", "at"}`) to the run's `share/` folder,
//! the one of "Invite friends"; the launcher copies that screenshot or
//! opens the friends window for it, and answers `{"seq", "ok"}` in
//! `shot-done.json`, which the game turns into a grey line. The contract is the
//! mod's (`mod/README.md`, «Screenshot words»).
//!
//! The same file carries "Invite friends" from the game's own menus: act
//! `invite`, about no file. The launcher comes to the front on Worlds with the
//! window that picks a friend; the world opens only once the player sends an invite there.
//!
//! Only a file name comes from the game. It is taken only in the mod's own
//! narrow form and looked up only in the screenshots of the installation that
//! runs, as a regular file, never through a link. "To a friend" never sends anything
//! by itself: it opens the window where the player picks a friend. A request
//! counts once, only above the last one, and a few a second at most.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter as _, Manager as _, Runtime};

use crate::error::{LauncherError, LauncherResult};
use crate::state::AppState;
use crate::state::dto::{RunKind, RunState};
use crate::stats::ShotFrom;
use crate::storage::paths::InstanceId;

/// Written by the mod.
pub const ASK: &str = "shot.json";
/// Written by the launcher.
pub const DONE: &str = "shot-done.json";
/// Told to the interface when a shot waits for the friends window.
pub const READY_EVENT: &str = "gallery://to-friend";
/// Told to the interface when the game's menu asked for "Invite friends".
pub const INVITE_EVENT: &str = "worlds://invite";
/// An interface that was not there takes the request this late at most.
const INVITE_WAITS: Duration = Duration::from_secs(60);
const MAX_BYTES: u64 = 4096;
/// The game waits this long for the answer; an older request is left alone.
const WAIT_MS: i64 = 30_000;
/// Requests taken within `WINDOW`, at most: a few a minute, so a game cannot try a
/// folder swap against the check over and over.
const MAX_PER_WINDOW: usize = 5;
const WINDOW: Duration = Duration::from_secs(60);
/// How often the folder is looked at while a game runs.
const POLL: Duration = Duration::from_millis(500);
/// A shot opened for a friend from the game counts as sent from the game when
/// it goes within this time.
const SENT_WITHIN: Duration = Duration::from_secs(15 * 60);

/// What the player clicked, with the screenshot it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Copy(String),
    Friend(String),
    /// "Invite friends" in the game's own menus.
    Invite,
}

/// A request from the game, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub seq: u64,
    pub act: Act,
    /// When the game wrote it, in milliseconds since 1970.
    pub at: i64,
}

/// The names the game gives a shot, as the mod takes them:
/// `[0-9A-Za-z][0-9A-Za-z_.-]{0,95}\.png`, so at most 100 characters, no
/// separator and nothing that starts with a dot.
pub fn valid_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".png") else {
        return false;
    };
    let mut bytes = stem.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && stem.len() <= 96
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        && super::valid_file_name(name)
}

#[derive(Deserialize)]
struct RawAsk {
    seq: u64,
    act: String,
    #[serde(default)]
    file: Option<String>,
    at: i64,
}

/// A request from its bytes; `None` for anything the contract does not allow.
pub fn parse_ask(bytes: &[u8]) -> Option<Ask> {
    // An object only: serde would take the four fields as an array too.
    if bytes.len() as u64 > MAX_BYTES || bytes.trim_ascii_start().first() != Some(&b'{') {
        return None;
    }
    let raw: RawAsk = serde_json::from_slice(bytes).ok()?;
    let act = match (raw.act.as_str(), raw.file) {
        ("copy", Some(file)) if valid_name(&file) => Act::Copy(file),
        ("friend", Some(file)) if valid_name(&file) => Act::Friend(file),
        ("invite", None) => Act::Invite,
        _ => return None,
    };
    if raw.seq == 0 || raw.at <= 0 {
        return None;
    }
    Some(Ask {
        seq: raw.seq,
        act,
        at: raw.at,
    })
}

#[derive(Deserialize)]
struct RawDone {
    seq: u64,
}

#[derive(Serialize)]
struct Answer {
    seq: u64,
    ok: bool,
}

/// A small plain file in the share folder, whole: never through a link, never waiting
/// on a pipe.
fn read_small(share: &Path, name: &str) -> Option<Vec<u8>> {
    crate::storage::plain::read_bytes(share, Path::new(name), MAX_BYTES)
        .ok()
        .flatten()
}

/// The game's request in a share folder, if there is a good one.
pub fn read_ask(share: &Path) -> Option<Ask> {
    parse_ask(&read_small(share, ASK)?)
}

/// The `seq` the launcher answered last in this folder; 0 when none.
pub fn last_answered(share: &Path) -> u64 {
    read_small(share, DONE)
        .and_then(|bytes| serde_json::from_slice::<RawDone>(&bytes).ok())
        .map_or(0, |done| done.seq)
}

/// Writes the answer whole: to a temporary file made anew, then renamed over
/// `shot-done.json`, both inside the shared folder as opened, so a link the game
/// swaps in for the folder or the file is never followed.
pub fn write_done(share: &Path, seq: u64, ok: bool) -> LauncherResult<()> {
    match std::fs::symlink_metadata(share) {
        Ok(meta) if meta.is_dir() => {}
        _ => {
            return Err(LauncherError::invalid_input(
                "The folder the launcher shares with the game is gone.",
            ));
        }
    }
    let bytes = serde_json::to_vec(&Answer { seq, ok })
        .map_err(|_| LauncherError::internal("Couldn’t send the reply to the game."))?;
    crate::storage::plain::replace(share, DONE, &bytes, false)
        .map_err(|e| LauncherError::from_io(&e, "Answering the game"))
}

/// What becomes of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Seen already, the game stopped waiting for it, or refused too often: no answer.
    Leave,
    /// Too many at once: answered with `"ok": false`.
    Refuse,
    Take,
}

/// The requests of one game run: each `seq` once, only rising, a few a minute.
#[derive(Debug, Default)]
pub struct Gate {
    run: Option<String>,
    last: u64,
    taken: VecDeque<Instant>,
    /// Refusals are answered a few a minute too, so a game cannot have the launcher
    /// write into its folder every poll.
    refused: VecDeque<Instant>,
}

impl Gate {
    /// Whether it follows `run` already.
    pub fn follows(&self, run: &str) -> bool {
        self.run.as_deref() == Some(run)
    }

    /// Starts on a run whose last answered `seq` is `last`.
    pub fn start(&mut self, run: &str, last: u64) {
        self.run = Some(run.to_owned());
        self.last = last;
        self.taken.clear();
        self.refused.clear();
    }

    pub fn judge(&mut self, ask: &Ask, now_ms: i64, now: Instant) -> Verdict {
        if ask.seq <= self.last {
            return Verdict::Leave;
        }
        self.last = ask.seq;
        if !(now_ms - WAIT_MS..=now_ms + WAIT_MS).contains(&ask.at) {
            return Verdict::Leave;
        }
        for times in [&mut self.taken, &mut self.refused] {
            while times
                .front()
                .is_some_and(|at| now.duration_since(*at) >= WINDOW)
            {
                times.pop_front();
            }
        }
        if self.taken.len() >= MAX_PER_WINDOW {
            if self.refused.len() >= MAX_PER_WINDOW {
                return Verdict::Leave;
            }
            self.refused.push_back(now);
            return Verdict::Refuse;
        }
        self.taken.push_back(now);
        Verdict::Take
    }
}

/// A screenshot the game asked to send to a friend, for the friends window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForFriend {
    pub instance_id: InstanceId,
    pub file: String,
}

/// The shot waiting for the friends window, and the one opened last for a friend.
#[derive(Default)]
pub struct GameShots {
    waiting: Mutex<Option<ForFriend>>,
    opened: Mutex<Option<(ForFriend, Instant)>>,
    invite: Mutex<Option<Instant>>,
}

impl GameShots {
    fn offer(&self, shot: ForFriend, now: Instant) {
        *self.opened.lock().unwrap_or_else(PoisonError::into_inner) = Some((shot.clone(), now));
        *self.waiting.lock().unwrap_or_else(PoisonError::into_inner) = Some(shot);
    }

    /// The waiting shot, once.
    pub fn take(&self) -> Option<ForFriend> {
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn ask_invite(&self, now: Instant) {
        *self.invite.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
    }

    /// Whether the game's menu asked for "Invite friends" just now, once.
    pub fn take_invite(&self, now: Instant) -> bool {
        self.invite
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .is_some_and(|at| now.duration_since(at) < INVITE_WAITS)
    }

    /// Where a screenshot sent now came from: the game when the game asked for
    /// that one lately, the gallery otherwise. Counts once.
    pub fn sent_from(&self, instance_id: InstanceId, file: &str, now: Instant) -> ShotFrom {
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        let from_game = opened.as_ref().is_some_and(|(shot, at)| {
            shot.instance_id == instance_id
                && shot.file == file
                && now.duration_since(*at) < SENT_WITHIN
        });
        if from_game {
            *opened = None;
            ShotFrom::Game
        } else {
            ShotFrom::Gallery
        }
    }
}

/// The game that runs now and its share folder, if it has one.
fn look(state: &AppState) -> Option<(String, InstanceId, PathBuf)> {
    let run = state.current_run()?;
    if run.kind != RunKind::Game || run.state != RunState::Running {
        return None;
    }
    let instance = run.instance_id?;
    let run_uuid = uuid::Uuid::parse_str(&run.run_id).ok()?;
    let root = state.data_root()?;
    let share = crate::worlds::solo::channel::folder_of(&root.run_dir(instance, run_uuid))?;
    Some((run.run_id, instance, share))
}

/// Carries out a request taken; whether it went.
async fn carry_out<R: Runtime>(app: &AppHandle<R>, instance: InstanceId, ask: Ask) -> bool {
    match ask.act {
        Act::Copy(file) => {
            let handle = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let state = handle.state::<AppState>();
                super::copy_from(&state, instance, &file, ShotFrom::Game).is_ok()
            })
            .await
            .unwrap_or(false)
        }
        Act::Friend(file) => {
            let handle = app.clone();
            let name = file.clone();
            let found = tauri::async_runtime::spawn_blocking(move || {
                super::shot(&handle.state::<AppState>(), instance, &name).is_ok()
            })
            .await
            .unwrap_or(false);
            // Only the window opens: the player picks the friend, and sends, there.
            found
                && show(app, READY_EVENT, |shots| {
                    shots.offer(
                        ForFriend {
                            instance_id: instance,
                            file,
                        },
                        Instant::now(),
                    );
                })
        }
        // Only the window opens here too: the world opens with the invite sent from it.
        Act::Invite => show(app, INVITE_EVENT, |shots| shots.ask_invite(Instant::now())),
    }
}

/// Keeps what the game asked for, brings the launcher to the front and tells the interface.
fn show<R: Runtime>(app: &AppHandle<R>, event: &str, keep: impl FnOnce(&GameShots)) -> bool {
    let Some(shots) = app.try_state::<GameShots>() else {
        return false;
    };
    keep(&shots);
    if let Some(lifecycle) = app.try_state::<crate::lifecycle::LifecycleController>() {
        lifecycle.show_main_window(app);
    }
    let _ = app.emit(event, ());
    true
}

/// Follows the game's requests while the launcher runs.
pub async fn watch<R: Runtime>(app: AppHandle<R>) {
    let mut every = tokio::time::interval(POLL);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut gate = Gate::default();
    loop {
        every.tick().await;
        let Some((run, instance, share)) = look(&app.state::<AppState>()) else {
            continue;
        };
        let fresh = !gate.follows(&run);
        let folder = share.clone();
        let Ok((ask, last)) = tauri::async_runtime::spawn_blocking(move || {
            let last = fresh.then(|| last_answered(&folder));
            (read_ask(&folder), last)
        })
        .await
        else {
            continue;
        };
        if let Some(last) = last {
            gate.start(&run, last);
        }
        let Some(ask) = ask else {
            continue;
        };
        let seq = ask.seq;
        let ok = match gate.judge(&ask, chrono::Utc::now().timestamp_millis(), Instant::now()) {
            Verdict::Leave => continue,
            Verdict::Refuse => false,
            Verdict::Take => carry_out(&app, instance, ask).await,
        };
        let _ = tauri::async_runtime::spawn_blocking(move || write_done(&share, seq, ok)).await;
    }
}

#[cfg(test)]
#[path = "game_tests.rs"]
mod tests;
