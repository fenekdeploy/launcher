//! The game's second listener as the room's world server: what the tunnel
//! connects guests to, and the requests that keep the mod's nick list in step
//! with the room's members.

use std::path::PathBuf;
use std::sync::Mutex;

use super::channel::{self, MAX_NICKS, Request};
use super::mark::Key;
use crate::error::LauncherResult;
use crate::sync::lock;
use crate::worlds::hosting::WorldServer;
use crate::worlds::identity::Nick;

/// Requests to the mod about one world, each with the next `seq`.
pub struct Requests {
    share: PathBuf,
    folder: String,
    seq: Mutex<u64>,
    /// This opening's key: the mod lets in only connections marked with it.
    key: Key,
}

impl Requests {
    /// `after` is the highest `seq` used before (the mod's `done`, or a
    /// request this launcher wrote that the mod has not acted on yet).
    pub fn new(share: PathBuf, folder: String, after: u64, key: Key) -> Self {
        Self {
            share,
            folder,
            seq: Mutex::new(after),
            key,
        }
    }

    /// The mark line for a connection of `who` to the listener.
    pub fn mark(&self, who: &str) -> Option<Vec<u8>> {
        self.key.line(who)
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// The last `seq` written.
    pub fn last(&self) -> u64 {
        *lock(&self.seq)
    }

    /// Writes the next request; its `seq` once written.
    pub fn send(&self, save: bool, hold: bool, open: bool, nicks: &[Nick]) -> LauncherResult<u64> {
        let mut seq = lock(&self.seq);
        let next = *seq + 1;
        channel::write_request(
            &self.share,
            &Request {
                seq: next,
                folder: self.folder.clone(),
                save,
                hold,
                open,
                nicks: nicks.to_vec(),
                key: open.then(|| self.key.hex()),
            },
        )?;
        *seq = next;
        Ok(next)
    }

    /// Closes the second listener; its guests are disconnected.
    pub fn close(&self) -> LauncherResult<u64> {
        self.send(false, false, false, &[])
    }
}

const WAIT_STEP: std::time::Duration = std::time::Duration::from_millis(100);
const WAIT_STEPS: u32 = 30;

/// What the watcher last saw of the opened world.
#[derive(Debug, Default)]
struct Seen {
    alive: bool,
    /// The guests the game reports in the world.
    players: Vec<Nick>,
    /// The last request the mod acted on.
    done: u64,
}

/// The second listener of the player's game in front of which the tunnel
/// runs. It is alive while the game reports the same world with the same
/// port; then the room's hosting ends.
pub struct SoloServer {
    requests: std::sync::Arc<Requests>,
    /// The player's own nick in the game: never let in through the listener.
    host: Nick,
    port: u16,
    protocol: i32,
    seen: Mutex<Seen>,
    /// The nicks the mod lets in, and the request that told it.
    nicks: Mutex<(Vec<Nick>, u64)>,
    on_guest: Box<dyn Fn() + Send + Sync>,
    /// The sending of the world's FTB Quests to the room.
    quests: Option<std::sync::Arc<crate::worlds::quests::Sender>>,
    /// The save and the record of who played it under which nick
    /// (`players::admitted_in`): the game knows a guest only by the offline UUID
    /// of the nick, which another account may take after a rename.
    players: Option<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)>,
}

impl SoloServer {
    pub fn new(
        requests: std::sync::Arc<Requests>,
        host: Nick,
        port: u16,
        protocol: i32,
        on_guest: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            requests,
            host,
            port,
            protocol,
            seen: Mutex::new(Seen {
                alive: true,
                players: Vec::new(),
                done: 0,
            }),
            nicks: Mutex::new((Vec::new(), 0)),
            on_guest,
            quests: None,
            players: None,
        }
    }

    /// Keeps each member account's player files in the save its own, remembered
    /// in `record`: `game` is the game's folder, `save` the save inside it.
    #[must_use]
    pub fn with_players(
        mut self,
        game: std::path::PathBuf,
        save: std::path::PathBuf,
        record: std::path::PathBuf,
    ) -> Self {
        self.players = Some((game, save, record));
        self
    }

    /// Sends the world's FTB Quests to the room too.
    #[must_use]
    pub fn with_quests(mut self, quests: Option<crate::worlds::quests::Sender>) -> Self {
        self.quests = quests.map(std::sync::Arc::new);
        self
    }

    /// What the game reports now: whether the opened world still runs with
    /// this listener, and the guests in it.
    pub fn saw(&self, alive: bool, players: &[Nick], done: u64) {
        let mut seen = lock(&self.seen);
        // An ended listener never comes back: a new one is a new opening.
        seen.alive &= alive;
        seen.players = players.to_vec();
        seen.done = seen.done.max(done);
    }

    /// Tells the mod the nicks it lets in.
    fn tell_mod(&self, current: &mut (Vec<Nick>, u64), nicks: Vec<Nick>) -> LauncherResult<()> {
        let seq = self.requests.send(false, false, true, &nicks)?;
        *current = (nicks, seq);
        Ok(())
    }

    /// Puts a member the service just admitted back on the mod's list: a
    /// nick taken off it (a revoked admission, a full list) is otherwise
    /// turned away by the game. On a full list it takes the place of a member
    /// who is not playing.
    fn list_admitted(&self, nick: &Nick) -> LauncherResult<()> {
        let playing = lock(&self.seen).players.clone();
        let mut current = lock(&self.nicks);
        if current.0.iter().any(|n| n.same(nick)) {
            return Ok(());
        }
        let mut nicks = current.0.clone();
        if nicks.len() >= MAX_NICKS {
            let Some(idle) = nicks
                .iter()
                .rposition(|n| !playing.iter().any(|p| p.same(n)))
            else {
                return Ok(());
            };
            nicks.remove(idle);
        }
        nicks.push(nick.clone());
        nicks.sort_by_key(|n| n.as_str().to_ascii_lowercase());
        self.tell_mod(&mut current, nicks)
    }

    /// Waits a little for the mod to take the latest nick list (it reads it
    /// every second), so a member who just joined the room is not turned away.
    fn wait_for_mod(&self) {
        let wrote = lock(&self.nicks).1;
        for _ in 0..WAIT_STEPS {
            let seen = lock(&self.seen);
            if seen.done >= wrote || !seen.alive {
                return;
            }
            drop(seen);
            std::thread::sleep(WAIT_STEP);
        }
    }
}

