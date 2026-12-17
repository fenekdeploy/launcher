//! The removal behind the uninstaller's window (stage 4): counting the data
//! folder, watching for a running game, and the removal itself, each on its own
//! thread; the window reads them on its timer.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::reason::{self, Reply};
use crate::remove::{self, Scan};
use crate::ui::layout::{Feedback, RemovePhase};
use crate::uninstall::{self, Failure, Target};
use crate::win::http::WinHttp;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Answers still on their way: the window may close right after "Send", and the
/// program waits a little for them before it ends (`wait_for_answers`).
static SENDING: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());

/// Waits until the answers sent are through, at most `limit`.
pub fn wait_for_answers(limit: std::time::Duration) {
    let until = std::time::Instant::now() + limit;
    let pending = std::mem::take(&mut *lock(&SENDING));
    for sending in pending {
        while !sending.is_finished() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

/// Counts the data folder once, in the background.
pub struct Counter {
    result: Arc<Mutex<Option<Scan>>>,
    stop: Arc<AtomicBool>,
}

impl Counter {
    pub fn start(data: String) -> Self {
        let result = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (r, s) = (Arc::clone(&result), Arc::clone(&stop));
        std::thread::spawn(move || {
            let scan = remove::scan(std::path::Path::new(&data), &s);
            *lock(&r) = Some(scan);
        });
        Self { result, stop }
    }

    pub fn result(&self) -> Option<Scan> {
        *lock(&self.result)
    }

    /// Stops counting: the removal is about to start, and the count's open folders
    /// would keep them from going.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Waits for the game to end.
    Waiting,
    Working(RemovePhase),
    /// Removed; whether some of what was to be erased is left.
    Done {
        left: bool,
        /// Tiles of ours that stayed in Steam because it was open.
        steam_open: u32,
    },
    Failed(Failure),
    /// The player stopped waiting for the game.
    Canceled,
}

pub struct Remover {
    stage: Arc<Mutex<Stage>>,
    cancel: Arc<AtomicBool>,
}

impl Remover {
    /// Removes the launcher, and with `everything` its games, mods, worlds and
    /// sign-ins, once no game runs.
    pub fn start(target: Target, everything: bool, lang: crate::ui::text::Lang) -> Self {
        let stage = Arc::new(Mutex::new(Stage::Waiting));
        let cancel = Arc::new(AtomicBool::new(false));
        let (st, c) = (Arc::clone(&stage), Arc::clone(&cancel));
        std::thread::spawn(move || {
            let set = |s: Stage| *lock(&st) = s;
            while uninstall::game_running(&target.data) {
                if c.load(Ordering::Relaxed) {
                    set(Stage::Canceled);
                    return;
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            if c.load(Ordering::Relaxed) {
                set(Stage::Canceled);
                return;
            }
            set(Stage::Working(RemovePhase::Program));
            // Listed before the program goes: the pointer file is among them.
            let list = target.erase_list();
            // The launcher takes its own things away while it is still there.
            let outside = uninstall::leave_computer(&target.program, false);
            if let Err(f) = uninstall::remove_program(&target.program) {
                set(Stage::Failed(f));
                return;
            }
            let mut left = false;
            if everything {
                set(Stage::Working(RemovePhase::Data));
                left = !uninstall::erase(&list);
                // The portable marker is the last file the program's folder holds:
                // with the data gone it goes too, and the folder can follow.
                if target.portable {
                    let program = std::path::Path::new(&target.program);
                    let _ = std::fs::remove_file(program.join(crate::remove::PORTABLE_MARKER));
                    let _ = std::fs::remove_file(program.join(crate::choices::CHOICES_FILE));
                }
                set(Stage::Working(RemovePhase::Accounts));
                uninstall::forget_accounts();
            } else {
                uninstall::leave_note(&target, lang);
            }
            set(Stage::Done {
                left,
                steam_open: outside.steam_open,
            });
        });
        Self { stage, cancel }
    }

    pub fn stage(&self) -> Stage {
        *lock(&self.stage)
    }

    /// Stops waiting for the game; once the removal began it goes on.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Sends the answer to "Why are you uninstalling?" once, in the background (stage 4b).
pub struct Sender {
    state: Arc<Mutex<Feedback>>,
}

impl Sender {
    /// `batch` stays the same when the player sends again, so the service counts
    /// the answer once even if an earlier one reached it.
    pub fn start(batch: String, reason: usize, erased: bool, version: String) -> Self {
        let state = Arc::new(Mutex::new(Feedback::Sending));
        let st = Arc::clone(&state);
        let sending = std::thread::spawn(move || {
            let done = send(&batch, reason, erased, &version);
            *lock(&st) = if done {
                Feedback::Sent
            } else {
                Feedback::Failed
            };
        });
        lock(&SENDING).push(sending);
        Self { state }
    }

    pub fn state(&self) -> Feedback {
        *lock(&self.state)
    }
}

fn send(batch: &str, reason: usize, erased: bool, version: &str) -> bool {
    post(reason::PATH, batch, &|day, nonce| {
        reason::body(batch, day, nonce, reason, erased, version)
    })
}

/// Posts one anonymous record to stats.lapi.sh with the work it asks for: the body
/// is made from the day and the nonce. A way in that cannot be reached hands the
/// record to the next (`reason::HOSTS`).
pub fn post(path: &str, batch: &str, body: &dyn Fn(&str, &str) -> String) -> bool {
    let Some(http) = WinHttp::for_records() else {
        return false;
    };
    let day = reason::today();
    let mut bits = reason::DEFAULT_BITS;
    let mut nonce = reason::solve(batch, &day, bits);
    for host in reason::HOSTS {
        // The service may ask for more work once.
        for _ in 0..2 {
            let Some((status, answer)) = http.post_json(host, path, &body(&day, &nonce)) else {
                break;
            };
            match reason::reply(status, &answer) {
                Reply::Taken => return true,
                Reply::Work(asked) if asked > bits => {
                    bits = asked;
                    nonce = reason::solve(batch, &day, bits);
                }
                // A door that is down (Cloudflare's 5xx): the next one.
                Reply::Failed if status >= 500 => break,
                _ => return false,
            }
        }
    }
    false
}
