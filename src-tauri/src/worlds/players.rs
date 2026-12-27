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

/// Who played the world's player files: travels with the world in a handoff
/// and is kept with each backup, so files under a nick stay with the account
/// that played them wherever the world goes.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Players {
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

impl Players {
    /// Whether a record from elsewhere (another launcher's handoff) is one
    /// this launcher would write: accounts and nicks it takes, within bounds.
    pub fn sound(&self) -> bool {
        let fits = |list: &BTreeMap<String, (String, i64)>| {
            list.len() <= MAX_PLAYERS
                && list.iter().all(|(account, (nick, _))| {
                    super::identity::valid_account(account) && Nick::parse(nick).is_ok()
                })
        };
        fits(&self.accounts) && fits(&self.held)
    }

    /// The nick `account`'s files in the world are under now; none for an account
    /// that never played there or whose files are held aside.
    pub fn nick_of(&self, account: &str) -> Option<Nick> {
        if self.held.contains_key(account) {
            return None;
        }
        Nick::parse(&self.accounts.get(account)?.0).ok()
    }
}

/// The world's record of who played its files; none when there is none yet.
pub fn record(root: &DataRoot, world: WorldId) -> Option<Players> {
    let path = file(root, world);
    path.is_file().then(|| load(&path))
}

/// Writes a record that came with the world (a handoff), into `dir`, the
/// world's folder being put together.
pub fn write_record(dir: &Path, players: &Players) -> LauncherResult<()> {
    if !players.sound() {
        return Err(LauncherError::new(
            crate::error::ErrorCode::UnsupportedVersionMetadata,
            "The world handoff contains an invalid file entry.",
        ));
    }
    let json = serde_json::to_vec(players)
        .map_err(|_| LauncherError::internal("Couldn’t save the world’s player list."))?;
    atomic::write(&dir.join("players.json"), &json).map_err(|e| io(&e))
}

/// Where the record is kept for a backup of the world.
fn kept_for(root: &DataRoot, world: WorldId, backup: &str) -> Option<std::path::PathBuf> {
    let plain = !backup.is_empty()
        && backup.len() <= 128
        && backup
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| {
        root.world_dir(world)
            .join("players-kept")
            .join(format!("{backup}.json"))
    })
}

