//! Who played a hosted world under which nick (plan W7). The server knows a
//! player only by the offline UUID of their nick, so a member who changes
//! their nick would arrive as a stranger with an empty inventory. The host
//! remembers each member account's last nick in `worlds/<id>/players.json`
//! and, when an account is admitted under a new nick, moves its player files
//! to the new UUID first. The member cannot be online then: an account holds
//! one place in a room at a time.
//!
//! A nick can pass to another account (renamed or deleted). The files under
//! it stay with the account that played them: before anyone else is admitted
//! under that nick, they are held aside for that account, and they come back
//! when it is admitted again, under whatever nick it has then.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::identity::Nick;
use crate::error::{LauncherError, LauncherResult};
use crate::storage::atomic;
use crate::storage::paths::{DataRoot, WorldId};

/// Accounts remembered per world; the oldest are forgotten past this.
pub const MAX_PLAYERS: usize = 1000;

/// The files a server keeps per player, by directory and suffix: under
/// `players/` since 26.1, in the save's own folders before.
const PLAYER_FILES: [(&str, &str); 8] = [
    ("players/data", ".dat"),
    ("players/data", ".dat_old"),
    ("players/advancements", ".json"),
    ("players/stats", ".json"),
    ("playerdata", ".dat"),
    ("playerdata", ".dat_old"),
    ("advancements", ".json"),
    ("stats", ".json"),
];

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Players {
    /// Account ID to its nick and the Unix time it was last admitted.
    accounts: BTreeMap<String, (String, i64)>,
    /// Accounts whose files are held aside, to the nick they were under and
    /// when.
    #[serde(default)]
    held: BTreeMap<String, (String, i64)>,
}

fn file(root: &DataRoot, world: WorldId) -> std::path::PathBuf {
    root.world_dir(world).join("players.json")
}

fn io(error: &std::io::Error) -> LauncherError {
    LauncherError::from_io(error, "Saving the world’s player data")
}

fn load(record: &Path) -> Players {
    std::fs::read(record)
        .ok()
        .filter(|bytes| bytes.len() <= 1024 * 1024)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Records that `account` is admitted as `nick`; when it played under another
/// nick before, its player files move to the new nick first. Returns that
/// earlier nick.
pub fn admitted(
    root: &DataRoot,
    world: WorldId,
    account: &str,
    nick: &Nick,
    now: i64,
) -> LauncherResult<Option<Nick>> {
    let save = root.world_server_dir(world).join("world");
    admitted_in(&save, &file(root, world), account, nick, now)
}

/// Where the launcher remembers who played the player's own single-player save
/// `folder` of `instance` with friends: outside the save, which the player
/// may share, so no account ID travels with it.
pub fn solo_record(
    root: &DataRoot,
    instance: crate::storage::paths::InstanceId,
    folder: &str,
) -> std::path::PathBuf {
    use sha2::Digest as _;
    let folder = hex::encode(sha2::Sha256::digest(folder.as_bytes()));
    root.path()
        .join("worlds")
        .join("solo-players")
        .join(format!("{instance}-{}.json", &folder[..32]))
}

/// Whether the folders of player files in a save the game may write in (the
/// player's own single-player save, `game` its game folder) hold no link that
/// would move files elsewhere.
pub fn plain_save(game: &Path, save: &Path) -> bool {
    let Ok(relative) = save.strip_prefix(game) else {
        return false;
    };
    PLAYER_FILES
        .iter()
        .all(|(dir, _)| crate::sandbox::plain_way(game, &relative.join(dir).join("x")))
}

/// [`admitted`] for any save: its player files in `save`, who played them in
/// `record`.
pub fn admitted_in(
    save: &Path,
    record: &Path,
    account: &str,
    nick: &Nick,
    now: i64,
) -> LauncherResult<Option<Nick>> {
    if !super::identity::valid_account(account) {
        return Err(LauncherError::invalid_input("This is not an account."));
    }
    let save = save.to_path_buf();
    let mut players = load(record);
    // Whoever else played under this nick keeps their files.
    let uuid = nick.offline_uuid();
    let others: Vec<(String, String)> = players
        .accounts
        .iter()
        .filter(|(other, (name, _))| {
            other.as_str() != account && Nick::parse(name).is_ok_and(|n| n.offline_uuid() == uuid)
        })
        .map(|(other, (name, _))| (other.clone(), name.clone()))
        .collect();
    for (other, name) in others {
        hold(&save, nick, &other)?;
        players.accounts.remove(&other);
        players.held.insert(other, (name, now));
    }
    let before = if let Some((name, _)) = players.held.remove(account) {
        restore(&save, nick, account, now)?;
        Nick::parse(&name).ok().filter(|before| before != nick)
    } else {
        let before = players
            .accounts
            .get(account)
            .and_then(|(name, _)| Nick::parse(name).ok())
            .filter(|before| before != nick);
        if let Some(before) = &before {
            migrate(&save, before, nick, now)?;
        }
        before
    };
    players
        .accounts
        .insert(account.to_owned(), (nick.as_str().to_owned(), now));
    for list in [&mut players.accounts, &mut players.held] {
        while list.len() > MAX_PLAYERS {
            let oldest = list
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(account, _)| account.clone());
            match oldest {
                Some(oldest) => list.remove(&oldest),
                None => break,
            };
        }
    }
    let json = serde_json::to_vec(&players)
        .map_err(|_| LauncherError::internal("Couldn’t save the world’s player list."))?;
    if let Some(parent) = record.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io(&e))?;
    }
    atomic::write(record, &json).map_err(|e| io(&e))?;
    Ok(before)
}

