//! The "Gamepad" group of the shared game settings: the controller
//! mod's own settings files (buttons, sensitivity, the chosen gamepad) shared between
//! installations with the same mod. Installations with another controller mod keep
//! theirs apart.
//!
//! The launcher keeps the files in `game-settings/gamepad/<mod>/` of its data folder.
//! Before a launch it copies them into the installation's `config/` and remembers
//! their SHA-256 (`instances/<id>/gamepad-settings.json`); after the game a file that
//! differs from what it wrote is what the player changed and goes back to the kept
//! copy. A file the launcher did not write never overwrites the kept one, so a game
//! that changed nothing does not undo another. The first time an installation is
//! written, its own files are copied to `instances/<id>/gamepad.own/`, which turning
//! the shared settings off puts back.
//!
//! Only the fixed names below are read or written; a link (the file or a folder on
//! the way), a folder in a file's place or a file over [`MAX_FILE`] is never
//! touched. Nothing of the files is logged or sent.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::storage::paths::{DataRoot, InstanceId};

/// The largest settings file taken (Controlify's grows with each gamepad seen).
pub const MAX_FILE: u64 = 512 * 1024;

/// One change of the kept files at a time.
static KEPT: Mutex<()> = Mutex::new(());

/// The settings files of a controller mod, relative to the game folder, by the name
/// the gamepad record keeps (`crate::gamepad::GamepadRecord::part`).
pub fn files_of(part: &str) -> &'static [&'static str] {
    match part {
        "controlify" => &["config/controlify.json"],
        "midnightcontrols" => &[
            "config/midnightcontrols.json",
            "config/gamecontrollercustommappings.txt",
        ],
        "controllable" => &[
            "config/controllable-client.toml",
            "config/controllable.client.toml",
            "config/controllable/bindings.properties",
            "config/controllable/bindings.json",
            "config/controllable/key_adapters.properties",
            "config/controllable/key_adapters.json",
            "config/controllable/radial_menu_items.json",
            "config/controllable/controller.properties",
            "config/controllable/selected_controllers.json",
        ],
        _ => &[],
    }
}

/// What the launcher wrote into an installation: the mod and each file's SHA-256.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    part: String,
    #[serde(default)]
    files: BTreeMap<String, String>,
}

/// A file's name in the kept and own folders: one level, no separators.
fn flat(relative: &str) -> String {
    relative.replace('/', "__")
}

fn kept_dir(root: &DataRoot, part: &str) -> PathBuf {
    root.path().join("game-settings").join("gamepad").join(part)
}

fn written_path(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join("gamepad-settings.json")
}

pub(super) fn forget_written(root: &DataRoot, id: InstanceId) {
    let _ = std::fs::remove_file(written_path(root, id));
}

fn own_dir(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join("gamepad.own")
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// A plain file's bytes: none when it is not there, an error for one not to touch. Read
/// as `options.txt` is: opened once without following a link and read from that
/// handle, so a game still running in the sandbox cannot swap a link in after the check.
fn read(base: &Path, relative: &str) -> io::Result<Option<Vec<u8>>> {
    if !crate::sandbox::plain_way(base, Path::new(relative)) {
        return Err(io::Error::other("a link or a file on the way"));
    }
    crate::storage::plain::read_bytes(base, Path::new(relative), MAX_FILE)
}

/// Writes a file in its folder as it is opened, never through a link put there.
fn write(base: &Path, relative: &str, bytes: &[u8]) -> io::Result<()> {
    if !crate::sandbox::plain_way(base, Path::new(relative)) {
        return Err(io::Error::other("a link or a file on the way"));
    }
    let path = base.join(relative);
    if std::fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err(io::Error::other("not a plain file"));
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return Err(io::Error::other("not a plain file"));
    };
    std::fs::create_dir_all(parent)?;
    if !crate::sandbox::plain_way(base, Path::new(relative)) {
        return Err(io::Error::other("a link or a file on the way"));
    }
    crate::storage::plain::replace(parent, name, bytes, false)
}

fn load_written(root: &DataRoot, id: InstanceId) -> Option<Written> {
    let bytes = std::fs::read(written_path(root, id)).ok()?;
    if bytes.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn save_written(root: &DataRoot, id: InstanceId, written: &Written) -> io::Result<()> {
    let text = serde_json::to_vec(written).map_err(io::Error::other)?;
    crate::storage::atomic::write(&written_path(root, id), &text)
}

/// The kept files of a mod, by their names under the game folder.
fn kept(root: &DataRoot, part: &str) -> BTreeMap<&'static str, Vec<u8>> {
    let dir = kept_dir(root, part);
    files_of(part)
        .iter()
        .filter_map(|relative| {
            let bytes = read(&dir, &flat(relative)).ok().flatten()?;
            Some((*relative, bytes))
        })
        .collect()
}