/// Keeps the record as it is now with `backup`, and forgets those of backups
/// no longer in `backups` (none when that list could not be read whole).
pub fn keep_with_backup(root: &DataRoot, world: WorldId, backup: &str, backups: Option<&[String]>) {
    if let (Some(players), Some(kept)) = (record(root, world), kept_for(root, world, backup))
        && let Ok(json) = serde_json::to_vec(&players)
    {
        if let Some(parent) = kept.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = atomic::write(&kept, &json);
    }
    let Some(backups) = backups else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(root.world_dir(world).join("players-kept")) else {
        return;
    };
    for entry in entries.flatten().take(10_000) {
        let name = entry.file_name();
        let id = name.to_str().and_then(|n| n.strip_suffix(".json"));
        if !id.is_some_and(|id| id == backup || backups.iter().any(|b| b == id)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Puts back the record kept with `backup`, as its save comes back; a backup
/// kept without one leaves the record as it is.
pub fn bring_back_with_backup(root: &DataRoot, world: WorldId, backup: &str) -> LauncherResult<()> {
    let Some(kept) = kept_for(root, world, backup) else {
        return Ok(());
    };
    if !kept.is_file() {
        return Ok(());
    }
    let players = load(&kept);
    let json = serde_json::to_vec(&players)
        .map_err(|_| LauncherError::internal("Couldn’t save the world’s player list."))?;
    atomic::write(&file(root, world), &json).map_err(|e| io(&e))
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
    let server = root.world_server_dir(world);
    admitted_in(
        &server,
        &server.join("world"),
        &file(root, world),
        account,
        nick,
        now,
    )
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

/// [`admitted`] for any save: its player files in `save`, a folder under `game`
/// (the folder the game or server may write in), who played them in `record`.
pub fn admitted_in(
    game: &Path,
    save: &Path,
    record: &Path,
    account: &str,
    nick: &Nick,
    now: i64,
) -> LauncherResult<Option<Nick>> {
    if !super::identity::valid_account(account) {
        return Err(LauncherError::invalid_input("This is not an account."));
    }
    // Two friends let in at once would each read the record, move files and
    // write it back, the second losing the first's entry: one admission at a
    // time (they are rare and quick).
    static ADMITTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ADMITTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let relative = save.strip_prefix(game).map_err(|_| not_plain())?;
    // Every folder of player files is opened before anything moves: a link on
    // the way refuses the whole admission, and nothing moved follows one.
    let mut folders = Vec::new();
    for (dir, suffix) in PLAYER_FILES {
        if let Some(folder) = Folder::open(game, &relative.join(dir))? {
            folders.push((folder, suffix));
        }
    }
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
        hold(&folders, nick, &other)?;
        players.accounts.remove(&other);
        players.held.insert(other, (name, now));
    }
    let before = if let Some((name, _)) = players.held.remove(account) {
        restore(&folders, nick, account, now)?;
        Nick::parse(&name).ok().filter(|before| before != nick)
    } else {
        let before = players
            .accounts
            .get(account)
            .and_then(|(name, _)| Nick::parse(name).ok())
            .filter(|before| before != nick);
        if let Some(before) = &before {
            migrate(&folders, before, nick, now)?;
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

fn not_plain() -> LauncherError {
    LauncherError::invalid_input("The world’s player files aren’t in a regular folder.")
}

/// A folder of player files in a save the game or server may write in,
/// opened once from the folder above the save down, through no link. On Unix
/// every check and move happens inside the folder as it was opened, so a link
/// swapped in for it or a folder above it meanwhile is never followed.
pub(crate) struct Folder {
    #[cfg(unix)]
    fd: std::os::fd::OwnedFd,
    #[cfg(not(unix))]
    path: std::path::PathBuf,
    /// The folder held open for the whole admission: it cannot be renamed or
    /// swapped for a junction meanwhile, nor can a folder above it.
    #[cfg(windows)]
    held: std::fs::File,
}

/// The folder and the suffix of the player files kept in it.
type Folders = [(Folder, &'static str)];

impl Folder {
    /// `relative` under `base`; none when it is not there yet, an error for a
    /// link or a file on the way.
    #[cfg(unix)]
    pub(crate) fn open(base: &Path, relative: &Path) -> LauncherResult<Option<Self>> {
        use rustix::fs::{Mode, OFlags};
        use rustix::io::Errno;
        const DIR: OFlags = OFlags::RDONLY
            .union(OFlags::DIRECTORY)
            .union(OFlags::NOFOLLOW)
            .union(OFlags::CLOEXEC);
        let failed = |e: Errno| match e {
            Errno::NOENT => Ok(None),
            Errno::LOOP | Errno::NOTDIR => Err(not_plain()),
            e => Err(io(&e.into())),
        };
        let mut at = match rustix::fs::open(base, DIR, Mode::empty()) {
            Ok(at) => at,
            Err(e) => return failed(e),
        };
        for part in relative.components() {
            let std::path::Component::Normal(part) = part else {
                return Err(not_plain());
            };
            at = match rustix::fs::openat(&at, part, DIR, Mode::empty()) {
                Ok(next) => next,
                Err(e) => return failed(e),
            };
        }
        Ok(Some(Self { fd: at }))
    }

    #[cfg(not(unix))]
    pub(crate) fn open(base: &Path, relative: &Path) -> LauncherResult<Option<Self>> {
        if !crate::sandbox::plain_way(base, &relative.join("x")) {
            return Err(not_plain());
        }
        let path = base.join(relative);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(not_plain()),
            Err(_) => return Ok(None),
        }
        #[cfg(windows)]
        {
            let held = crate::storage::plain::hold_folder(&path).map_err(|_| not_plain())?;
            // Held where it was checked: no junction on the way from `base`.
            let expected = std::fs::canonicalize(base)
                .map(|b| relative.components().fold(b, |at, part| at.join(part)));
            let in_place = game_sandbox::windows::final_path(&held)
                .zip(expected.ok())
                .is_some_and(|(now, expected)| {
                    now.as_os_str().eq_ignore_ascii_case(expected.as_os_str())
                });
            if !in_place {
                return Err(not_plain());
            }
            Ok(Some(Self { path, held }))
        }
        #[cfg(not(windows))]
        Ok(Some(Self { path }))
    }

    /// Whether `name` here is a plain file.
    pub(crate) fn is_file(&self, name: &str) -> bool {
        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, FileType};
            rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW)
                .is_ok_and(|s| FileType::from_raw_mode(s.st_mode) == FileType::RegularFile)
        }
        #[cfg(not(unix))]
        {
            std::fs::symlink_metadata(self.path.join(name)).is_ok_and(|m| m.is_file())
        }
    }

    /// Whether anything is at `name` here, a link too.
    pub(crate) fn exists(&self, name: &str) -> bool {
        #[cfg(unix)]
        {
            rustix::fs::statat(&self.fd, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW).is_ok()
        }
        #[cfg(not(unix))]
        {
            std::fs::symlink_metadata(self.path.join(name)).is_ok()
        }
    }

    /// When the plain file `name` here was last written; none for anything else.
    pub(crate) fn modified(&self, name: &str) -> Option<std::time::SystemTime> {
        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, FileType};
            let stat = rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
            if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                return None;
            }
            let seconds = u64::try_from(stat.st_mtime).ok()?;
            let nanos = u32::try_from(stat.st_mtime_nsec).unwrap_or(0);
            std::time::UNIX_EPOCH.checked_add(std::time::Duration::new(seconds, nanos))
        }
        #[cfg(not(unix))]
        {
            std::fs::symlink_metadata(self.path.join(name))
                .ok()
                .filter(std::fs::Metadata::is_file)?
                .modified()
                .ok()
        }
    }

    fn rename(&self, from: &str, to: &str) -> LauncherResult<()> {
        self.rename_as(from, to, io)
    }

    /// Renames `from` here to `to`, a failure told by `io`.
    pub(crate) fn rename_as(
        &self,
        from: &str,
        to: &str,
        io: fn(&std::io::Error) -> LauncherError,
    ) -> LauncherResult<()> {
        #[cfg(unix)]
        {
            rustix::fs::renameat(&self.fd, from, &self.fd, to).map_err(|e| io(&e.into()))
        }
        // By the file's handle, to the held folder's own path: never into the
        // target of a junction swapped in on the way.
        #[cfg(windows)]
        {
            let file = crate::storage::plain::open_to_move(&self.held, &self.path, from)
                .map_err(|e| io(&e))?;
            let folder = game_sandbox::windows::final_path(&self.held).ok_or_else(not_plain)?;
            game_sandbox::windows::rename_to(&file, &folder.join(to)).map_err(|e| io(&e))
        }
        #[cfg(not(any(unix, windows)))]
        {
            std::fs::rename(self.path.join(from), self.path.join(to)).map_err(|e| io(&e))
        }
    }

    /// The names here that are text.
    fn names(&self) -> Vec<String> {
        #[cfg(unix)]
        {
            let Ok(dir) = rustix::fs::Dir::read_from(&self.fd) else {
                return Vec::new();
            };
            dir.flatten()
                .filter_map(|e| e.file_name().to_str().ok().map(str::to_owned))
                .collect()
        }
        #[cfg(not(unix))]
        {
            let Ok(entries) = std::fs::read_dir(&self.path) else {
                return Vec::new();
            };
            entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        }
    }
}

/// The name `account`'s files are held under, next to the server's own.
fn held_name(uuid: &str, suffix: &str, account: &str) -> String {
    format!("{uuid}{suffix}.held-{account}")
}

/// Sets the files under `nick` aside for `account`, which played them.
fn hold(folders: &Folders, nick: &Nick, account: &str) -> LauncherResult<()> {
    let uuid = nick.offline_uuid().hyphenated().to_string();
    for (folder, suffix) in folders {
        let source = format!("{uuid}{suffix}");
        if folder.is_file(&source) {
            folder.rename(&source, &held_name(&uuid, suffix, account))?;
        }
    }
    Ok(())
}

/// Brings `account`'s held files back under `nick`; whatever is there is
/// kept aside.
fn restore(folders: &Folders, nick: &Nick, account: &str, now: i64) -> LauncherResult<()> {
    let to = nick.offline_uuid().hyphenated().to_string();
    for (folder, suffix) in folders {
        let tail = format!("{suffix}.held-{account}");
        let found = folder.names().into_iter().find(|name| {
            name.strip_suffix(&tail)
                .is_some_and(|uuid| uuid.len() == 36 && !uuid.contains('.'))
        });
        let Some(found) = found else {
            continue;
        };
        let target = format!("{to}{suffix}");
        if folder.exists(&target) {
            folder.rename(&target, &format!("{to}{suffix}.replaced-{now}"))?;
        }
        folder.rename(&found, &target)?;
    }
    Ok(())
}

/// Moves the player files of `from` to `to` in the save's `folders`. A file
/// already there for `to` (someone who had that nick before) is kept aside,
/// never overwritten.
fn migrate(folders: &Folders, from: &Nick, to: &Nick, now: i64) -> LauncherResult<()> {
    let (from, to) = (
        from.offline_uuid().hyphenated().to_string(),
        to.offline_uuid().hyphenated().to_string(),
    );
    for (folder, suffix) in folders {
        let source = format!("{from}{suffix}");
        if !folder.is_file(&source) {
            continue;
        }
        let target = format!("{to}{suffix}");
        if folder.exists(&target) {
            folder.rename(&target, &format!("{to}{suffix}.replaced-{now}"))?;
        }
        folder.rename(&source, &target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nick(name: &str) -> Nick {
        Nick::parse(name).unwrap()
    }

    /// A hosted world's server in the sandbox may link its save or a player
    /// folder elsewhere: nothing there is moved.
    #[cfg(unix)]
    #[test]
    fn a_linked_save_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let old = nick("OldNick").offline_uuid().hyphenated().to_string();
        put(outside.path(), "playerdata", &format!("{old}.dat"), "old");
        for linked in ["world", "world/playerdata"] {
            let world = WorldId::generate();
            let server = root.world_server_dir(world);
            std::fs::create_dir_all(server.join("world")).unwrap();
            let target = if linked == "world" {
                outside.path().to_path_buf()
            } else {
                outside.path().join("playerdata")
            };
            std::os::unix::fs::symlink(&target, server.join(linked)).unwrap_or_else(|_| {
                std::fs::remove_dir(server.join(linked)).unwrap();
                std::os::unix::fs::symlink(&target, server.join(linked)).unwrap();
            });
            assert!(admitted(&root, world, "acc-1", &nick("OldNick"), 1).is_err());
            assert!(admitted(&root, world, "acc-1", &nick("NewNick"), 2).is_err());
            assert_eq!(
                read(outside.path(), "playerdata", &format!("{old}.dat")).as_deref(),
                Some("old"),
                "{linked}"
            );
        }
    }

    /// A folder swapped for a link after it was opened: the move stays in the
    /// folder as it was opened, and nothing outside is renamed.
    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_for_a_link_after_it_was_opened_moves_nothing_outside() {
        let dir = tempfile::tempdir().unwrap();
        let server = dir.path().join("server");
        let outside = dir.path().join("outside");
        put(&server, "world/playerdata", "a.dat", "ours");
        put(&outside, "", "a.dat", "theirs");
        let folder = Folder::open(&server, Path::new("world/playerdata"))
            .unwrap()
            .unwrap();
        std::fs::rename(server.join("world"), dir.path().join("moved")).unwrap();
        std::fs::create_dir(server.join("world")).unwrap();
        std::os::unix::fs::symlink(&outside, server.join("world/playerdata")).unwrap();
        assert!(folder.is_file("a.dat"));
        folder.rename("a.dat", "b.dat").unwrap();
        assert_eq!(read(&outside, "", "a.dat").as_deref(), Some("theirs"));
        assert!(read(&outside, "", "b.dat").is_none());
        assert_eq!(
            read(&dir.path().join("moved"), "playerdata", "b.dat").as_deref(),
            Some("ours")
        );
        // Opened again now, the link refuses it.
        assert!(Folder::open(&server, Path::new("world/playerdata")).is_err());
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
