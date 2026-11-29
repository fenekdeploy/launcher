//! "Commands in the game" in a world with friends (stage 5): who of the room
//! is an operator of its server.
//!
//! The server runs in offline mode and knows a player only by the offline UUID of
//! their nick, and nicks pass between accounts. So the launcher, not the server, is
//! the record of who may use commands, and the server's `ops.json` follows it:
//!
//! - before every start the file is written whole: the owner at level 4 when
//!   commands are on, nobody else, so no entry of an earlier run or another
//!   program is left;
//! - a chosen friend is an operator only while in the world through the room's
//!   tunnel: the console's `op` when they are in (the server then knows their
//!   offline profile and never asks Mojang for the nick), `deop` once they leave;
//! - a friend who is no longer chosen or a member, whose admission was revoked,
//!   or whose account came back under another nick loses it at once;
//! - the choice is by account, never by nick: a nick taken over by another
//!   account gets nothing.
//!
//! A friend's level is `op-permission-level`, 2: the game's commands without
//! `/op`, `/deop`, `/ban`, `/kick`, `/stop` or `/whitelist`, which stay the
//! owner's and the launcher's. The owner's level 4 comes from the file, so an
//! owner who turns commands on while the world is open has level 2 until it
//! opens again; before 1.8 the file has no levels and every operator has 2.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::identity::{Nick, valid_account};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::atomic;
use crate::storage::paths::{DataRoot, WorldId};

/// Friends that can be chosen at most.
pub const MAX_FRIENDS: usize = 64;

/// The owner's level: every command, `/op` and `/stop` included.
pub const OWNER_LEVEL: u8 = 4;
/// A chosen friend's level, which the server gives with `op`
/// (`op-permission-level` in [`super::properties`]).
pub const FRIEND_LEVEL: u8 = 2;

/// Who may use commands in the world.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandsMode {
    /// Nobody in the game; the owner's console still works.
    #[default]
    Off,
    /// The owner.
    Owner,
    /// The owner and the friends chosen.
    Friends,
}

/// The owner's choice, kept with the world.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Commands {
    #[serde(default)]
    pub mode: CommandsMode,
    /// Account IDs of the friends chosen, kept while another mode is on so a
    /// choice comes back.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub friends: BTreeSet<String>,
}

