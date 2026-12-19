//! Animated blocks held still on phones whose driver takes most of a frame for each new
//! animation frame. On an Adreno 5xx phone the game spends three quarters of its
//! frame uploading the animated blocks' frames (water, lava, fire…) into the block atlas,
//! 1.6 frames a second in a world; held still, 38 (Test Lab, 2026-12-18).
//!
//! The update server's rules say which phones (`phone_pace::still_blocks`, the part
//! `animations` of the signed kind `phone-pace`). For those, the launch writes a resource
//! pack into the installation whose `.png.mcmeta` files give each animated block one frame
//! that lasts longer than any game: the game takes a higher pack's metadata for a lower
//! pack's texture, so the pack holds no pictures. The pack carries the format of the
//! installation's game, written again at every launch, so the game takes it as made for
//! it: a pack the game took as made for another version and that the player accepted
//! (`incompatibleResourcePacks`) is left out of the first start of a version that takes
//! it as its own. The pack is turned on the first time only: a player who turns it off
//! in the game keeps it off. On a phone the rules no longer name, the pack is turned off
//! and taken out.

use std::io;
use std::path::Path;

use crate::game_settings::data_version::PackFormat;
use crate::game_settings::read_options;

/// The pack's folder in `resourcepacks/`, and the name the game lists it by.
pub const PACK: &str = "fenek-still";
const PACK_ID: &str = "file/fenek-still";
/// Left in the pack's folder: the launcher made it, so it may change or remove it.
const MARK: &str = ".fenek";
const OPTIONS: &str = "options.txt";
/// The most packs a list keeps.
const MAX_PACKS: usize = 256;
/// One frame longer than any game: about 14 hours at 20 ticks a second.
const STILL: &[u8] = br#"{"animation":{"frametime":1000000}}"#;

/// What the launch did with the pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// Nothing to do: no pack, none asked for, or the game's pack format is not known.
    Nothing,
    /// Written and turned on for the first time.
    TurnedOn,
    /// Written again; whether it is on is the player's choice.
    Kept,
    /// Turned off and taken out: the rules no longer name this phone.
    TakenOut,
}

/// Puts the pack in `game` for `names` (animated block textures), made for a game of
/// `format`, or takes it out when `names` is empty. A game whose format is not known
/// (`None`, before 1.14) gets no pack; one already there stays as it is.
pub fn place(game: &Path, names: &[String], format: Option<PackFormat>) -> io::Result<Done> {
    let packs = game.join("resourcepacks");
    let dir = packs.join(PACK);
    // Never through a link: the game's folders are the player's (and the sandbox's).
    let plain = is_plain_dir(&packs)? && is_plain_dir(&dir)?;
    let ours = plain && dir.join(MARK).is_file();
    if names.is_empty() {
        if !ours {
            return Ok(Done::Nothing);
        }
        set_options(game, false)?;
        std::fs::remove_dir_all(&dir)?;
        return Ok(Done::TakenOut);
    }
    let Some(format) = format else {
        return Ok(Done::Nothing);
    };
    if !plain {
        return Err(io::Error::other("the pack's folder is not a plain folder"));
    }
    if !ours && std::fs::symlink_metadata(&dir).is_ok() {
        return Err(io::Error::other("the pack's place is taken"));
    }
    let blocks = dir
        .join("assets")
        .join("minecraft")
        .join("textures")
        .join("block");
    std::fs::create_dir_all(&blocks)?;
    for part in [&packs, &dir, &blocks] {
        if !is_plain_dir(part)? {
            return Err(io::Error::other("the pack's folder is not a plain folder"));
        }
    }
    let meta = match format {
        PackFormat::Single(n) => {
            format!("{{\"pack\":{{\"pack_format\":{n},\"description\":\"\"}}}}\n")
        }
        PackFormat::Major(n) => {
            format!("{{\"pack\":{{\"min_format\":{n},\"max_format\":{n},\"description\":\"\"}}}}\n")
        }
    };
    crate::storage::atomic::write(&dir.join("pack.mcmeta"), meta.as_bytes())?;
    let wanted: Vec<String> = names.iter().map(|n| format!("{n}.png.mcmeta")).collect();
    for name in &wanted {
        crate::storage::atomic::write(&blocks.join(name), STILL)?;
    }
    // A block the rules no longer name moves again.
    for entry in std::fs::read_dir(&blocks)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_file() && name.ends_with(".png.mcmeta") && !wanted.contains(&name)
        {
            std::fs::remove_file(entry.path())?;
        }
    }
    if ours {
        return Ok(Done::Kept);
    }
    set_options(game, true)?;
    crate::storage::atomic::write(&dir.join(MARK), b"still\n")?;
    Ok(Done::TurnedOn)
}

/// Whether `path` is a folder and not a link; a missing one counts as plain.
fn is_plain_dir(path: &Path) -> io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
        Ok(meta) => Ok(meta.is_dir()),
    }
}

fn set_options(game: &Path, on: bool) -> io::Result<()> {
    let text = read_options(game)?;
    if let Some(out) = with_pack(text.as_deref(), on) {
        crate::storage::atomic::write(&game.join(OPTIONS), out.as_bytes())?;
    }
    Ok(())
}

