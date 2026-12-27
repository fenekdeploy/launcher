//! The world server's console for the room's owner: the last lines the server
//! wrote, and one command at a time into its stdin.
//!
//! Lines stay in memory only, never on disk or in the launcher's log: they
//! hold the players' chat. Each is cleaned (no escape sequences, no control
//! characters) and cut, and only the last [`KEPT`] are kept. A command is one
//! line; `stop` is refused because closing the world is the launcher's own
//! step (the session ends, the world is backed up).

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use serde::Serialize;

use crate::error::{LauncherError, LauncherResult};
use crate::storage::paths::WorldId;

/// Lines kept for the console.
pub const KEPT: usize = 500;
/// A line longer than this many characters is cut.
pub const LINE_CHARS: usize = 1000;
/// A command is at most this many characters.
pub const COMMAND_CHARS: usize = 256;

/// One line the server wrote, with its number since the start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConsoleLine {
    pub n: u64,
    pub text: String,
}

/// The lines after one the console showed already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConsoleLines {
    pub lines: Vec<ConsoleLine>,
    /// The number of the newest line, to ask after next time.
    pub last: u64,
}

/// Worlds whose last console waits for a report.
const ENDED_KEPT: usize = 4;

/// The last lines of servers that ended by themselves or hung, by world, newest last: for
/// the player's own report about it. In memory only, like every console.
static ENDED: Mutex<Vec<(WorldId, String)>> = Mutex::new(Vec::new());

/// Keeps the console of `world`'s server, which ended badly, in place of its earlier one.
pub fn keep_ended(world: WorldId, console: &Console) {
    let text = console
        .lines
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    let mut ended = ENDED.lock().unwrap_or_else(PoisonError::into_inner);
    ended.retain(|(id, _)| *id != world);
    if ended.len() == ENDED_KEPT {
        ended.remove(0);
    }
    ended.push((world, text));
}

/// The last lines of `world`'s server that ended badly since the launcher started.
pub fn of_ended(world: WorldId) -> Option<String> {
    let ended = ENDED.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, text) = ended.iter().find(|(id, _)| *id == world)?;
    Some(text.clone())
}

#[derive(Debug, Default)]
pub struct Console {
    lines: VecDeque<String>,
    last: u64,
}

impl Console {
    pub fn push(&mut self, raw: &str) {
        if self.lines.len() == KEPT {
            self.lines.pop_front();
        }
        self.lines.push_back(clean_line(raw));
        self.last += 1;
    }

    /// The kept lines numbered above `after`.
    pub fn since(&self, after: u64) -> ConsoleLines {
        let first = self.last + 1 - self.lines.len() as u64;
        let lines = self
            .lines
            .iter()
            .zip(first..)
            .filter(|(_, n)| *n > after)
            .map(|(text, n)| ConsoleLine {
                n,
                text: text.clone(),
            })
            .collect();
        ConsoleLines {
            lines,
            last: self.last,
        }
    }
}

/// A line as the console shows it: terminal escape sequences out, tabs as
/// spaces, other control characters out, at most [`LINE_CHARS`] characters.
pub fn clean_line(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(LINE_CHARS * 4));
    let mut chars = raw.chars().peekable();
    let mut count = 0;
    while let Some(c) = chars.next() {
        if count == LINE_CHARS {
            break;
        }
        match c {
            // CSI: ESC [ parameters, then one final byte from @ to ~.
            '\u{1b}' => {
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
            }
            '\t' => {
                out.push(' ');
                count += 1;
            }
            c if c.is_control() => {}
            c => {
                out.push(c);
                count += 1;
            }
        }
    }
    out
}

/// A command as the server gets it: one line without its leading `/`.
pub fn command(text: &str) -> LauncherResult<String> {
    let text = text.trim();
    let text = text.strip_prefix('/').unwrap_or(text).trim_start();
    let chars = text.chars().count();
    if chars == 0 || chars > COMMAND_CHARS || text.chars().any(char::is_control) {
        return Err(LauncherError::invalid_input(
            "That server command isn’t valid.",
        ));
    }
    let verb = text.split_whitespace().next().unwrap_or_default();
    if verb.eq_ignore_ascii_case("stop") {
        return Err(LauncherError::invalid_input(
            "Close the world with the Close world button, not the stop command.",
        ));
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_cleaned_and_cut() {
        assert_eq!(
            clean_line("\u{1b}[0;32m[12:00:01 INFO]: Done\u{1b}[m\r"),
            "[12:00:01 INFO]: Done"
        );
        assert_eq!(clean_line("a\tb\u{7}c\u{0}"), "a bc");
        assert_eq!(clean_line("Привет, мир"), "Привет, мир");
        assert_eq!(clean_line(&"я".repeat(5000)).chars().count(), LINE_CHARS);
        // A sequence that never ends takes the rest of the line, nothing more.
        assert_eq!(clean_line("ok\u{1b}[12;"), "ok");
    }

    #[test]
    fn the_console_keeps_the_last_lines_by_number() {
        let mut console = Console::default();
        assert_eq!(
            console.since(0),
            ConsoleLines {
                lines: vec![],
                last: 0
            }
        );
        for n in 1..=(KEPT + 20) {
            console.push(&format!("line {n}"));
        }
        let all = console.since(0);
        assert_eq!(all.lines.len(), KEPT);
        assert_eq!(all.lines[0].n, 21);
        assert_eq!(all.lines[0].text, "line 21");
        assert_eq!(all.last, (KEPT + 20) as u64);
        let newer = console.since(all.last - 2);
        assert_eq!(
            newer.lines.iter().map(|l| l.n).collect::<Vec<_>>(),
            vec![all.last - 1, all.last]
        );
        assert!(console.since(all.last).lines.is_empty());
    }

    #[test]
    fn commands_are_one_line_and_never_stop() {
        assert_eq!(command(" /say Привет ").unwrap(), "say Привет");
        assert_eq!(command("time set day").unwrap(), "time set day");
        for bad in [
            "",
            "   ",
            "/",
            "say a\nstop",
            "say \u{1b}[2J",
            "stop",
            "/STOP",
            " stop now",
        ] {
            assert!(command(bad).is_err(), "{bad:?}");
        }
        assert!(command(&"x".repeat(COMMAND_CHARS)).is_ok());
        assert!(command(&"x".repeat(COMMAND_CHARS + 1)).is_err());
        // Not the verb: a word that starts with it is another command.
        assert!(command("stopsound @a").is_ok());
    }
}