impl Commands {
    pub fn is_off(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> LauncherResult<()> {
        if self.friends.len() > MAX_FRIENDS || !self.friends.iter().all(|a| valid_account(a)) {
            return Err(LauncherError::invalid_input(
                "Choose at most 64 friends from the room.",
            ));
        }
        Ok(())
    }

    /// Whether the owner is an operator.
    pub fn owner(&self) -> bool {
        self.mode != CommandsMode::Off
    }

    /// Whether `account` is a chosen friend now.
    pub fn friend(&self, account: &str) -> bool {
        self.mode == CommandsMode::Friends && self.friends.contains(account)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpEntry<'a> {
    uuid: String,
    name: &'a str,
    level: u8,
    bypasses_player_limit: bool,
}

/// Writes the server's `ops.json` before a start: the owner at level 4 when
/// `owner` is given, else nobody.
pub fn write_ops(root: &DataRoot, id: WorldId, owner: Option<&Nick>) -> LauncherResult<()> {
    let entries: Vec<OpEntry<'_>> = owner
        .map(|nick| OpEntry {
            uuid: nick.offline_uuid().hyphenated().to_string(),
            name: nick.as_str(),
            level: OWNER_LEVEL,
            bypasses_player_limit: false,
        })
        .into_iter()
        .collect();
    let mut json = serde_json::to_vec_pretty(&entries).map_err(|_| {
        LauncherError::new(ErrorCode::Internal, "Couldn’t save the operators list.")
    })?;
    json.push(b'\n');
    atomic::write(&root.world_server_dir(id).join("ops.json"), &json)
        .map_err(|e| LauncherError::from_io(&e, "Saving the world’s operators"))
}

/// A console command that changes an operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Op(Nick),
    Deop(Nick),
}

impl Change {
    /// The console line; a nick is letters, digits and underscores, one word.
    pub fn command(&self) -> String {
        match self {
            Self::Op(nick) => format!("op {}", nick.as_str()),
            Self::Deop(nick) => format!("deop {}", nick.as_str()),
        }
    }
}

/// The operators of one run of the server, kept in step with the owner's choice.
///
/// `op` and `deop` find a nick in the server's cache of players it saw, and a
/// nick it never saw may be looked up at Mojang and miss the offline player.
/// So `op` goes only to a player in the world, and a `deop` sent for a nick
/// not seen in this run is sent again once that nick is in.
#[derive(Debug)]
pub struct Keeper {
    owner: Nick,
    commands: Commands,
    /// The room's active members, as the last renewal named them.
    members: BTreeSet<Nick>,
    /// Each nick admitted this run, to its account.
    accounts: BTreeMap<Nick, String>,
    /// Who the server has as an operator now, as far as this run knows.
    opped: BTreeSet<Nick>,
    /// Nicks a `deop` was sent for before the server saw them.
    unsure: BTreeSet<Nick>,
    /// Nicks that were in the world this run.
    seen: BTreeSet<Nick>,
    /// Who was in the world at the last [`Keeper::sync`].
    in_world: BTreeSet<Nick>,
}

impl Keeper {
    /// A run that started with `ops.json` from [`write_ops`], the owner an
    /// operator when `commands` says so.
    pub fn new(owner: Nick, commands: Commands) -> Self {
        let mut opped = BTreeSet::new();
        if commands.owner() {
            opped.insert(owner.clone());
        }
        Self {
            owner,
            commands,
            members: BTreeSet::new(),
            accounts: BTreeMap::new(),
            opped,
            unsure: BTreeSet::new(),
            seen: BTreeSet::new(),
            in_world: BTreeSet::new(),
        }
    }

    pub fn owner(&self) -> &Nick {
        &self.owner
    }

    fn wanted(&self, nick: &Nick) -> bool {
        if *nick == self.owner {
            return self.commands.owner();
        }
        self.members.contains(nick)
            && self
                .accounts
                .get(nick)
                .is_some_and(|account| self.commands.friend(account))
    }

    fn deop(&mut self, nick: &Nick, changes: &mut Vec<Change>) {
        self.opped.remove(nick);
        if self.seen.contains(nick) {
            self.unsure.remove(nick);
        } else {
            self.unsure.insert(nick.clone());
        }
        changes.push(Change::Deop(nick.clone()));
    }

    /// `account` is about to log in as `nick`, having played as `earlier`.
    /// Whatever the nick had for another account, and the account's other
    /// nicks, go at once.
    pub fn admitted(&mut self, account: &str, nick: &Nick, earlier: Option<&Nick>) -> Vec<Change> {
        let mut changes = Vec::new();
        if *nick == self.owner {
            return changes;
        }
        let mut gone: Vec<Nick> = self
            .accounts
            .iter()
            .filter(|(n, a)| *n != nick && a.as_str() == account)
            .map(|(n, _)| n.clone())
            .collect();
        gone.extend(earlier.filter(|old| *old != nick).cloned());
        // Decided again once in the world, for whichever account it is now.
        gone.push(nick.clone());
        for old in gone {
            if old == self.owner {
                continue;
            }
            if self.accounts.get(&old).is_some_and(|a| a == account) {
                self.accounts.remove(&old);
            }
            if self.opped.contains(&old) {
                self.deop(&old, &mut changes);
            }
        }
        self.accounts.insert(nick.clone(), account.to_owned());
        changes
    }

    /// The admission of `nick` was revoked: it loses the commands at once.
    pub fn revoked(&mut self, nick: &Nick) -> Vec<Change> {
        let mut changes = Vec::new();
        if *nick == self.owner {
            return changes;
        }
        self.accounts.remove(nick);
        if self.opped.contains(nick) {
            self.deop(nick, &mut changes);
        }
        changes
    }

    /// The room's active members now.
    pub fn set_members(&mut self, members: &[Nick]) -> Vec<Change> {
        self.members = members.iter().cloned().collect();
        let in_world = self.in_world.clone();
        self.sync(&in_world)
    }