/// `options.txt` with the pack on (last in `resourcePacks`, the highest) or off (in
/// neither `resourcePacks` nor `incompatibleResourcePacks`). The whole file, or `None` when it
/// is as it should be already or its lists cannot be read.
pub(crate) fn with_pack(text: Option<&str>, on: bool) -> Option<String> {
    let text = text.unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut changed = false;
    let lists: &[(&str, &[&str])] = if on {
        &[("resourcePacks:", &["vanilla"])]
    } else {
        &[
            ("resourcePacks:", &["vanilla"]),
            ("incompatibleResourcePacks:", &[]),
        ]
    };
    for &(key, base) in lists {
        let at = lines.iter().position(|l| l.starts_with(key));
        let mut packs: Vec<String> = match at {
            Some(i) => serde_json::from_str::<Vec<String>>(&lines[i][key.len()..])
                .ok()
                .filter(|v| v.len() <= MAX_PACKS)?,
            None => base.iter().map(|p| (*p).to_owned()).collect(),
        };
        let had = packs.iter().any(|p| p == PACK_ID);
        if on == had {
            continue;
        }
        if on {
            packs.push(PACK_ID.to_owned());
        } else {
            packs.retain(|p| p != PACK_ID);
        }
        let line = format!("{key}{}", serde_json::to_string(&packs).ok()?);
        match at {
            Some(i) => lines[i] = line,
            None => lines.push(line),
        }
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

    const GAME: Option<PackFormat> = Some(PackFormat::Single(46));

    fn names() -> Vec<String> {
        vec!["water_still".to_owned(), "lava_flow".to_owned()]
    }

    #[test]
    fn the_pack_goes_on_once_and_the_player_s_choice_stays() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        std::fs::write(
            game.join(OPTIONS),
            "lang:en_us\nresourcePacks:[\"vanilla\",\"fabric\"]\n",
        )
        .unwrap();
        assert_eq!(place(game, &names(), GAME).unwrap(), Done::TurnedOn);
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "lang:en_us\nresourcePacks:[\"vanilla\",\"fabric\",\"file/fenek-still\"]\n"
        );
        let pack = game.join("resourcepacks").join(PACK);
        assert_eq!(
            std::fs::read(pack.join("assets/minecraft/textures/block/water_still.png.mcmeta"))
                .unwrap(),
            STILL
        );
        assert!(
            std::fs::read_to_string(pack.join("pack.mcmeta"))
                .unwrap()
                .contains("\"pack_format\":46")
        );

        // The player turns it off in the game; the next launch leaves it off.
        std::fs::write(game.join(OPTIONS), "resourcePacks:[\"vanilla\"]\n").unwrap();
        assert_eq!(
            place(game, &["water_still".to_owned()], GAME).unwrap(),
            Done::Kept
        );
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "resourcePacks:[\"vanilla\"]\n"
        );
        // A block no longer named moves again.
        assert!(
            !pack
                .join("assets/minecraft/textures/block/lava_flow.png.mcmeta")
                .exists()
        );
    }

    #[test]
    fn a_game_without_options_gets_the_pack_over_the_game_s_own() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(place(dir.path(), &names(), GAME).unwrap(), Done::TurnedOn);
        assert_eq!(
            std::fs::read_to_string(dir.path().join(OPTIONS)).unwrap(),
            "resourcePacks:[\"vanilla\",\"file/fenek-still\"]\n"
        );
    }

    #[test]
    fn a_phone_the_rules_no_longer_name_gets_its_blocks_moving_again() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        place(game, &names(), GAME).unwrap();
        // A mark of the pack as accepted for another version goes too.
        std::fs::write(
            game.join(OPTIONS),
            "resourcePacks:[\"vanilla\",\"file/fenek-still\"]\n\
             incompatibleResourcePacks:[\"file/fenek-still\"]\n",
        )
        .unwrap();
        assert_eq!(place(game, &[], GAME).unwrap(), Done::TakenOut);
        assert!(!game.join("resourcepacks").join(PACK).exists());
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "resourcePacks:[\"vanilla\"]\nincompatibleResourcePacks:[]\n"
        );
        assert_eq!(place(game, &[], GAME).unwrap(), Done::Nothing);
    }

    #[test]
    fn a_folder_of_the_player_s_by_that_name_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let theirs = game.join("resourcepacks").join(PACK);
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("pack.mcmeta"), "theirs").unwrap();
        assert!(place(game, &names(), GAME).is_err());
        assert_eq!(place(game, &[], GAME).unwrap(), Done::Nothing);
        assert_eq!(
            std::fs::read_to_string(theirs.join("pack.mcmeta")).unwrap(),
            "theirs"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("resourcepacks")).unwrap();
        assert!(place(dir.path(), &names(), GAME).is_err());
        assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_pack_carries_the_game_s_own_format() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let meta = || {
            std::fs::read_to_string(game.join("resourcepacks").join(PACK).join("pack.mcmeta"))
                .unwrap()
        };
        place(game, &names(), Some(PackFormat::Major(104))).unwrap();
        assert!(
            meta().contains("\"min_format\":104,\"max_format\":104"),
            "{}",
            meta()
        );
        assert!(!meta().contains("pack_format"));
        // The installation moves to another version: the next launch writes its format.
        assert_eq!(
            place(game, &names(), Some(PackFormat::Single(15))).unwrap(),
            Done::Kept
        );
        assert!(meta().contains("\"pack_format\":15"), "{}", meta());
    }

    #[test]
    fn a_game_of_unknown_format_gets_no_pack() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(place(dir.path(), &names(), None).unwrap(), Done::Nothing);
        assert!(!dir.path().join("resourcepacks").exists());
        assert!(!dir.path().join(OPTIONS).exists());
    }

    #[test]
    fn unreadable_lists_are_left_as_they_are() {
        assert_eq!(with_pack(Some("resourcePacks:[vanilla\n"), true), None);
        let many = serde_json::to_string(&vec!["x"; MAX_PACKS + 1]).unwrap();
        assert_eq!(
            with_pack(Some(&format!("resourcePacks:{many}\n")), true),
            None
        );
    }
}