/// The name `account`'s files are held under, next to the server's own.
fn held_name(uuid: &str, suffix: &str, account: &str) -> String {
    format!("{uuid}{suffix}.held-{account}")
}

/// Sets the files under `nick` aside for `account`, which played them.
fn hold(save: &Path, nick: &Nick, account: &str) -> LauncherResult<()> {
    let uuid = nick.offline_uuid().hyphenated().to_string();
    for (dir, suffix) in PLAYER_FILES {
        let dir = save.join(dir);
        let source = dir.join(format!("{uuid}{suffix}"));
        if source.is_file() {
            std::fs::rename(&source, dir.join(held_name(&uuid, suffix, account)))
                .map_err(|e| io(&e))?;
        }
    }
    Ok(())
}

/// Brings `account`'s held files back under `nick`; whatever is there is
/// kept aside.
fn restore(save: &Path, nick: &Nick, account: &str, now: i64) -> LauncherResult<()> {
    let to = nick.offline_uuid().hyphenated().to_string();
    for (dir, suffix) in PLAYER_FILES {
        let dir = save.join(dir);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let tail = format!("{suffix}.held-{account}");
        let found = entries.flatten().find(|e| {
            e.file_name().to_str().is_some_and(|name| {
                name.strip_suffix(&tail)
                    .is_some_and(|uuid| uuid.len() == 36 && !uuid.contains('.'))
            })
        });
        let Some(found) = found else {
            continue;
        };
        let target = dir.join(format!("{to}{suffix}"));
        if target.exists() {
            let aside = dir.join(format!("{to}{suffix}.replaced-{now}"));
            std::fs::rename(&target, &aside).map_err(|e| io(&e))?;
        }
        std::fs::rename(found.path(), &target).map_err(|e| io(&e))?;
    }
    Ok(())
}

