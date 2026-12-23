//! The pack that held animated blocks still on Adreno 5xx phones, taken out again.
//! Launchers up to 1.2.5 wrote `fenek-still` into an installation's `resourcepacks/` and
//! turned it on; the game's texture updates now go through rows of 64 pixels there instead
//! (`phone_pace::pitch_uploads`), so the blocks move. Each phone launch takes the pack out
//! of an installation that has it; this goes once those launchers are gone.

use std::io;
use std::path::Path;

use crate::game_settings::read_options;

/// The pack's folder in `resourcepacks/`, and the name the game lists it by.
const PACK: &str = "fenek-still";
const PACK_ID: &str = "file/fenek-still";
/// Left in the pack's folder by the launcher that made it: only such a folder is removed.
const MARK: &str = ".fenek";
const OPTIONS: &str = "options.txt";
/// The most packs a list keeps.
const MAX_PACKS: usize = 256;

/// Turns the pack off and takes it out of `game`. `false` when there was none of ours.
pub fn take_out(game: &Path) -> io::Result<bool> {
    let packs = game.join("resourcepacks");
    let dir = packs.join(PACK);
    // Never through a link: the game's folders are the player's (and the sandbox's).
    if !(is_plain_dir(&packs)? && is_plain_dir(&dir)? && dir.join(MARK).is_file()) {
        return Ok(false);
    }
    let text = read_options(game)?;
    if let Some(out) = without_pack(text.as_deref()) {
        crate::storage::atomic::write(&game.join(OPTIONS), out.as_bytes())?;
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(true)
}

/// Whether `path` is a folder and not a link; a missing one counts as plain.
fn is_plain_dir(path: &Path) -> io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
        Ok(meta) => Ok(meta.is_dir()),
    }
}

/// `options.txt` with the pack in neither `resourcePacks` nor `incompatibleResourcePacks`:
/// the whole file, or `None` when it is so already or its lists cannot be read.
fn without_pack(text: Option<&str>) -> Option<String> {
    let mut lines: Vec<String> = text
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let mut changed = false;
    for key in ["resourcePacks:", "incompatibleResourcePacks:"] {
        let Some(i) = lines.iter().position(|l| l.starts_with(key)) else {
            continue;
        };
        let mut packs = serde_json::from_str::<Vec<String>>(&lines[i][key.len()..])
            .ok()
            .filter(|v| v.len() <= MAX_PACKS)?;
        if !packs.iter().any(|p| p == PACK_ID) {
            continue;
        }
        packs.retain(|p| p != PACK_ID);
        lines[i] = format!("{key}{}", serde_json::to_string(&packs).ok()?);
        changed = true;
    }
    if !changed {
        return None;
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_old_pack(game: &Path) -> std::path::PathBuf {
        let pack = game.join("resourcepacks").join(PACK);
        std::fs::create_dir_all(pack.join("assets/minecraft/textures/block")).unwrap();
        std::fs::write(pack.join(MARK), "still\n").unwrap();
        std::fs::write(pack.join("pack.mcmeta"), "{}").unwrap();
        pack
    }

    #[test]
    fn the_old_pack_is_turned_off_and_taken_out() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let pack = with_old_pack(game);
        std::fs::write(
            game.join(OPTIONS),
            "lang:en_us\nresourcePacks:[\"vanilla\",\"file/fenek-still\"]\n\
             incompatibleResourcePacks:[\"file/fenek-still\"]\n",
        )
        .unwrap();
        assert!(take_out(game).unwrap());
        assert!(!pack.exists());
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "lang:en_us\nresourcePacks:[\"vanilla\"]\nincompatibleResourcePacks:[]\n"
        );
        assert!(!take_out(game).unwrap());
    }

    #[test]
    fn a_game_without_the_pack_is_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(OPTIONS), "resourcePacks:[\"vanilla\"]\n").unwrap();
        assert!(!take_out(dir.path()).unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.path().join(OPTIONS)).unwrap(),
            "resourcePacks:[\"vanilla\"]\n"
        );
    }

    #[test]
    fn a_folder_of_the_player_s_by_that_name_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let theirs = dir.path().join("resourcepacks").join(PACK);
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("pack.mcmeta"), "theirs").unwrap();
        assert!(!take_out(dir.path()).unwrap());
        assert!(theirs.join("pack.mcmeta").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        with_old_pack(elsewhere.path());
        std::os::unix::fs::symlink(
            elsewhere.path().join("resourcepacks"),
            dir.path().join("resourcepacks"),
        )
        .unwrap();
        assert!(!take_out(dir.path()).unwrap());
        assert!(elsewhere.path().join("resourcepacks").join(PACK).is_dir());
    }

    #[test]
    fn unreadable_lists_are_left_as_they_are() {
        assert_eq!(without_pack(Some("resourcePacks:[vanilla\n")), None);
        let many = serde_json::to_string(&vec![PACK_ID; MAX_PACKS + 1]).unwrap();
        assert_eq!(without_pack(Some(&format!("resourcePacks:{many}\n"))), None);
    }
}
