//! A friend's own file the catalog still checks (stage 2, the security
//! thread's conditions). It is installed only on a computer whose sandbox
//! closes the network too, never on a phone and never while the parental
//! switch is on; the installation that has it plays only walled off: the
//! sandbox on and "No network", whatever the player chose, and a start that
//! cannot have both does not happen. Each start asks the file's code again:
//! released, it plays as any file; blocked or removed, it is deleted and the
//! player told; with no answer (offline), it stays walled off.

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::{DataRoot, InstanceId};

/// Whether an installation has a held own file.
pub fn in_installation(root: &DataRoot, id: InstanceId) -> bool {
    super::content::load_lock(root, id)
        .items
        .iter()
        .any(|i| i.held_code.is_some())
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
    lock.items.retain_mut(|item| {
        let Some(code) = item.held_code.clone() else {
            return true;
        };
        match answers.iter().find(|(c, _)| *c == code).map(|(_, n)| n) {
            Some(Now::Released) => {
                item.held_code = None;
                changed = true;
                true
            }
            Some(Now::Gone) => {
                for path in [
                    item.path.clone(),
                    format!("{}{}", item.path, super::content::DISABLED),
                ] {
                    let _ = crate::storage::plain::remove(&game, std::path::Path::new(&path));
                }
                removed.push(item.title.clone());
                changed = true;
                false
            }
            _ => true,
        }
    });
    if changed {
        super::content::save_lock(root, id, &lock)?;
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
    if !removed.is_empty() {
        return Err(removed_notice(&removed));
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
}
