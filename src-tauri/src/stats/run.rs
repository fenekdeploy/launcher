//! What a game started from a server ad did: whether it got onto the
//! server, why the server turned it away, and how long it played there. Read
//! from the game's output by a few fixed words. None of the output leaves
//! the computer: only the counts, and one word for a refusal.
//!
//! The game connects (`Connecting to host, port`); it is on the server once
//! the chat shows something, or after two minutes without a refusal. A
//! refusal before that is counted with its reason, and the next connection to
//! the same server is a new try; one after it, or a connection to another
//! server, ends the time on the server.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{Change, Stats};
use crate::state::AppState;
use crate::sync::lock;

/// Two minutes after connecting without a refusal count as being in.
pub const JOINED_AFTER: Duration = Duration::from_secs(120);
/// Only the start of a long line is read.
const READ_CHARS: usize = 1000;

/// What one line of the game's output says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Connecting,
    /// The chat showed something: the game is on the server.
    Inside,
    /// The server turned the game away, or the connection ended: why.
    Refused(&'static str),
    Nothing,
}

/// Words of a connection that failed or ended. The game writes the first
/// one for every failed connection; the exception lines after it are not
/// read, as other parts of the game (Realms, telemetry) fail with the same.
const ENDED: [&str; 4] = [
    "couldn't connect to server",
    "client disconnected with reason",
    "disconnected from server",
    "lost connection",
];

pub fn read(line: &str) -> Seen {
    if crate::launch::server::connecting_to(line, false).is_some() {
        return Seen::Connecting;
    }
    let start: String = line.chars().take(READ_CHARS).collect();
    let text = start.to_lowercase();
    if text.contains("[chat]") {
        return Seen::Inside;
    }
    if ENDED.iter().any(|w| text.contains(w)) {
        return Seen::Refused(reason(&text));
    }
    Seen::Nothing
}

/// The one word the service takes for a refusal (`REFUSALS` there).
fn reason(text: &str) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["outdated", "incompatible", "please use", "version"]) {
        "version"
    } else if has(&["whitelist", "white-list", "white list"]) {
        "whitelist"
    } else if has(&["banned"]) {
        "ban"
    } else if has(&["server is full", "full server", "is full"]) {
        "full"
    } else if has(&["couldn't connect", "timed out", "timeout"]) {
        "noanswer"
    } else {
        "other"
    }
}

#[derive(Debug, Default)]
struct Track {
    /// The first server the game connected to: the one the run is for.
    server: Option<String>,
    connected: Option<Instant>,
    joined: bool,
    refused: bool,
    left: Option<Instant>,
    ended: bool,
}

/// One run of the game started from an ad.
pub struct AdRun {
    stats: Arc<Stats>,
    /// The ad's number; empty for a server of the catalog.
    ad: String,
    /// A server of the catalog: its way counts as words of the day
    /// (`servers`, `server_refusal`, `server_length`), and the run, the join
    /// and ten minutes played by the server's number for its owners.
    catalog: Option<String>,
    /// The server's build of mods the run plays, 1 to 4.
    pack: Option<u8>,
    track: Mutex<Track>,
}

impl AdRun {
    pub(super) fn new(stats: Arc<Stats>, ad: String) -> Self {
        Self {
            stats,
            ad,
            catalog: None,
            pack: None,
            track: Mutex::new(Track::default()),
        }
    }

    pub(super) fn catalog(stats: Arc<Stats>, server: String) -> Self {
        Self {
            stats,
            ad: String::new(),
            catalog: Some(server),
            pack: None,
            track: Mutex::new(Track::default()),
        }
    }

    fn tell(&self, state: &AppState, change: &Change<'_>) {
        let Some(server) = &self.catalog else {
            self.stats.count(state, &self.ad, change);
            return;
        };
        use super::{Area, ServerEvent};
        let event = match change {
            Change::Started(_) => Some(ServerEvent::Play),
            Change::Joined => Some(ServerEvent::Joined),
            Change::Played(minutes) if *minutes >= super::PLAYED_MINUTES => {
                Some(ServerEvent::Played)
            }
            _ => None,
        };
        if let Some(event) = event {
            self.stats.server_event(state, server, event);
        }
        if let (Change::Started(_), Some(n)) = (change, self.pack) {
            self.stats
                .server_event(state, server, ServerEvent::Pack(super::PackStep::Play(n)));
        }
        let (area, word) = match change {
            Change::Started(_) => (Area::Servers, "played"),
            Change::Joined => (Area::Servers, "joined"),
            Change::Refused(reason) => (Area::ServerRefusal, *reason),
            Change::Played(minutes) => (Area::ServerLength, super::usage::length(*minutes)),
            Change::Event(_) => return,
        };
        if state.settings().stats {
            self.stats.note(&super::Note::Event { area, word });
        }
    }

