//! A friend's own file the catalog still checks (stage 2, the security
//! thread's conditions). It is installed only on a computer whose sandbox
//! closes the network too, never on a phone and never while the parental
//! switch is on; the installation that has it plays only walled off: the
//! sandbox on and "No network", whatever the player chose, and a start that
//! cannot have both does not happen. Each start asks the file's code again:
//! released, it plays as any file; blocked or removed, it is deleted and the
//! player told; with no answer (offline), it stays walled off.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::{DataRoot, InstanceId};

/// Whether an installation plays walled off: it has a held own file, or had one and
/// what the game may have written meanwhile is not taken out yet ([`settle`]).
pub fn in_installation(root: &DataRoot, id: InstanceId) -> bool {
    let lock = super::content::load_lock(root, id);
    lock.walled.is_some() || lock.items.iter().any(|i| i.held_code.is_some())
}

/// The mod files looked at in one installation, and the largest one read.
const MAX_PRINTED: usize = 5000;
const MAX_PRINTED_FILE: u64 = 1024 * 1024 * 1024;

/// A mod file found under the game folder.
struct Found {
    /// Its path under the game folder, as the disk has it.
    at: PathBuf,
    /// The same as text, for the content record.
    name: String,
    /// Its SHA-256, empty when it is too large or was not read; of a link, where it leads.
    sha: String,
}

/// What the loaders read as mods now: files and links in `mods/` and `coremods/` and in
/// every folder below (Quilt reads them all, old Forge takes a folder of classes for a
/// mod). `false` when there was more than is looked at. A folder that cannot be read is
/// an error: what it holds is not known.
fn mod_files(game: &Path) -> std::io::Result<(Vec<Found>, bool)> {
    let mut found = Vec::new();
    let mut folders = vec![
        (PathBuf::from("mods"), "mods".to_owned()),
        (PathBuf::from("coremods"), "coremods".to_owned()),
    ];
    let mut looked = 0;
    while let Some((folder, folder_name)) = folders.pop() {
        looked += 1;
        if looked > MAX_PRINTED {
            return Ok((found, false));
        }
        let entries = match std::fs::read_dir(game.join(&folder)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            if found.len() >= MAX_PRINTED {
                return Ok((found, false));
            }
            let meta = match std::fs::symlink_metadata(entry.path()) {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            let file = entry.file_name();
            // A name that is no Unicode text still names a file the loader opens.
            let file_name = file.to_str().map_or_else(
                || {
                    let bytes = hex::encode(file.as_encoded_bytes());
                    format!("{bytes}-{}", file.to_string_lossy())
                },
                str::to_owned,
            );
            let at = folder.join(&file);
            let name = format!("{folder_name}/{file_name}");
            let sha = if meta.is_symlink() {
                match link_print(&entry.path(), &file_name) {
                    Some(link) => link,
                    None => continue,
                }
            } else if meta.is_dir() {
                folders.push((at, name));
                continue;
            } else if meta.is_file() && mod_file(&file_name) {
                // A file too large or not read stays unknown, and goes as unknown.
                super::pack::sha256_in(game, &at, MAX_PRINTED_FILE).unwrap_or_default()
            } else {
                continue;
            };
            found.push(Found { at, name, sha });
        }
    }
    Ok((found, true))
}

/// [`mod_files`] by name, with their SHA-256: what was there before a held file came in.
pub(crate) fn mods_print(game: &Path) -> std::io::Result<BTreeMap<String, String>> {
    let (found, _) = mod_files(game)?;
    Ok(found.into_iter().map(|f| (f.name, f.sha)).collect())
}

/// What a link among the mods is told by, as a loader follows it; `None` for one no
/// loader reads: to a file that is no mod.
fn link_print(path: &Path, name: &str) -> Option<String> {
    let there = std::fs::metadata(path).ok();
    if !(mod_file(name) || there.as_ref().is_some_and(std::fs::Metadata::is_dir)) {
        return None;
    }
    let to = std::fs::read_link(path).unwrap_or_default();
    // Never a pipe or a device, which would be read for ever.
    let sha = there
        .filter(|m| m.is_file() && m.len() <= MAX_PRINTED_FILE)
        .and_then(|_| super::pack::hashes_of(path).ok())
        .map_or_else(String::new, |(_, _, sha256)| sha256);
    Some(format!("link:{}:{sha}", to.to_string_lossy()))
}

/// Takes one of [`mod_files`] out; of a link, the link alone.
fn take_out(game: &Path, relative: &Path) -> std::io::Result<()> {
    let path = game.join(relative);
    let link = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink());
    if link && crate::sandbox::plain_way(game, relative) {
        return remove_link(&path);
    }
    crate::storage::plain::remove(game, relative).map(|_| ())
}