/// Moves the player files of `from` to `to` in the save directory `save`. A
/// file already there for `to` (someone who had that nick before) is kept
/// aside, never overwritten.
pub fn migrate(save: &Path, from: &Nick, to: &Nick, now: i64) -> LauncherResult<()> {
    let (from, to) = (
        from.offline_uuid().hyphenated().to_string(),
        to.offline_uuid().hyphenated().to_string(),
    );
    for (dir, suffix) in PLAYER_FILES {
        let dir = save.join(dir);
        let source = dir.join(format!("{from}{suffix}"));
        if !source.is_file() {
            continue;
        }
        let target = dir.join(format!("{to}{suffix}"));
        if target.exists() {
            let aside = dir.join(format!("{to}{suffix}.replaced-{now}"));
            std::fs::rename(&target, &aside).map_err(|e| io(&e))?;
        }
        std::fs::rename(&source, &target).map_err(|e| io(&e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nick(name: &str) -> Nick {
        Nick::parse(name).unwrap()
    }

    fn put(save: &Path, dir: &str, name: &str, body: &str) {
        std::fs::create_dir_all(save.join(dir)).unwrap();
        std::fs::write(save.join(dir).join(name), body).unwrap();
    }

    fn read(save: &Path, dir: &str, name: &str) -> Option<String> {
        std::fs::read_to_string(save.join(dir).join(name)).ok()
    }

    #[test]
    fn a_new_nick_takes_the_player_files_along() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let world = WorldId::generate();
        let save = root.world_server_dir(world).join("world");
        let (old, new) = (nick("Old_Name"), nick("New_Name"));
        let old_id = old.offline_uuid().hyphenated().to_string();
        let new_id = new.offline_uuid().hyphenated().to_string();
        put(&save, "playerdata", &format!("{old_id}.dat"), "inventory");
        put(&save, "stats", &format!("{old_id}.json"), "stats");
        // Someone held the new nick before: their file is kept aside.
        put(
            &save,
            "playerdata",
            &format!("{new_id}.dat"),
            "someone else",
        );

        let account = "0b9d0c1e-6a5c-4c8f-9a39-1f3c1a1b2c3d";
        assert_eq!(admitted(&root, world, account, &old, 100).unwrap(), None);
        assert_eq!(
            admitted(&root, world, account, &new, 200).unwrap(),
            Some(old.clone())
        );
        assert_eq!(
            read(&save, "playerdata", &format!("{new_id}.dat")).as_deref(),
            Some("inventory")
        );
        assert_eq!(
            read(&save, "stats", &format!("{new_id}.json")).as_deref(),
            Some("stats")
        );
        assert_eq!(
            read(&save, "playerdata", &format!("{new_id}.dat.replaced-200")).as_deref(),
            Some("someone else")
        );
        assert!(read(&save, "playerdata", &format!("{old_id}.dat")).is_none());
        // The same nick again moves nothing.
        assert_eq!(admitted(&root, world, account, &new, 300).unwrap(), None);
        assert_eq!(
            read(&save, "playerdata", &format!("{new_id}.dat")).as_deref(),
            Some("inventory")
        );
    }

    #[test]
    fn a_nick_given_up_takes_no_player_files_to_its_next_holder() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let world = WorldId::generate();
        let save = root.world_server_dir(world).join("world");
        let (old, new) = (nick("Old_Name"), nick("New_Name"));
        let old_id = old.offline_uuid().hyphenated().to_string();
        let new_id = new.offline_uuid().hyphenated().to_string();
        let (a, b) = (
            "0b9d0c1e-6a5c-4c8f-9a39-1f3c1a1b2c3d",
            "1c8e1d2f-7b6d-4d9a-8b4a-2a4d2b2c3d4e",
        );
        // A played as Old_Name, then renamed; B took Old_Name.
        put(&save, "playerdata", &format!("{old_id}.dat"), "A's things");
        put(
            &save,
            "advancements",
            &format!("{old_id}.json"),
            "A's progress",
        );
        admitted(&root, world, a, &old, 100).unwrap();
        assert_eq!(admitted(&root, world, b, &old, 200).unwrap(), None);
        assert!(read(&save, "playerdata", &format!("{old_id}.dat")).is_none());
        assert!(read(&save, "advancements", &format!("{old_id}.json")).is_none());
        // B plays and leaves something under Old_Name.
        put(&save, "playerdata", &format!("{old_id}.dat"), "B's things");
        // A comes back as New_Name: its own files, B's stay with B.
        assert_eq!(
            admitted(&root, world, a, &new, 300).unwrap(),
            Some(old.clone())
        );
        assert_eq!(
            read(&save, "playerdata", &format!("{new_id}.dat")).as_deref(),
            Some("A's things")
        );
        assert_eq!(
            read(&save, "advancements", &format!("{new_id}.json")).as_deref(),
            Some("A's progress")
        );
        assert_eq!(
            read(&save, "playerdata", &format!("{old_id}.dat")).as_deref(),
            Some("B's things")
        );
        // And B keeps them on its next visit.
        assert_eq!(admitted(&root, world, b, &old, 400).unwrap(), None);
        assert_eq!(
            read(&save, "playerdata", &format!("{old_id}.dat")).as_deref(),
            Some("B's things")
        );
    }

    #[test]
    fn junk_accounts_and_records_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let world = WorldId::generate();
        for account in ["", "../x", "a/b", &"a".repeat(65)] {
            assert!(admitted(&root, world, account, &nick("Notch"), 1).is_err());
        }
        std::fs::create_dir_all(root.world_dir(world)).unwrap();
        std::fs::write(file(&root, world), b"{\"accounts\": 5}").unwrap();
        // A damaged record is started again, not trusted.
        assert_eq!(
            admitted(&root, world, "abc", &nick("Notch"), 1).unwrap(),
            None
        );
    }

    #[test]
    fn a_new_nick_takes_the_files_of_a_26_1_save_along() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let world = WorldId::generate();
        let save = root.world_server_dir(world).join("world");
        let (old, new) = (nick("Old_Name"), nick("New_Name"));
        let old_id = old.offline_uuid().hyphenated().to_string();
        let new_id = new.offline_uuid().hyphenated().to_string();
        put(&save, "players/data", &format!("{old_id}.dat"), "inventory");
        put(
            &save,
            "players/data",
            &format!("{old_id}.dat_old"),
            "before",
        );
        put(
            &save,
            "players/advancements",
            &format!("{old_id}.json"),
            "done",
        );
        put(&save, "players/stats", &format!("{old_id}.json"), "stats");

        let account = "0b9d0c1e-6a5c-4c8f-9a39-1f3c1a1b2c3d";
        admitted(&root, world, account, &old, 100).unwrap();
        assert_eq!(
            admitted(&root, world, account, &new, 200).unwrap(),
            Some(old.clone())
        );
        for (dir, suffix, body) in [
            ("players/data", ".dat", "inventory"),
            ("players/data", ".dat_old", "before"),
            ("players/advancements", ".json", "done"),
            ("players/stats", ".json", "stats"),
        ] {
            assert_eq!(
                read(&save, dir, &format!("{new_id}{suffix}")).as_deref(),
                Some(body)
            );
            assert!(read(&save, dir, &format!("{old_id}{suffix}")).is_none());
        }
        // Nothing appears in the folders of older games.
        assert!(!save.join("playerdata").exists());
        assert!(!save.join("advancements").exists());
    }
}
