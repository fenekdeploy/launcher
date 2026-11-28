//! Progress left under another nick. The game keeps a player's
//! advancements and statistics by UUID, and a nick without a Minecraft
//! account has a UUID made from the nick: after a change of nick the game
//! starts both afresh, while the inventory stays (in `level.dat`, or since
//! 26.1 under the world's own single-player UUID). When the
//! world has no files of the current player but has those of a nick this
//! launcher knows, the page offers to move them over; nothing moves without
//! that press, a file of the current player is never replaced, and the
//! caller backs the world up first and holds the installation's permit.

use std::fs;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::error::{LauncherError, LauncherResult};

/// The folders of a single-player world that hold a file per player.
const PER_PLAYER: [&str; 2] = ["advancements", "stats"];

/// Where those folders are: under `players/` since 26.1, in the save itself
/// before. A save has one layout; the game moves an older one when it opens it.
fn players(save: &Path) -> PathBuf {
    let newer = save.join("players");
    if fs::symlink_metadata(newer.join("advancements")).is_ok_and(|m| m.is_dir()) {
        newer
    } else {
        save.to_path_buf()
    }
}

fn file(save: &Path, dir: &str, uuid: &Uuid) -> PathBuf {
    players(save)
        .join(dir)
        .join(format!("{}.json", uuid.hyphenated()))
}

fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// A known player (by UUID, with their name) whose advancements are in the
/// world while `player` has neither advancements nor statistics there; the
/// one who played last when several did.
pub fn other_player<'a>(
    save: &Path,
    player: &Uuid,
    known: &'a [(Uuid, String)],
) -> Option<&'a (Uuid, String)> {
    let has_own = PER_PLAYER
        .iter()
        .any(|dir| fs::symlink_metadata(file(save, dir, player)).is_ok());
    if has_own {
        return None;
    }
    known
        .iter()
        .filter(|(uuid, _)| uuid != player)
        .filter_map(|entry| {
            let path = file(save, "advancements", &entry.0);
            let meta = fs::symlink_metadata(&path)
                .ok()
                .filter(fs::Metadata::is_file)?;
            Some((meta.modified().ok(), entry))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, entry)| entry)
}

fn io(error: &std::io::Error) -> LauncherError {
    LauncherError::from_io(error, "Moving the advancements")
}