/// On Windows a link to a folder goes as a folder does.
fn remove_link(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
}

/// What the loaders keep between starts and make again when it is not there.
const LOADER_CACHES: &[&[&str]] = &[&[".fabric"], &[".cache", "quilt_loader"]];

/// Deletes [`LOADER_CACHES`] of the game folder; a link on the way goes alone.
fn clear_loader_caches(game: &Path) -> std::io::Result<()> {
    for cache in LOADER_CACHES {
        let mut at = game.to_path_buf();
        for (i, part) in cache.iter().enumerate() {
            at.push(part);
            let meta = match std::fs::symlink_metadata(&at) {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) => return Err(e),
            };
            if meta.is_symlink() {
                remove_link(&at)?;
                break;
            }
            if i + 1 < cache.len() {
                continue;
            }
            if meta.is_dir() {
                std::fs::remove_dir_all(&at)?;
            } else {
                std::fs::remove_file(&at)?;
            }
        }
    }
    Ok(())
}

/// A file the game loads as a mod or as a part of one, turned off or not.
fn mod_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let name = name.trim_end_matches(super::content::DISABLED);
    [".jar", ".zip", ".litemod", ".class"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// Once no held file is left, takes out of the mods' folder what was not there before
/// the first came in and is not a file the launcher put there since (the content
/// record, the pack): a held mod may have added or changed files while it played.
/// The installation plays walled off until it is done. Returns the names taken out.
pub fn settle(root: &DataRoot, id: InstanceId) -> LauncherResult<Vec<String>> {
    let mut lock = super::content::load_lock(root, id);
    let Some(before) = lock.walled.clone() else {
        return Ok(Vec::new());
    };
    if lock.items.iter().any(|i| i.held_code.is_some()) {
        return Ok(Vec::new());
    }
    let game = root.game_dir(id);
    let on = super::content::enabled_form;
    let known_sha: HashSet<&str> = lock
        .items
        .iter()
        .map(|i| i.sha256.as_str())
        .chain(lock.pack.iter().flat_map(|p| {
            p.files
                .iter()
                .chain(p.overrides.iter())
                .map(|e| e.sha256.as_str())
        }))
        .collect();
    let was = |path: &str, sha: &str| {
        !sha.is_empty() && before.iter().any(|(p, s)| on(p) == on(path) && s == sha)
    };
    let failed = |e: std::io::Error| LauncherError::from_io(&e, "Deleting the file");
    let mut taken = Vec::new();
    loop {
        let (found, whole) = mod_files(&game).map_err(failed)?;
        let before_these = taken.len();
        for Found { at, name, sha } in found {
            if was(&name, &sha) || (!sha.is_empty() && known_sha.contains(sha.as_str())) {
                continue;
            }
            take_out(&game, &at).map_err(failed)?;
            taken.push(name.rsplit('/').next().unwrap_or(&name).to_owned());
        }
        if whole {
            break;
        }
        // Not all of the files were looked at: once more after these are out.
        if taken.len() == before_these {
            return Err(failed(std::io::Error::other("too many mod files")));
        }
    }
    clear_loader_caches(&game).map_err(failed)?;
    lock.walled = None;
    lock.walled_for.clear();
    super::content::save_lock(root, id, &lock)?;
    Ok(taken)
}

/// The sandbox an installation's game starts in: walled off without the network
/// while it has a held file.
pub fn forced(record: crate::sandbox::Record, held: bool) -> crate::sandbox::Record {
    if held {
        crate::sandbox::Record {
            on: true,
            offline: true,
        }
    } else {
        record
    }
}

/// Whether a start with a held file may go on: closed in whole, the network closed
/// too. Linux's files-only sandbox leaves the session's sockets open, so it is not.
pub fn walled(applied: crate::sandbox::Applied) -> bool {
    applied == crate::sandbox::Applied::Closed { offline: true }
}

pub fn not_walled() -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "A friend’s mod here is still being checked, so the game starts only in the sandbox without the internet, and this computer can’t do that right now.",
    )
}