    /// The run plays the server's build `n` of mods.
    #[must_use]
    pub fn with_pack(mut self, n: u8) -> Self {
        self.pack = Some(n);
        self
    }

    pub fn ad(&self) -> &str {
        &self.ad
    }

    /// The game started, with this version.
    pub fn started(&self, state: &AppState, version: &str) {
        self.tell(state, &Change::Started(version));
    }

    pub fn line(&self, state: &AppState, text: &str) {
        self.line_at(state, text, Instant::now());
    }

    pub fn line_at(&self, state: &AppState, text: &str, now: Instant) {
        let seen = read(text);
        let joined = {
            let mut track = lock(&self.track);
            if track.ended {
                return;
            }
            let before = track.joined || track.refused;
            // Two minutes on a server count as joined before this line is read: a
            // quiet game's next line may be the one that leaves it.
            if !before
                && track
                    .connected
                    .is_some_and(|at| now.duration_since(at) >= JOINED_AFTER)
            {
                track.joined = true;
            }
            let settled = track.joined || track.refused;
            match (seen, track.connected) {
                (Seen::Connecting, None) => {
                    track.server = crate::launch::server::connecting_to(text, false);
                    track.connected = Some(now);
                }
                // The same server again after a refusal: this try may get in.
                (Seen::Connecting, Some(_))
                    if track.refused
                        && track.server == crate::launch::server::connecting_to(text, false) =>
                {
                    track.refused = false;
                    track.connected = Some(now);
                }
                // Another server: the time on this one ends.
                (Seen::Connecting, Some(_)) if track.joined && track.left.is_none() => {
                    track.left = Some(now);
                }
                (Seen::Inside, Some(_)) if !settled => track.joined = true,
                (Seen::Refused(reason), Some(_)) if !settled => {
                    track.refused = true;
                    drop(track);
                    self.tell(state, &Change::Refused(reason));
                    return;
                }
                (Seen::Refused(_), Some(_)) if track.joined && track.left.is_none() => {
                    track.left = Some(now);
                }
                _ => {}
            }
            track.joined && !before
        };
        if joined {
            self.tell(state, &Change::Joined);
        }
    }

    pub fn ended(&self, state: &AppState) {
        self.ended_at(state, Instant::now());
    }

    /// The game exited: its minutes on the server count.
    pub fn ended_at(&self, state: &AppState, now: Instant) {
        let (joined_now, minutes) = {
            let mut track = lock(&self.track);
            if track.ended {
                return;
            }
            track.ended = true;
            let Some(at) = track.connected else {
                return;
            };
            let joined_now =
                !track.joined && !track.refused && now.duration_since(at) >= JOINED_AFTER;
            track.joined |= joined_now;
            if !track.joined {
                return;
            }
            let until = track.left.unwrap_or(now);
            let minutes =
                u32::try_from(until.duration_since(at).as_secs() / 60).unwrap_or(u32::MAX);
            (joined_now, minutes)
        };
        if joined_now {
            self.tell(state, &Change::Joined);
        }
        self.tell(state, &Change::Played(minutes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_by_fixed_words() {
        assert_eq!(
            read("[12:00:01] [Render thread/INFO]: Connecting to play.example.net, 25565"),
            Seen::Connecting
        );
        assert_eq!(
            read("[12:00:03] [Render thread/INFO]: [System] [CHAT] Welcome to the server!"),
            Seen::Inside
        );
        for (line, why) in [
            (
                "[Render thread/WARN]: Client disconnected with reason: Outdated client! Please use 1.21.4",
                "version",
            ),
            (
                "[Render thread/WARN]: Client disconnected with reason: Incompatible client!",
                "version",
            ),
            (
                "[Render thread/WARN]: Client disconnected with reason: You are not whitelisted on this server!",
                "whitelist",
            ),
            (
                "[Render thread/WARN]: Client disconnected with reason: You are banned from this server.",
                "ban",
            ),
            (
                "[Render thread/WARN]: Client disconnected with reason: The server is full!",
                "full",
            ),
            (
                "[Server Connector #1/ERROR]: Couldn't connect to server",
                "noanswer",
            ),
            (
                "[Render thread/WARN]: Client disconnected with reason: Timed out",
                "noanswer",
            ),
            (
                "[Render thread/WARN]: Client disconnected with reason: Flying is not enabled",
                "other",
            ),
        ] {
            assert_eq!(read(line), Seen::Refused(why), "{line}");
        }
        for line in [
            "[Render thread/INFO]: Loaded 1234 recipes",
            "java.net.UnknownHostException: play.example.net",
            "[Realms Notification Availability checker #1/ERROR]: Connection refused",
        ] {
            assert_eq!(read(line), Seen::Nothing, "{line}");
        }
        // A long line is read from its start only.
        assert_eq!(
            read(&format!("{} [CHAT] hi", "x".repeat(5000))),
            Seen::Nothing
        );
    }
}