/// Takes into the kept files what the player changed in this installation since
/// the launcher last wrote it. Returns whether anything came in.
fn take_back(root: &DataRoot, id: InstanceId, part: &str) -> bool {
    let Some(mut written) = load_written(root, id).filter(|w| w.part == part) else {
        return false;
    };
    let game = root.game_dir(id);
    let dir = kept_dir(root, part);
    let mut changed = false;
    for relative in files_of(part) {
        let Ok(Some(now)) = read(&game, relative) else {
            continue;
        };
        // A file the launcher wrote, changed since; or a new one the mod made.
        let sum = sha(&now);
        let new = written.files.get(*relative).is_none_or(|was| *was != sum);
        if new && write(&dir, &flat(relative), &now).is_ok() {
            // Taken in once: a change made since in another installation is
            // not overwritten by this one's same file at its next start.
            written.files.insert((*relative).to_owned(), sum);
            changed = true;
        }
    }
    if changed {
        let _ = save_written(root, id, &written);
    }
    changed
}

/// What [`before_launch`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// The kept files were written into the installation.
    Written,
    /// Nothing was kept yet: the installation's own files are kept now.
    Seeded,
    /// Nothing to write.
    Left,
}

/// Writes the kept settings files of `part` into the installation before it starts.
pub fn before_launch(root: &DataRoot, id: InstanceId, part: &str) -> io::Result<Done> {
    if files_of(part).is_empty() {
        return Ok(Done::Left);
    }
    let _one = crate::sync::lock(&KEPT);
    take_back(root, id, part);
    let game = root.game_dir(id);
    let files = kept(root, part);
    if files.is_empty() {
        // The first installation with this mod: its files are the kept ones.
        let dir = kept_dir(root, part);
        let mut seeded = false;
        for relative in files_of(part) {
            if let Ok(Some(bytes)) = read(&game, relative) {
                write(&dir, &flat(relative), &bytes)?;
                seeded = true;
            }
        }
        let mut written = Written {
            part: part.to_owned(),
            files: BTreeMap::new(),
        };
        for relative in files_of(part) {
            if let Ok(Some(bytes)) = read(&game, relative) {
                written.files.insert((*relative).to_owned(), sha(&bytes));
            }
        }
        save_written(root, id, &written)?;
        return Ok(if seeded { Done::Seeded } else { Done::Left });
    }
    let own = own_dir(root, id);
    let mut written = Written {
        part: part.to_owned(),
        files: BTreeMap::new(),
    };
    for (relative, bytes) in &files {
        let mine = match read(&game, relative) {
            Ok(mine) => mine,
            // A file not to be touched stays as it is.
            Err(_) => continue,
        };
        // The installation's own file, once, before the first shared write.
        if let Some(mine) = &mine
            && read(&own, &flat(relative)).ok().flatten().is_none()
        {
            write(&own, &flat(relative), mine)?;
        }
        if mine.as_deref() != Some(bytes.as_slice()) {
            write(&game, relative, bytes)?;
        }
        written.files.insert((*relative).to_owned(), sha(bytes));
    }
    save_written(root, id, &written)?;
    Ok(Done::Written)
}

/// After the game: what the player changed in the mod's settings goes to the kept
/// files.
pub fn after_exit(root: &DataRoot, id: InstanceId, part: &str) {
    if files_of(part).is_empty() {
        return;
    }
    let _one = crate::sync::lock(&KEPT);
    take_back(root, id, part);
}

/// Takes the kept files of `part` from this installation ("Change"). Returns
/// whether it had any.
pub fn take_from(root: &DataRoot, id: InstanceId, part: &str) -> io::Result<bool> {
    let _one = crate::sync::lock(&KEPT);
    let game = root.game_dir(id);
    let dir = kept_dir(root, part);
    let mut took = false;
    for relative in files_of(part) {
        if let Ok(Some(bytes)) = read(&game, relative) {
            write(&dir, &flat(relative), &bytes)?;
            took = true;
        }
    }
    let _ = std::fs::remove_file(written_path(root, id));
    Ok(took)
}