/// Whether a held file may be installed on this computer now.
pub fn may_install(parental_on: bool) -> LauncherResult<()> {
    if !crate::sandbox::OFFERED {
        return Err(LauncherError::invalid_input(
            "This file is still being checked. Try again in a few minutes.",
        ));
    }
    if parental_on {
        return Err(LauncherError::invalid_input(
            "Parental controls are on, so this file waits until its check is done.",
        ));
    }
    if crate::sandbox::support() != crate::sandbox::Support::Full {
        return Err(LauncherError::invalid_input(
            "This file is still being checked, and this computer’s sandbox can’t turn off the internet for it. Try again once the check is done.",
        ));
    }
    Ok(())
}

/// What the catalog says of one held file now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Now {
    /// Let go with the same bytes: it plays as any file.
    Released,
    /// Still checked, or no answer: it stays walled off.
    Held,
    /// Blocked or removed: it goes.
    Gone,
}

/// Applies the catalog's answers to an installation's held files: a released one
/// loses its mark, a gone one is deleted with its lock entry. Returns the titles
/// deleted, for the player.
pub fn apply(
    root: &DataRoot,
    id: InstanceId,
    answers: &[(String, Now)],
) -> LauncherResult<Vec<String>> {
    let mut lock = super::content::load_lock(root, id);
    let game = root.game_dir(id);
    let mut removed = Vec::new();
    let mut changed = false;
    let mut stuck: Option<std::io::Error> = None;
    // Of the held files that played behind the wall, those never let go.
    let mut waits_for = lock.walled_for.clone();
    lock.items.retain_mut(|item| {
        let Some(code) = item.held_code.clone() else {
            return true;
        };
        match answers.iter().find(|(c, _)| *c == code).map(|(_, n)| n) {
            Some(Now::Released) => {
                item.held_code = None;
                waits_for.retain(|sha| *sha != item.sha256);
                changed = true;
                true
            }
            Some(Now::Gone) => {
                // The mark goes only with the file: one that could not be deleted
                // stays held, and the start stops.
                let mut kept = false;
                for path in [
                    item.path.clone(),
                    format!("{}{}", item.path, super::content::DISABLED),
                ] {
                    if let Err(e) =
                        crate::storage::plain::remove(&game, std::path::Path::new(&path))
                    {
                        kept = true;
                        stuck.get_or_insert(e);
                    }
                }
                if kept {
                    return true;
                }
                removed.push(item.title.clone());
                changed = true;
                false
            }
            _ => true,
        }
    });
    // Let go, the file and what it wrote are the catalog's to vouch for: once every held
    // file that played here was let go, the wall comes down. One that went or that the
    // player removed or replaced before that leaves it to `settle`.
    lock.walled_for = waits_for;
    if removed.is_empty()
        && lock.walled.is_some()
        && lock.walled_for.is_empty()
        && !lock.items.iter().any(|i| i.held_code.is_some())
        && answers.iter().any(|(_, n)| *n == Now::Released)
    {
        lock.walled = None;
        changed = true;
    }
    if changed {
        super::content::save_lock(root, id, &lock)?;
    }
    if let Some(e) = stuck {
        return Err(LauncherError::from_io(&e, "Deleting the file"));
    }
    Ok(removed)
}

