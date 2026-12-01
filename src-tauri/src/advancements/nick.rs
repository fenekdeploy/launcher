//! Progress left under another nick. The game keeps a player's
//! advancements and statistics by UUID, and a nick without a Minecraft
//! account has a UUID made from the nick: after a change of nick the game
//! starts both afresh, while the inventory stays (in `level.dat`, or since
//! 26.1 under the world's own single-player UUID). When the
//! world has no files of the current player but has those of a nick this
//! launcher knows, the page offers to move them over; nothing moves without
//! that press, a file of the current player is never replaced, and the
//! caller backs the world up first and holds the installation's permit.

use std::path::Path;

use uuid::Uuid;

use crate::error::{LauncherError, LauncherResult};
use crate::worlds::players::Folder;

/// The folders of a single-player world that hold a file per player.
const PER_PLAYER: [&str; 2] = ["advancements", "stats"];

/// `relative` in the world folder `save`, opened from two folders above it
/// through no link: the game owns the save and may leave a link or a
/// junction for any folder in it.
fn open(save: &Path, relative: &str) -> LauncherResult<Option<Folder>> {
    let (base, relative) = crate::worlds::saves::from_above(save, Path::new(relative))
        .map_err(|_| LauncherError::invalid_input("This folder isn’t a Minecraft world."))?;
    Folder::open(base, &relative)
}

/// The folders of [`PER_PLAYER`], those there are: under `players/` since
/// 26.1, in the save itself before. A save has one layout; the game moves an
/// older one when it opens it. An error for a link on the way.
fn folders(save: &Path) -> LauncherResult<[Option<Folder>; 2]> {
    if let Some(newer) = open(save, "players/advancements")? {
        return Ok([Some(newer), open(save, "players/stats")?]);
    }
    Ok([open(save, PER_PLAYER[0])?, open(save, PER_PLAYER[1])?])
}

fn name(uuid: &Uuid) -> String {
    format!("{}.json", uuid.hyphenated())
}

/// A known player (by UUID, with their name) whose advancements are in the
/// world while `player` has neither advancements nor statistics there; the
/// one who played last when several did.
pub fn other_player<'a>(
    save: &Path,
    player: &Uuid,
    known: &'a [(Uuid, String)],
) -> Option<&'a (Uuid, String)> {
    let [advancements, stats] = folders(save).ok()?;
    let own = name(player);
    if [&advancements, &stats]
        .into_iter()
        .flatten()
        .any(|folder| folder.exists(&own))
    {
        return None;
    }
    let advancements = advancements?;
    known
        .iter()
        .filter(|(uuid, _)| uuid != player)
        .filter_map(|entry| {
            let file = name(&entry.0);
            advancements
                .is_file(&file)
                .then(|| (advancements.modified(&file), entry))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, entry)| entry)
}

fn io(error: &std::io::Error) -> LauncherError {
    LauncherError::from_io(error, "Moving the advancements")
}

fn nothing() -> LauncherError {
    LauncherError::invalid_input("There’s nothing to move in this world.")
}

/// Moves the advancements and statistics of `from` to `to` in a save. Refused
/// when `to` has either already or `from` has no advancements; a file that
/// is not a plain one is never touched, nor a folder reached through a link.
/// Every move happens inside the folder as it was opened. All or nothing.
pub fn move_player(save: &Path, from: &Uuid, to: &Uuid) -> LauncherResult<()> {
    let [advancements, stats] = folders(save)?;
    let (source, target) = (name(from), name(to));
    let advancements = advancements.ok_or_else(nothing)?;
    if from == to || !advancements.is_file(&source) {
        return Err(nothing());
    }
    let mut moves = Vec::new();
    for folder in [Some(&advancements), stats.as_ref()].into_iter().flatten() {
        if folder.exists(&target) {
            return Err(LauncherError::invalid_input(
                "This nick already has its own advancements in this world.",
            ));
        }
        if folder.is_file(&source) {
            moves.push(folder);
        } else if folder.exists(&source) {
            return Err(nothing());
        }
    }
    let mut done: Vec<&Folder> = Vec::new();
    for folder in moves {
        if let Err(error) = folder.rename_as(&source, &target, io) {
            for moved in done.into_iter().rev() {
                let _ = moved.rename_as(&target, &source, io);
            }
            return Err(error);
        }
        done.push(folder);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A world under `saves/` of a fresh game folder.
    fn world(dir: &tempfile::TempDir) -> PathBuf {
        let save = dir.path().join("saves").join("world");
        fs::create_dir_all(&save).unwrap();
        save
    }

    fn file(save: &Path, dir: &str, uuid: &Uuid) -> PathBuf {
        let newer = save.join("players");
        let at = if newer.join("advancements").is_dir() {
            newer
        } else {
            save.to_path_buf()
        };
        at.join(dir).join(name(uuid))
    }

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
        let save = &world(&dir);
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
        let save = &world(&dir);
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
        let save = world(&dir);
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
        let save = &world(&dir);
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

    /// A linked `advancements`, `stats` or `players` folder is neither offered
    /// nor moved in: the files it leads to keep their names.
    #[cfg(unix)]
    #[test]
    fn linked_folders_are_neither_offered_nor_moved() {
        let dir = tempfile::tempdir().unwrap();
        let save = world(&dir);
        let (steve, alex) = (Uuid::new_v4(), Uuid::new_v4());
        let known = vec![(steve, "Steve".to_owned())];
        let outside = dir.path().join("outside");
        put(&outside, "advancements", &steve, "adv");
        put(&outside, "stats", &steve, "stats");
        let kept = || {
            ["advancements", "stats"]
                .iter()
                .all(|d| outside.join(d).join(name(&steve)).is_file())
                && !outside.join("advancements").join(name(&alex)).exists()
                && !outside.join("stats").join(name(&alex)).exists()
        };
        let link = |from: &Path, to: &Path| std::os::unix::fs::symlink(from, to).unwrap();

        link(&outside.join("advancements"), &save.join("advancements"));
        link(&outside.join("stats"), &save.join("stats"));
        assert_eq!(other_player(&save, &alex, &known), None);
        assert!(move_player(&save, &steve, &alex).is_err());
        assert!(kept(), "linked folders in the save");

        // Only stats linked: nothing moves, the advancements neither.
        fs::remove_file(save.join("advancements")).unwrap();
        put(&save, "advancements", &steve, "own");
        assert!(move_player(&save, &steve, &alex).is_err());
        assert!(save.join("advancements").join(name(&steve)).is_file());
        assert!(kept(), "a linked stats folder");

        // The newer layout under a linked `players`.
        fs::remove_dir_all(save.join("advancements")).unwrap();
        fs::remove_file(save.join("stats")).unwrap();
        link(&outside, &save.join("players"));
        assert_eq!(other_player(&save, &alex, &known), None);
        assert!(move_player(&save, &steve, &alex).is_err());
        assert!(kept(), "a linked players folder");
    }
}
