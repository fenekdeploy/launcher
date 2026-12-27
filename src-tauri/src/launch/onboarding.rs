//! Minecraft's first-start accessibility screen. From 1.19.4 a game whose
//! `options.txt` lacks `onboardAccessibility:false` opens on a screen that offers the
//! narrator. Before the first start of an installation, when the player has not turned
//! this off and the system says for sure that no screen reader is on, the launcher adds
//! that one line; with a screen reader on, or any doubt, the game shows its screen.
//! The narrator stays one Ctrl+B away in the game.
//!
//! On a phone the game's tutorial tips are skipped the same way (`tutorialStep:none`):
//! they tell the player to move with W, A, S and D and to jump with Space, keys a phone
//! has not got, and they sat over the touch controls.
//!
//! The file is only added to: a key there already (any value), a file that is not a
//! plain file or is too large, or any error leaves it as it is. Nothing about the
//! answer is logged or sent.

use std::path::Path;

const OPTIONS: &str = "options.txt";
const KEY: &str = "onboardAccessibility";
const TUTORIAL: &str = "tutorialStep";
/// The `version:` line of a new file that must keep the screen: 1.19.4's own number. The
/// game takes a file without the line for one from before the screen and turns it off;
/// its later fixes, which read the graphics lines, still run on this one.
pub const KEEPS_SCREEN: &str = "version:3337";

/// Versions that have the screen: 1.19.4 and later, their pre-releases, snapshots of
/// the new year-based numbering and weekly snapshots. Old alpha, beta and classic do not.
pub fn applies(version_id: &str) -> bool {
    let mut parts = version_id.split(['.', '-', ' ', '_']);
    let first = parts.next().unwrap_or_default();
    if first == "1" {
        let minor = parts.next().and_then(|m| m.parse::<u32>().ok());
        let patch = parts
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(0);
        return match minor {
            Some(minor) => minor > 19 || (minor == 19 && patch >= 4),
            None => false,
        };
    }
    // 26.1, 26.1-snapshot-1 and later.
    if let Ok(year) = first.parse::<u32>() {
        return year >= 25;
    }
    // Weekly snapshots: 23w12a; the screen came in 23w03a.
    weekly(version_id).is_some_and(|(year, week)| (year, week) >= (23, 3))
}

pub(super) fn weekly(id: &str) -> Option<(u32, u32)> {
    let (year, rest) = id.split_once('w')?;
    let week: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if year.len() != 2 || week.len() != 2 {
        return None;
    }
    Some((year.parse().ok()?, week.parse().ok()?))
}

/// What the file should become, or `None` to leave it.
#[cfg(test)]
fn added(text: Option<&str>) -> Option<String> {
    added_line(text, KEY, "false")
}

/// The file with `key:value` added, or `None` when the key is there already.
fn added_line(text: Option<&str>, key: &str, value: &str) -> Option<String> {
    let Some(text) = text else {
        return Some(format!("{key}:{value}\n"));
    };
    let has_key = text.lines().any(|line| {
        line.split_once(':')
            .is_some_and(|(found, _)| found.trim() == key)
    });
    if has_key {
        return None;
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = text.to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(newline);
    }
    out.push_str(key);
    out.push(':');
    out.push_str(value);
    out.push_str(newline);
    Some(out)
}

/// Whether a screen reader is on, from the `system`'s own answer. Windows leaves
/// Narrator out of its answer, so its process is looked for too.
pub fn reader_on(system: Option<bool>) -> Option<bool> {
    if cfg!(windows) && system == Some(false) && narrator_runs() {
        return Some(true);
    }
    system
}

fn narrator_runs() -> bool {
    let mut processes = sysinfo::System::new();
    processes.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    processes
        .processes()
        .values()
        .any(|p| p.name().eq_ignore_ascii_case("Narrator.exe"))
}

/// Adds the line when the game has not written it and `screen_reader` says for sure
/// that none is on. Returns whether the file was written.
pub fn skip_if_no_reader(game: &Path, screen_reader: impl FnOnce() -> Option<bool>) -> bool {
    add_if_missing(game, KEY, "false", || screen_reader() == Some(false))
}

/// Adds `tutorialStep:none` when the game has not written the key (a phone only).
/// Returns whether the file was written.
pub fn skip_tutorial(game: &Path) -> bool {
    add_if_missing(game, TUTORIAL, "none", || true)
}