/// Checks any held own files in an installation before a game starts: asks the
/// catalog again, removes any that were blocked or replaced, and refuses when
/// parental controls are on while a held file remains (stage 2).
pub async fn check_before_launch(
    client: &super::Client,
    root: &DataRoot,
    id: InstanceId,
    parental_on: bool,
) -> LauncherResult<()> {
    check_before_launch_with(root, id, parental_on, |code, sha256| async move {
        match client.shared_now(&code).await {
            Ok(None) => Now::Gone,
            Ok(Some(share)) => match share.file {
                Some(file) if !file.checking && file.sha256.as_deref() == Some(&sha256) => {
                    Now::Released
                }
                // Another file under the code, or none: what is here was never let go.
                Some(file) if !file.checking => Now::Gone,
                None => Now::Gone,
                Some(_) => Now::Held,
            },
            // Offline or the catalog busy: it stays walled off.
            Err(_) => Now::Held,
        }
    })
    .await
}

async fn check_before_launch_with<F, Fut>(
    root: &DataRoot,
    id: InstanceId,
    parental_on: bool,
    mut lookup: F,
) -> LauncherResult<()>
where
    F: FnMut(String, String) -> Fut,
    Fut: std::future::Future<Output = Now>,
{
    if !in_installation(root, id) {
        return Ok(());
    }
    let lock = super::content::load_lock(root, id);
    let mut answers = Vec::new();
    for item in lock.items.iter().filter(|i| i.held_code.is_some()) {
        let code = item.held_code.clone().unwrap_or_default();
        let now = lookup(code.clone(), item.sha256.clone()).await;
        answers.push((code, now));
    }
    let removed = apply(root, id, &answers)?;
    let taken = settle(root, id)?;
    if !removed.is_empty() {
        return Err(removed_notice(&[removed, taken].concat()));
    }
    if !taken.is_empty() {
        return Err(taken_notice(&taken));
    }
    if parental_on && in_installation(root, id) {
        return Err(parental_waits());
    }
    Ok(())
}

pub fn parental_waits() -> LauncherError {
    LauncherError::invalid_input(
        "Parental controls are on, so this installation waits until the friend’s mod in it is checked.",
    )
}

pub fn taken_notice(names: &[String]) -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "A friend’s mod that was still being checked may have added or changed files in the mods folder, so those files were removed. Press Play again to start.",
    )
    .with_detail("titles", names.join(", "))
}