    /// The owner's new choice, at once.
    pub fn set_commands(&mut self, commands: Commands) -> Vec<Change> {
        self.commands = commands;
        let in_world = self.in_world.clone();
        self.sync(&in_world)
    }

    /// The changes that bring the server to the owner's choice, with
    /// `in_world` the owner and the admitted friends in the world now. A
    /// friend is an operator only while in it; one who left or lost the right
    /// is deopped whether in or not.
    pub fn sync(&mut self, in_world: &BTreeSet<Nick>) -> Vec<Change> {
        self.seen.extend(in_world.iter().cloned());
        self.in_world.clone_from(in_world);
        let mut changes = Vec::new();
        let opped: Vec<Nick> = self.opped.iter().cloned().collect();
        for nick in opped {
            let away = nick != self.owner && !in_world.contains(&nick);
            if away || !self.wanted(&nick) {
                self.deop(&nick, &mut changes);
            }
        }
        for nick in in_world {
            if self.wanted(nick) {
                if self.opped.insert(nick.clone()) {
                    self.unsure.remove(nick);
                    changes.push(Change::Op(nick.clone()));
                }
            } else if self.unsure.remove(nick) {
                changes.push(Change::Deop(nick.clone()));
            }
        }
        changes
    }

    /// [`Keeper::sync`], then a `deop` for every operator the server lists
    /// (`listed`, read from its `ops.json`) that this run did not make one
    /// and wants: someone made one in the game, such as the owner clicking a
    /// friend's `run_command` text, which runs at the owner's level. A nick
    /// whose `deop` may have missed is not asked again until it is in the
    /// world.
    pub fn sync_listed(
        &mut self,
        in_world: &BTreeSet<Nick>,
        listed: &BTreeSet<Nick>,
    ) -> Vec<Change> {
        let mut changes = self.sync(in_world);
        let told: BTreeSet<Nick> = changes
            .iter()
            .map(|c| match c {
                Change::Op(n) | Change::Deop(n) => n.clone(),
            })
            .collect();
        for nick in listed {
            let kept = self.opped.contains(nick) && self.wanted(nick);
            if kept || told.contains(nick) || self.unsure.contains(nick) {
                continue;
            }
            self.deop(nick, &mut changes);
        }
        changes
    }
}

/// Names `ops.json` holds at most, and its largest size read.
const MAX_LISTED: usize = 256;
const MAX_OPS_BYTES: u64 = 256 * 1024;

/// The operators the server's `ops.json` names now, by nick: an entry whose
/// name is no nick is left out (no console line could name it). Empty when the
/// file is missing, too large or not a list.
pub fn listed(root: &DataRoot, id: WorldId) -> BTreeSet<Nick> {
    // The server writes its folder: a link or a pipe in the file's place is
    // neither followed nor waited on, on the hosting loop.
    let Ok(Some(text)) = crate::storage::plain::read_small(
        &root.world_server_dir(id),
        std::path::Path::new("ops.json"),
        MAX_OPS_BYTES,
    ) else {
        return BTreeSet::new();
    };
    let Ok(serde_json::Value::Array(entries)) = serde_json::from_str(&text) else {
        return BTreeSet::new();
    };
    entries
        .iter()
        .filter_map(|e| Nick::parse(e.get("name")?.as_str()?).ok())
        .take(MAX_LISTED)
        .collect()
}

/// Lists a server before 1.7.6 read and a later one turns into its JSON
/// lists at start: one left from another program would bring back
/// operators or players nobody chose.
const OLD_LISTS: [&str; 2] = ["ops.txt", "white-list.txt"];

/// Removes [`OLD_LISTS`] before a start.
pub fn remove_old_lists(root: &DataRoot, id: WorldId) -> LauncherResult<()> {
    for name in OLD_LISTS {
        match std::fs::remove_file(root.world_server_dir(id).join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(LauncherError::from_io(&e, "Saving the world’s operators"));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "ops_tests.rs"]
mod tests;