/// Adds `key:value` to the game's `options.txt` when the key is not there and `allowed`
/// says yes; `allowed` is asked only when the file would change.
fn add_if_missing(game: &Path, key: &str, value: &str, allowed: impl FnOnce() -> bool) -> bool {
    // A link, a folder, a pipe, something too large or not UTF-8 is never touched.
    let Ok(text) = crate::game_settings::read_options(game) else {
        return false;
    };
    let Some(out) = added_line(text.as_deref(), key, value) else {
        return false;
    };
    // Asked only now, right before this first start: a reader turned on later counts.
    if !allowed() {
        return false;
    }
    if std::fs::create_dir_all(game).is_err() {
        return false;
    }
    crate::storage::atomic::write(&game.join(OPTIONS), out.as_bytes()).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_with_the_screen() {
        for yes in [
            "1.19.4",
            "1.19.4-pre1",
            "1.20",
            "1.21.10",
            "26.1",
            "26.1-snapshot-2",
            "23w03a",
            "25w14craftmine",
        ] {
            assert!(applies(yes), "{yes}");
        }
        for no in [
            "1.19.3",
            "1.19",
            "1.12.2",
            "1.7.10",
            "b1.7.3",
            "a1.0.4",
            "c0.30",
            "rd-132211",
            "22w45a",
            "",
            "1",
            "x.y",
        ] {
            assert!(!applies(no), "{no}");
        }
    }

    #[test]
    fn only_a_missing_key_is_added() {
        assert_eq!(added(None).as_deref(), Some("onboardAccessibility:false\n"));
        assert_eq!(
            added(Some("version:3955\nfov:0.0\n")).as_deref(),
            Some("version:3955\nfov:0.0\nonboardAccessibility:false\n")
        );
        assert_eq!(
            added(Some("a:1\r\nb:2")).as_deref(),
            Some("a:1\r\nb:2\r\nonboardAccessibility:false\r\n")
        );
        assert_eq!(
            added(Some("")).as_deref(),
            Some("onboardAccessibility:false\n")
        );
        for kept in [
            "onboardAccessibility:true\n",
            "a:1\nonboardAccessibility:false",
            "onboardAccessibility :true",
        ] {
            assert_eq!(added(Some(kept)), None, "{kept}");
        }
    }

    #[test]
    fn the_file_changes_only_when_no_reader_is_on_for_sure() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        for unsure in [None, Some(true)] {
            assert!(!skip_if_no_reader(&game, || unsure));
            assert!(!game.join(OPTIONS).exists());
        }
        assert!(skip_if_no_reader(&game, || Some(false)));
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "onboardAccessibility:false\n"
        );
        // Written once: the reader is not asked again.
        assert!(!skip_if_no_reader(&game, || panic!("asked again")));

        // The player's lines stay as they were.
        std::fs::write(game.join(OPTIONS), "fov:0.5\nlang:ru_ru").unwrap();
        assert!(skip_if_no_reader(&game, || Some(false)));
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "fov:0.5\nlang:ru_ru\nonboardAccessibility:false\n"
        );
    }

    #[test]
    fn junk_files_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        // Too large.
        std::fs::write(game.join(OPTIONS), vec![b'a'; 300 * 1024]).unwrap();
        assert!(!skip_if_no_reader(game, || Some(false)));
        // Not UTF-8.
        std::fs::write(game.join(OPTIONS), [0xff, 0xfe, b'\n']).unwrap();
        assert!(!skip_if_no_reader(game, || Some(false)));
        assert_eq!(
            std::fs::read(game.join(OPTIONS)).unwrap(),
            [0xff, 0xfe, b'\n']
        );
        // A folder in its place.
        std::fs::remove_file(game.join(OPTIONS)).unwrap();
        std::fs::create_dir(game.join(OPTIONS)).unwrap();
        assert!(!skip_if_no_reader(game, || Some(false)));
    }

    #[test]
    fn the_tutorial_is_skipped_once_and_never_over_the_players_choice() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        assert!(skip_tutorial(&game));
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "tutorialStep:none\n"
        );
        assert!(!skip_tutorial(&game));
        // Both lines together, each once.
        assert!(skip_if_no_reader(&game, || Some(false)));
        assert!(!skip_tutorial(&game));
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            "tutorialStep:none\nonboardAccessibility:false\n"
        );
        // A step the game wrote stays.
        std::fs::write(game.join(OPTIONS), "tutorialStep:punch_tree\r\nfov:0.5").unwrap();
        assert!(!skip_tutorial(&game));
        assert_eq!(
            added_line(Some("fov:0.5\r\nlang:ru_ru"), TUTORIAL, "none").as_deref(),
            Some("fov:0.5\r\nlang:ru_ru\r\ntutorialStep:none\r\n")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("elsewhere.txt");
        std::fs::write(&target, "secret:1\n").unwrap();
        let game = dir.path().join("game");
        std::fs::create_dir(&game).unwrap();
        std::os::unix::fs::symlink(&target, game.join(OPTIONS)).unwrap();
        assert!(!skip_if_no_reader(&game, || Some(false)));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "secret:1\n");
        // A dangling link is a link too, not a missing file.
        std::fs::remove_file(&target).unwrap();
        assert!(!skip_if_no_reader(&game, || Some(false)));
        assert!(!target.exists());
    }
}