pub fn removed_notice(titles: &[String]) -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "The check found a problem in a friend’s mod, so it was removed from this installation. Press Play again to start without it.",
    )
    .with_detail("titles", titles.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_held(root: &DataRoot, id: InstanceId, code: &str, sha256: &str) {
        let mods_dir = root.game_dir(id).join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        std::fs::write(mods_dir.join("friend.jar"), b"jar").unwrap();
        let lock = super::super::content::ContentLock {
            schema_version: crate::storage::document::SCHEMA_VERSION,
            pack: None,
            published: None,
            published_print: None,
            pinned: Vec::new(),
            walled_for: Vec::new(),
            items: vec![super::super::content::LockedItem {
                path: "mods/friend.jar".to_owned(),
                sha256: sha256.to_owned(),
                size: 3,
                project_id: "proj-1".to_owned(),
                version_id: "ver-1".to_owned(),
                kind: "mod".to_owned(),
                title: "Friend Mod".to_owned(),
                version_number: "1.0.0".to_owned(),
                published: 0,
                icon: None,
                dependency: false,
                requires: None,
                installed_at: 0,
                source: None,
                from: None,
                held_code: Some(code.to_owned()),
            }],
            walled: None,
        };
        super::super::content::save_lock(root, id, &lock).unwrap();
    }

    #[test]
    fn a_held_file_forces_the_sandbox_without_the_network() {
        let chosen = crate::sandbox::Record::default();
        assert_eq!(forced(chosen, false), chosen);
        let closed = forced(chosen, true);
        assert!(closed.on && closed.offline);
        use crate::sandbox::Applied;
        assert!(walled(Applied::Closed { offline: true }));
        for applied in [
            Applied::Closed { offline: false },
            Applied::FilesOnly { offline: true },
            Applied::FilesOnly { offline: false },
            Applied::Off,
            Applied::Unavailable,
            Applied::Busy,
            Applied::Refused,
        ] {
            assert!(!walled(applied), "{applied:?}");
        }
    }

    #[tokio::test]
    async fn check_before_launch_rechecks_removes_gone_and_blocks_under_parental_pin() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();

        // 1. Still held + parental PIN -> refused with parental_waits.
        seed_held(&root, id, "ABCD1234", "deadbeef");
        let err = check_before_launch_with(&root, id, true, |_, _| async { Now::Held })
            .await
            .unwrap_err();
        assert_eq!(err.message, parental_waits().message);
        assert!(in_installation(&root, id));

        // 2. Still held without parental PIN -> allowed (to run walled off).
        check_before_launch_with(&root, id, false, |_, _| async { Now::Held })
            .await
            .unwrap();

        // 3. Blocked/gone -> deletes file & lock entry and cancels launch with notice.
        let err = check_before_launch_with(&root, id, false, |_, _| async { Now::Gone })
            .await
            .unwrap_err();
        assert!(err.message.contains("removed from this installation"));
        assert!(!in_installation(&root, id));
        assert!(!root.game_dir(id).join("mods/friend.jar").exists());

        // 4. Released by catalog -> clears held mark and allows launch even with parental PIN.
        seed_held(&root, id, "ABCD1234", "deadbeef");
        check_before_launch_with(&root, id, true, |_, _| async { Now::Released })
            .await
            .unwrap();
        assert!(!in_installation(&root, id));
    }

    #[tokio::test]
    async fn a_gone_file_that_could_not_be_deleted_stays_held() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        seed_held(&root, id, "ABCD1234", "deadbeef");
        // Something that is not a plain file now stands under the held file's name.
        let jar = root.game_dir(id).join("mods/friend.jar");
        std::fs::remove_file(&jar).unwrap();
        std::fs::create_dir(&jar).unwrap();
        check_before_launch_with(&root, id, false, |_, _| async { Now::Gone })
            .await
            .unwrap_err();
        assert!(in_installation(&root, id));
        assert!(jar.exists());
    }

    fn sha(bytes: &[u8]) -> String {
        use sha2::Digest as _;
        hex::encode(sha2::Sha256::digest(bytes))
    }

    /// An installation with `a.jar` of its own, walled off when the held file came in.
    fn walled_with_held(root: &DataRoot, id: InstanceId) -> std::path::PathBuf {
        let mods = root.game_dir(id).join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("a.jar"), b"own").unwrap();
        let print = mods_print(&root.game_dir(id)).unwrap();
        seed_held(root, id, "ABCD1234", "deadbeef");
        let mut lock = super::super::content::load_lock(root, id);
        lock.walled = Some(print);
        lock.walled_for = vec!["deadbeef".to_owned()];
        super::super::content::save_lock(root, id, &lock).unwrap();
        mods
    }

    #[tokio::test]
    async fn what_a_held_mod_wrote_goes_with_it_before_the_wall_comes_down() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let mods = walled_with_held(&root, id);
        // While it played walled off, it dropped a jar and changed one; the launcher put
        // a catalog mod in since, which the record knows.
        std::fs::write(mods.join("dropped.jar"), b"x").unwrap();
        std::fs::create_dir_all(mods.join("1.12.2")).unwrap();
        std::fs::write(mods.join("1.12.2/deep.jar"), b"y").unwrap();
        std::fs::write(mods.join("a.jar"), b"changed").unwrap();
        std::fs::write(mods.join("catalog.jar"), b"catalog").unwrap();
        let mut lock = super::super::content::load_lock(&root, id);
        let mut item = lock.items[0].clone();
        item.path = "mods/catalog.jar".to_owned();
        item.sha256 = sha(b"catalog");
        item.held_code = None;
        lock.items.push(item);
        std::fs::write(mods.join("config.txt"), b"not a mod").unwrap();
        super::super::content::save_lock(&root, id, &lock).unwrap();

        let err = check_before_launch_with(&root, id, false, |_, _| async { Now::Gone })
            .await
            .unwrap_err();
        assert_eq!(err.message, removed_notice(&[]).message);
        let titles = format!("{:?}", err.safe_details);
        for name in ["dropped.jar", "deep.jar", "a.jar"] {
            assert!(titles.contains(name), "{titles}");
        }
        for gone in ["friend.jar", "dropped.jar", "1.12.2/deep.jar", "a.jar"] {
            assert!(!mods.join(gone).exists(), "{gone}");
        }
        assert!(mods.join("catalog.jar").exists());
        assert!(mods.join("config.txt").exists());
        assert!(!in_installation(&root, id));
    }

    #[tokio::test]
    async fn a_held_file_the_player_removed_leaves_the_wall_until_its_files_are_out() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let mods = walled_with_held(&root, id);
        std::fs::write(mods.join("dropped.jar.disabled"), b"x").unwrap();
        // Removed by hand in the Mods tab: the record forgets it, the wall stays.
        std::fs::remove_file(mods.join("friend.jar")).unwrap();
        let mut lock = super::super::content::load_lock(&root, id);
        lock.items.clear();
        super::super::content::save_lock(&root, id, &lock).unwrap();
        assert!(in_installation(&root, id));

        let err = check_before_launch_with(&root, id, false, |_, _| async { Now::Held })
            .await
            .unwrap_err();
        assert_eq!(err.message, taken_notice(&[]).message);
        assert!(!mods.join("dropped.jar.disabled").exists());
        assert!(mods.join("a.jar").exists());
        assert!(!in_installation(&root, id));
        check_before_launch_with(&root, id, false, |_, _| async { Now::Held })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_held_file_let_go_takes_the_wall_down_and_nothing_out() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let mods = walled_with_held(&root, id);
        std::fs::write(mods.join("its-own.jar"), b"x").unwrap();
        check_before_launch_with(&root, id, false, |_, _| async { Now::Released })
            .await
            .unwrap();
        assert!(mods.join("its-own.jar").exists());
        assert!(!in_installation(&root, id));
    }

    #[tokio::test]
    async fn one_let_go_does_not_vouch_for_another_the_player_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let mods = walled_with_held(&root, id);
        // A second held file; the first one wrote a jar and was removed by hand.
        std::fs::write(mods.join("second.jar"), b"second").unwrap();
        std::fs::write(mods.join("backdoor.jar"), b"x").unwrap();
        std::fs::remove_file(mods.join("friend.jar")).unwrap();
        let mut lock = super::super::content::load_lock(&root, id);
        lock.items[0].path = "mods/second.jar".to_owned();
        lock.items[0].sha256 = sha(b"second");
        lock.walled_for.push(sha(b"second"));
        super::super::content::save_lock(&root, id, &lock).unwrap();

        let err = check_before_launch_with(&root, id, false, |_, _| async { Now::Released })
            .await
            .unwrap_err();
        assert_eq!(err.message, taken_notice(&[]).message);
        assert!(!mods.join("backdoor.jar").exists());
        assert!(mods.join("second.jar").exists());
        assert!(mods.join("a.jar").exists());
        assert!(!in_installation(&root, id));
    }

    #[tokio::test]
    async fn coremods_and_links_a_held_mod_left_go_too() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        std::fs::create_dir_all(game.join("coremods")).unwrap();
        std::fs::write(game.join("coremods/own.jar"), b"own").unwrap();
        #[cfg(unix)]
        {
            std::fs::create_dir_all(game.join("mods")).unwrap();
            std::fs::write(tmp.path().join("shared.jar"), b"shared").unwrap();
            std::os::unix::fs::symlink(tmp.path().join("shared.jar"), game.join("mods/own.jar"))
                .unwrap();
        }
        let mods = walled_with_held(&root, id);
        std::fs::write(game.join("coremods/evil.jar"), b"x").unwrap();
        std::fs::write(mods.join("twice.jar.disabled.disabled"), b"x").unwrap();
        #[cfg(unix)]
        {
            std::fs::create_dir_all(game.join("config")).unwrap();
            std::fs::write(game.join("config/data.bin"), b"x").unwrap();
            std::os::unix::fs::symlink(game.join("config/data.bin"), mods.join("evil.jar"))
                .unwrap();
            std::os::unix::fs::symlink(game.join("config"), mods.join("1.7.10")).unwrap();
        }
        check_before_launch_with(&root, id, false, |_, _| async { Now::Gone })
            .await
            .unwrap_err();
        assert!(game.join("coremods/own.jar").exists());
        for gone in ["coremods/evil.jar", "mods/twice.jar.disabled.disabled"] {
            assert!(!game.join(gone).exists(), "{gone}");
        }
        #[cfg(unix)]
        {
            assert!(std::fs::symlink_metadata(mods.join("evil.jar")).is_err());
            assert!(std::fs::symlink_metadata(mods.join("1.7.10")).is_err());
            assert!(game.join("config/data.bin").exists());
            assert!(mods.join("own.jar").exists());
        }
        assert!(!in_installation(&root, id));
    }

    #[tokio::test]
    async fn everything_a_loader_would_read_goes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        let put = |path: &str, text: &str| {
            let at = game.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        };
        put("mods/own/deep/er.jar", "own");
        put("mods/unpacked/own/Mod.class", "own");
        walled_with_held(&root, id);
        for new in [
            "mods/a/b/c/new.jar",
            "mods/folder/New.class",
            "mods/unpacked/own/New.class",
            ".fabric/remappedJars/game.jar",
            ".cache/quilt_loader/game.zip",
        ] {
            put(new, "x");
        }
        put(".cache/other/kept.txt", "kept");
        #[cfg(target_os = "linux")]
        let odd = {
            use std::os::unix::ffi::OsStrExt;
            let odd = game
                .join("mods")
                .join(std::ffi::OsStr::from_bytes(b"\xff.jar"));
            std::fs::write(&odd, "x").unwrap();
            odd
        };
        check_before_launch_with(&root, id, false, |_, _| async { Now::Gone })
            .await
            .unwrap_err();
        for gone in [
            "mods/a/b/c/new.jar",
            "mods/folder/New.class",
            "mods/unpacked/own/New.class",
            ".fabric",
            ".cache/quilt_loader",
        ] {
            assert!(!game.join(gone).exists(), "{gone}");
        }
        #[cfg(target_os = "linux")]
        assert!(!odd.exists());
        for kept in [
            "mods/own/deep/er.jar",
            "mods/unpacked/own/Mod.class",
            ".cache/other/kept.txt",
        ] {
            assert!(game.join(kept).exists(), "{kept}");
        }
        assert!(!in_installation(&root, id));
    }

    #[tokio::test]
    async fn a_folder_that_cannot_be_read_keeps_the_wall() {
        let tmp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(tmp.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        walled_with_held(&root, id);
        // A file where a folder should be cannot be read as one, whoever runs the test.
        std::fs::write(root.game_dir(id).join("coremods"), "x").unwrap();
        for _ in 0..2 {
            check_before_launch_with(&root, id, false, |_, _| async { Now::Gone })
                .await
                .unwrap_err();
            assert!(in_installation(&root, id));
        }
    }
}
