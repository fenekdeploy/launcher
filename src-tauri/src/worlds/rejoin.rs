//! "The world is restarting" and "Connection to the world lost":
//! while a room's world server restarts after a crash or a freeze, or the way to
//! it is broken, the launcher mod in each game of that room waits on a screen of
//! its own instead of "Connection lost", and joins again once the world is open.
//!
//! The launcher tells it through [`FILE`] in the run's folder it shares with
//! the mod (`-Dfenekskins.share`, made private before the game starts): the
//! loopback address to join and the room's state, one per line. The mod joins
//! only that address and only when the file says `open`; nothing a server says
//! makes it join anything.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use super::app::Worlds;
use crate::sync::lock;

/// The file in the shared folder.
pub const FILE: &str = "rejoin.txt";
/// What the mod writes beside it once it joined again by itself.
pub const REJOINED: &str = "rejoined";
/// How often the room's state is looked at while a game of a room runs.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Games of rooms followed at once at most.
const MOST_RUNS: usize = 4;

/// The room's state as the mod reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The connection to the world broke, and the launcher opens it again.
    Away,
    Restarting,
    Open,
    Closed,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            Self::Away => "away",
            Self::Restarting => "restarting",
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

struct Run {
    share: PathBuf,
    room: String,
    /// The port the game joined first: a guest's tunnel, which stays.
    port: u16,
    written: Option<String>,
}

static RUNS: Mutex<Vec<Run>> = Mutex::new(Vec::new());

/// Held across each write of a game's file; true once the launcher closes, after which only
/// "closed" is written, so a late write can't leave a world marked open.
static CLOSING: Mutex<bool> = Mutex::new(false);

/// A game of `room` starts with `share` as its shared folder, joining
/// 127.0.0.1:`port`.
pub fn register(share: &Path, room: &str, port: u16) {
    let mut runs = lock(&RUNS);
    runs.retain(|r| r.share != share && plain_folder(&r.share));
    if runs.len() >= MOST_RUNS {
        runs.remove(0);
    }
    runs.push(Run {
        share: share.to_owned(),
        room: room.to_owned(),
        port,
        written: None,
    });
}

/// The file's text: the address to join, then the state.
pub fn text(port: Option<u16>, state: State) -> String {
    match port {
        Some(port) if port > 0 => format!("127.0.0.1:{port}\n{}\n", state.word()),
        _ => format!("\n{}\n", state.word()),
    }
}

/// Whether `share` is a folder itself, not a link or junction the game put in
/// its place: what is written or taken goes only into it.
fn plain_folder(share: &Path) -> bool {
    std::fs::symlink_metadata(share).is_ok_and(|meta| meta.is_dir())
}

/// Writes `text` into `share` whole: a new temporary file renamed over the
/// last inside the folder as it was opened, so a link the game left at the
/// folder or the file is replaced or refused, never followed.
fn write(share: &Path, text: &str) -> bool {
    crate::storage::plain::replace(share, FILE, text.as_bytes(), true).is_ok()
}

/// Whether the mod said it joined again by itself; the word, a plain file in
/// the folder, is taken: deleted in the folder as opened, never through a link the
/// game swaps in for the folder meanwhile.
fn rejoined(share: &Path) -> bool {
    crate::storage::plain::remove(share, Path::new(REJOINED)).unwrap_or(false)
}

/// Keeps each running game of a room told of its world's state.
pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            // Each game by its own folder: two games of one room each keep their own port.
            let games: Vec<(PathBuf, String, u16)> = {
                let mut runs = lock(&RUNS);
                runs.retain(|r| plain_folder(&r.share));
                runs.iter()
                    .map(|r| (r.share.clone(), r.room.clone(), r.port))
                    .collect()
            };
            if games.is_empty() {
                continue;
            }
            let Some(worlds) = handle.try_state::<Arc<Worlds>>().map(|w| Arc::clone(&w)) else {
                continue;
            };
            for (share, room, port) in games {
                let (port, state) = match worlds.rejoin_look(&room) {
                    Some(Look::Host { port, state }) => (Some(port), state),
                    Some(Look::Guest(state)) => (Some(port), state),
                    None => (None, State::Closed),
                };
                let text = text(port, state);
                let written = lock(&RUNS)
                    .iter()
                    .find(|r| r.share == share)
                    .and_then(|r| r.written.clone());
                // The files away from the shared list and the async threads: on Windows a
                // write waits a moment while the game or an antivirus holds the file.
                let fresh = (written.as_deref() != Some(text.as_str())).then(|| text.clone());
                let at = share.clone();
                let Ok((wrote, came_back)) = tauri::async_runtime::spawn_blocking(move || {
                    let wrote = fresh.filter(|text| {
                        let closing = lock(&CLOSING);
                        !*closing && write(&at, text)
                    });
                    (wrote, rejoined(&at))
                })
                .await
                else {
                    continue;
                };
                if let Some(wrote) = wrote {
                    for run in lock(&RUNS).iter_mut().filter(|r| r.share == share) {
                        run.written = Some(wrote.clone());
                    }
                }
                if came_back {
                    crate::stats::duty(
                        &handle.state::<crate::state::AppState>(),
                        crate::stats::Duty::Rejoined,
                    );
                }
            }
        }
    });
}

