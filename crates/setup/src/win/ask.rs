//! "Ask Fenek" in the uninstaller: the launcher asks him on a thread of its own
//! (`uninstall::ask_fenek`), and the window's timer takes what he said.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::help::Reply;
use crate::{log, uninstall};

/// The screen that says he reads is there this long at least.
const SEEN: Duration = Duration::from_millis(700);

pub struct Asker {
    reply: Arc<Mutex<Option<Reply>>>,
    stop: Arc<AtomicBool>,
}

impl Asker {
    pub fn start(program: String, lang: &'static str, words: String) -> Self {
        let reply = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (result, stopped) = (Arc::clone(&reply), Arc::clone(&stop));
        std::thread::spawn(move || {
            let started = Instant::now();
            let said = uninstall::ask_fenek(&program, lang, &words, &stopped);
            log::line(match &said {
                Reply::Said(s) if s.button.is_some() => "ask end=button",
                Reply::Said(_) => "ask end=words",
                Reply::Unseen => "ask end=unseen",
                Reply::Offline => "ask end=offline",
                Reply::Busy => "ask end=busy",
            });
            std::thread::sleep(SEEN.saturating_sub(started.elapsed()));
            *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(said);
        });
        Self { reply, stop }
    }

    pub fn result(&self) -> Option<Reply> {
        let mut reply = self.reply.lock().unwrap_or_else(PoisonError::into_inner);
        reply.take()
    }
}

/// The player went elsewhere: the launcher asking in the background ends with it.
impl Drop for Asker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}