/// Puts the installation's own settings files back when it leaves the shared ones.
/// Returns whether any was written.
pub fn restore_own(root: &DataRoot, id: InstanceId) -> io::Result<bool> {
    let _one = crate::sync::lock(&KEPT);
    let Some(written) = load_written(root, id) else {
        return Ok(false);
    };
    let _ = std::fs::remove_file(written_path(root, id));
    let own = own_dir(root, id);
    let game = root.game_dir(id);
    let mut put = false;
    for relative in files_of(&written.part) {
        if let Ok(Some(bytes)) = read(&own, &flat(relative)) {
            write(&game, relative, &bytes)?;
            put = true;
        }
    }
    // Back: the next turn to the shared settings keeps the files of that day.
    if std::fs::symlink_metadata(&own).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_dir_all(&own);
    }
    Ok(put)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, DataRoot, InstanceId, InstanceId) {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let (a, b) = (InstanceId::generate(), InstanceId::generate());
        for id in [a, b] {
            std::fs::create_dir_all(root.game_dir(id)).unwrap();
        }
        (dir, root, a, b)
    }

    fn put(root: &DataRoot, id: InstanceId, relative: &str, text: &str) {
        write(&root.game_dir(id), relative, text.as_bytes()).unwrap();
    }

    fn get(root: &DataRoot, id: InstanceId, relative: &str) -> Option<String> {
        read(&root.game_dir(id), relative)
            .unwrap()
            .map(|b| String::from_utf8(b).unwrap())
    }

    const FILE: &str = "config/controlify.json";

    #[test]
    fn the_first_installation_seeds_and_the_next_gets_it() {
        let (_dir, root, a, b) = setup();
        put(&root, a, FILE, "{\"a\":1}");
        put(&root, b, FILE, "{\"b\":1}");
        assert_eq!(before_launch(&root, a, "controlify").unwrap(), Done::Seeded);
        assert_eq!(
            before_launch(&root, b, "controlify").unwrap(),
            Done::Written
        );
        assert_eq!(get(&root, b, FILE).as_deref(), Some("{\"a\":1}"));
        // B's own file was kept, and comes back when it leaves.
        assert!(restore_own(&root, b).unwrap());
        assert_eq!(get(&root, b, FILE).as_deref(), Some("{\"b\":1}"));
        // Changed while its own, shared again and back: the newer file returns.
        put(&root, b, FILE, "{\"b\":2}");
        before_launch(&root, b, "controlify").unwrap();
        assert!(restore_own(&root, b).unwrap());
        assert_eq!(get(&root, b, FILE).as_deref(), Some("{\"b\":2}"));
    }

    #[test]
    fn a_change_in_the_game_reaches_the_others_and_an_untouched_game_undoes_nothing() {
        let (_dir, root, a, b) = setup();
        put(&root, a, FILE, "{\"v\":1}");
        before_launch(&root, a, "controlify").unwrap();
        before_launch(&root, b, "controlify").unwrap();
        // A's game changes the sensitivity; B's game changes nothing.
        put(&root, a, FILE, "{\"v\":2}");
        after_exit(&root, a, "controlify");
        after_exit(&root, b, "controlify");
        before_launch(&root, b, "controlify").unwrap();
        assert_eq!(get(&root, b, FILE).as_deref(), Some("{\"v\":2}"));
    }

    #[test]
    fn a_change_taken_in_once_never_undoes_a_later_one_elsewhere() {
        let (_dir, root, a, b) = setup();
        put(&root, a, FILE, "{\"v\":1}");
        before_launch(&root, a, "controlify").unwrap();
        before_launch(&root, b, "controlify").unwrap();
        // Changed in A, then in B; A's next start keeps B's.
        put(&root, a, FILE, "{\"v\":2}");
        after_exit(&root, a, "controlify");
        before_launch(&root, b, "controlify").unwrap();
        put(&root, b, FILE, "{\"v\":3}");
        after_exit(&root, b, "controlify");
        before_launch(&root, a, "controlify").unwrap();
        assert_eq!(get(&root, a, FILE).as_deref(), Some("{\"v\":3}"));
    }

    #[test]
    fn another_mod_keeps_its_own_files() {
        let (_dir, root, a, b) = setup();
        put(&root, a, FILE, "{\"v\":1}");
        before_launch(&root, a, "controlify").unwrap();
        assert_eq!(
            before_launch(&root, b, "midnightcontrols").unwrap(),
            Done::Left
        );
        assert_eq!(get(&root, b, FILE), None);
        assert_eq!(before_launch(&root, b, "unknown").unwrap(), Done::Left);
    }

    #[test]
    fn links_large_files_and_folders_are_never_touched() {
        let (_dir, root, a, b) = setup();
        put(&root, a, FILE, "{\"v\":1}");
        before_launch(&root, a, "controlify").unwrap();
        // A folder where the file goes.
        std::fs::create_dir_all(root.game_dir(b).join(FILE)).unwrap();
        before_launch(&root, b, "controlify").unwrap();
        assert!(root.game_dir(b).join(FILE).is_dir());
        // Too large to take.
        let big = "x".repeat(MAX_FILE as usize + 1);
        put(&root, a, FILE, &big);
        after_exit(&root, a, "controlify");
        let kept = kept(&root, "controlify");
        assert_eq!(kept.get(FILE).map(Vec::len), Some(7));
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            let c = InstanceId::generate();
            std::fs::create_dir_all(root.game_dir(c)).unwrap();
            std::os::unix::fs::symlink(outside.path(), root.game_dir(c).join("config")).unwrap();
            before_launch(&root, c, "controlify").unwrap();
            assert!(!outside.path().join("controlify.json").exists());
        }
    }

    #[test]
    fn names_are_fixed_and_flat() {
        for part in ["controlify", "midnightcontrols", "controllable"] {
            for relative in files_of(part) {
                assert!(relative.starts_with("config/"));
                assert!(!relative.contains(".."));
                assert!(!flat(relative).contains('/'));
            }
        }
        assert!(files_of("../evil").is_empty());
    }
}