/// The launcher closes: every game still waiting is told its world closed, so it
/// does not go on joining a door nobody keeps.
pub fn close_all() {
    let closed = text(None, State::Closed);
    let mut closing = lock(&CLOSING);
    *closing = true;
    for run in lock(&RUNS).iter_mut() {
        if plain_folder(&run.share) && write(&run.share, &closed) {
            run.written = Some(closed.clone());
        }
    }
}

/// What this computer knows of a room a game of it plays in.
pub enum Look {
    /// It hosts the room: the port of its door to the server (0 while it restarts).
    Host { port: u16, state: State },
    /// It is a guest: the room and the tunnel to its host.
    Guest(State),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_names_a_loopback_address_and_a_state_only() {
        assert_eq!(
            text(Some(41234), State::Restarting),
            "127.0.0.1:41234\nrestarting\n"
        );
        assert_eq!(text(Some(0), State::Restarting), "\nrestarting\n");
        assert_eq!(text(None, State::Closed), "\nclosed\n");
        assert_eq!(text(Some(80), State::Open), "127.0.0.1:80\nopen\n");
    }

    #[test]
    fn closing_the_launcher_tells_every_game_closed() {
        let dir = tempfile::tempdir().unwrap();
        register(dir.path(), "room-close-all", 41000);
        assert!(write(dir.path(), "127.0.0.1:41000\nopen\n"));
        close_all();
        assert_eq!(
            std::fs::read_to_string(dir.path().join(FILE)).unwrap(),
            "\nclosed\n"
        );
        lock(&RUNS).retain(|r| r.share != dir.path());
    }

    #[test]
    fn the_file_is_written_whole_and_the_mods_word_is_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write(dir.path(), "127.0.0.1:1\nopen\n"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join(FILE)).unwrap(),
            "127.0.0.1:1\nopen\n"
        );
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "no temporary file left"
        );
        assert!(!rejoined(dir.path()));
        std::fs::write(dir.path().join(REJOINED), "").unwrap();
        assert!(rejoined(dir.path()));
        assert!(!rejoined(dir.path()));
        assert!(!write(&dir.path().join("gone"), "x"));
    }

    /// A game in the sandbox owns its run's folder and may put links there
    /// nothing outside the shared folder is written or taken.
    #[cfg(unix)]
    #[test]
    fn links_the_game_left_are_never_followed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("victim"), "keep").unwrap();
        std::fs::write(outside.join(REJOINED), "").unwrap();

        // Links at the file's name and at the mod's word, in a real folder.
        let share = dir.path().join("share");
        std::fs::create_dir(&share).unwrap();
        symlink(outside.join("victim"), share.join(FILE)).unwrap();
        symlink(outside.join("victim"), share.join(format!("{FILE}.part"))).unwrap();
        symlink(outside.join(REJOINED), share.join(REJOINED)).unwrap();
        assert!(write(&share, "127.0.0.1:1\nopen\n"));
        assert_eq!(
            std::fs::read_to_string(outside.join("victim")).unwrap(),
            "keep"
        );
        assert!(
            !std::fs::symlink_metadata(share.join(FILE))
                .unwrap()
                .is_symlink()
        );
        assert!(!rejoined(&share));
        assert!(outside.join(REJOINED).exists());

        // The folder itself a link to another folder.
        let linked = dir.path().join("linked");
        symlink(&outside, &linked).unwrap();
        assert!(!write(&linked, "127.0.0.1:1\nopen\n"));
        assert!(!rejoined(&linked));
        assert!(outside.join(REJOINED).exists());
        assert!(!outside.join(FILE).exists());
        assert_eq!(
            std::fs::read_to_string(outside.join("victim")).unwrap(),
            "keep"
        );
    }

    /// The game swapping its shared folder for a link while the word is looked for
    /// never gets a file of that name taken from where the link leads.
    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_meanwhile_loses_nothing_outside() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join(REJOINED), "").unwrap();
        let share = dir.path().join("share");
        let real = dir.path().join("real");
        std::fs::create_dir(&share).unwrap();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let swapper = {
            let (stop, share, real, outside) =
                (stop.clone(), share.clone(), real.clone(), outside.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let _ = std::fs::rename(&share, &real);
                    let _ = std::os::unix::fs::symlink(&outside, &share);
                    let _ = std::fs::remove_file(&share);
                    let _ = std::fs::rename(&real, &share);
                }
            })
        };
        for _ in 0..20_000 {
            let _ = std::fs::write(real.join(REJOINED), "");
            rejoined(&share);
        }
        stop.store(true, Ordering::Relaxed);
        swapper.join().unwrap();
        assert!(outside.join(REJOINED).exists());
    }
}