/// Moves the advancements and statistics of `from` to `to` in a save. Refused
/// when `to` has either already or `from` has no advancements; a file that
/// is not a plain one is never touched. All or nothing.
pub fn move_player(save: &Path, from: &Uuid, to: &Uuid) -> LauncherResult<()> {
    if from == to || !is_file(&file(save, "advancements", from)) {
        return Err(LauncherError::invalid_input(
            "There’s nothing to move in this world.",
        ));
    }
    let mut moves = Vec::new();
    for dir in PER_PLAYER {
        let (source, target) = (file(save, dir, from), file(save, dir, to));
        if fs::symlink_metadata(&target).is_ok() {
            return Err(LauncherError::invalid_input(
                "This nick already has its own advancements in this world.",
            ));
        }
        match fs::symlink_metadata(&source) {
            Ok(meta) if meta.is_file() => moves.push((source, target)),
            Ok(_) => {
                return Err(LauncherError::invalid_input(
                    "There’s nothing to move in this world.",
                ));
            }
            Err(_) => {}
        }
    }
    let mut done: Vec<&(PathBuf, PathBuf)> = Vec::new();
    for pair in &moves {
        if let Err(error) = crate::storage::atomic::rename(&pair.0, &pair.1) {
            for (source, target) in done.into_iter().rev() {
                let _ = crate::storage::atomic::rename(target, source);
            }
            return Err(io(&error));
        }
        done.push(pair);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(save: &Path, dir: &str, uuid: &Uuid, body: &str) {
        fs::create_dir_all(save.join(dir)).unwrap();
        fs::write(
            save.join(dir).join(format!("{}.json", uuid.hyphenated())),
            body,
        )
        .unwrap();
    }

    #[test]
    fn a_known_nicks_files_are_offered_and_moved_whole() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path();
        let (steve, alex, stranger) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let known = vec![(steve, "Steve".to_owned()), (alex, "Alex".to_owned())];
        assert_eq!(other_player(save, &alex, &known), None);
        put(save, "advancements", &stranger, "{}");
        assert_eq!(other_player(save, &alex, &known), None, "only known nicks");
        put(save, "advancements", &steve, "adv");
        put(save, "stats", &steve, "stats");
        assert_eq!(
            other_player(save, &alex, &known).map(|k| k.1.as_str()),
            Some("Steve")
        );
        move_player(save, &steve, &alex).unwrap();
        assert_eq!(
            fs::read_to_string(file(save, "advancements", &alex)).unwrap(),
            "adv"
        );
        assert_eq!(
            fs::read_to_string(file(save, "stats", &alex)).unwrap(),
            "stats"
        );
        assert!(!file(save, "advancements", &steve).exists());
        assert_eq!(other_player(save, &alex, &known), None);
        // Back again is refused for nothing is there.
        assert!(move_player(save, &steve, &alex).is_err());
    }

    #[test]
    fn the_players_own_files_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path();
        let (steve, alex) = (Uuid::new_v4(), Uuid::new_v4());
        let known = vec![(steve, "Steve".to_owned())];
        put(save, "advancements", &steve, "old");
        put(save, "stats", &alex, "mine");
        assert_eq!(other_player(save, &alex, &known), None);
        assert!(move_player(save, &steve, &alex).is_err());
        assert_eq!(
            fs::read_to_string(file(save, "advancements", &steve)).unwrap(),
            "old"
        );
        assert_eq!(
            fs::read_to_string(file(save, "stats", &alex)).unwrap(),
            "mine"
        );
        assert!(move_player(save, &steve, &steve).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_neither_offered_nor_moved() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("save");
        let (steve, alex) = (Uuid::new_v4(), Uuid::new_v4());
        fs::create_dir_all(save.join("advancements")).unwrap();
        fs::write(dir.path().join("x"), "outside").unwrap();
        std::os::unix::fs::symlink(dir.path().join("x"), file(&save, "advancements", &steve))
            .unwrap();
        let known = vec![(steve, "Steve".to_owned())];
        assert_eq!(other_player(&save, &alex, &known), None);
        assert!(move_player(&save, &steve, &alex).is_err());
        put(&save, "stats", &Uuid::nil(), "");
        fs::remove_file(file(&save, "advancements", &steve)).unwrap();
        put(&save, "advancements", &steve, "adv");
        std::os::unix::fs::symlink(dir.path().join("x"), file(&save, "stats", &steve)).unwrap();
        assert!(
            move_player(&save, &steve, &alex).is_err(),
            "a linked stats file"
        );
        assert!(
            file(&save, "advancements", &steve).exists(),
            "nothing moved"
        );
    }

    #[test]
    fn a_26_1_saves_files_are_found_and_moved_under_players() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path();
        let (steve, alex) = (Uuid::new_v4(), Uuid::new_v4());
        let known = vec![(steve, "Steve".to_owned()), (alex, "Alex".to_owned())];
        put(save, "players/advancements", &steve, "adv");
        put(save, "players/stats", &steve, "stats");
        assert_eq!(
            other_player(save, &alex, &known).map(|k| k.1.as_str()),
            Some("Steve")
        );
        move_player(save, &steve, &alex).unwrap();
        let moved = |dir: &str| {
            fs::read_to_string(save.join(dir).join(format!("{}.json", alex.hyphenated()))).ok()
        };
        assert_eq!(moved("players/advancements").as_deref(), Some("adv"));
        assert_eq!(moved("players/stats").as_deref(), Some("stats"));
        assert!(!save.join("advancements").exists() && !save.join("stats").exists());
        assert_eq!(other_player(save, &alex, &known), None);
    }
}