/// The members the mod may let in: never the player's own nick, at most
/// [`MAX_NICKS`], in a stable order. When there are more, the members in
/// `first` (those playing now) keep their place.
pub fn nicks_for(members: &[Nick], host: &Nick, first: &[Nick]) -> Vec<Nick> {
    let mut nicks: Vec<Nick> = members.iter().filter(|n| !n.same(host)).cloned().collect();
    // The game ignores case, so "Alex" and "alex" are one player, listed once.
    nicks.sort_by_key(|n| n.as_str().to_ascii_lowercase());
    nicks.dedup_by(|a, b| a.same(b));
    if nicks.len() > MAX_NICKS {
        // A stable sort: those playing first, the rest by name.
        nicks.sort_by_key(|n| !first.iter().any(|f| f.same(n)));
        nicks.truncate(MAX_NICKS);
        nicks.sort_by_key(|n| n.as_str().to_ascii_lowercase());
    }
    nicks
}

impl WorldServer for SoloServer {
    fn port(&self) -> u16 {
        self.port
    }

    fn protocol(&self) -> i32 {
        self.protocol
    }

    fn running(&self) -> bool {
        lock(&self.seen).alive
    }

    fn players(&self) -> u32 {
        u32::try_from(lock(&self.seen).players.len())
            .unwrap_or(u32::MAX)
            .saturating_add(1)
    }

    fn set_members(&self, members: &[Nick]) -> LauncherResult<()> {
        let playing = lock(&self.seen).players.clone();
        let nicks = nicks_for(members, &self.host, &playing);
        let mut current = lock(&self.nicks);
        if current.0 == nicks {
            return Ok(());
        }
        self.tell_mod(&mut current, nicks)
    }

    fn kick(&self, nick: &Nick) -> LauncherResult<()> {
        // A nick taken off the list disconnects its player.
        let mut current = lock(&self.nicks);
        if !current.0.iter().any(|n| n.same(nick)) {
            return Ok(());
        }
        let nicks: Vec<Nick> = current
            .0
            .iter()
            .filter(|n| !n.same(nick))
            .cloned()
            .collect();
        self.tell_mod(&mut current, nicks)
    }

    fn admitted(&self, account: &str, nick: &Nick) -> LauncherResult<()> {
        // The player's own nick never plays as a guest of their own world.
        if nick.same(&self.host) {
            return Err(crate::error::LauncherError::invalid_input(
                "The host’s nick isn’t available to guests.",
            ));
        }
        // Files another account played under this nick stay with it.
        if let Some((game, save, record)) = &self.players {
            // The game may write in its save: a link there is refused, not followed.
            let now = chrono::Utc::now().timestamp();
            crate::worlds::players::admitted_in(game, save, record, account, nick, now)?;
        }
        self.list_admitted(nick)?;
        self.wait_for_mod();
        (self.on_guest)();
        Ok(())
    }

    fn mark(&self, nick: &Nick) -> Option<Vec<u8>> {
        self.requests.mark(nick.as_str())
    }

    fn has_player(&self, nick: &Nick) -> Option<bool> {
        Some(lock(&self.seen).players.iter().any(|p| p.same(nick)))
    }

    fn quests(&self) -> Option<std::sync::Arc<crate::worlds::quests::Sender>> {
        self.quests.clone()
    }
}
