//! Moving over from another phone launcher: PojavLauncher, Amethyst,
//! Zalith Launcher 2 and Fold Craft Launcher.
//!
//! Android lets the app read another launcher's folder only through the system's
//! folder window, with the player's two taps; the Kotlin side
//! (`to.fenek.launcher.files.MovePlugin`) then copies it into the app's cache in two passes.
//! The first copies what tells the builds apart (version files, settings, mods) into
//! `cache/move/<random>/` and only counts each game folder's worlds, screenshots and
//! packs ([`Counted`]); the core reads that copy with the code that reads a computer's
//! folder ([`super::read_all`]). The second copies the counted folders of a build right
//! before it is brought in, and they go from the cache once it is in, so a world takes
//! the phone's room twice only while it is moved.
//!
//! A build is read from what the first pass copied, so one with nothing but counted
//! folders would read as empty: Minecraft writes `options.txt` into its game folder on
//! the first start, and the first pass copies it.
//!
//! The copy is the other app's data: only builds whose folders are inside it are kept
//! ([`Mirror::confine`]), whatever its files name.

use std::fs;
use std::path::{Component, Path, PathBuf};

use super::Batch;

/// The cache's folder of a move's copies.
pub const MOVE_FOLDER: &str = "move";
/// Counted folders a move keeps.
const MAX_COUNTED: usize = 4096;

/// The launchers a move can come from, by the Kotlin side's word for each.
pub const LAUNCHERS: [&str; 4] = ["pojav", "amethyst", "zalith", "fcl"];

/// A game folder's folder the first pass only counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
}

/// The first pass's copy of the other launcher's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mirror {
    /// `cache/move/<random>`.
    root: PathBuf,
    counted: Vec<Counted>,
}

/// The copy's own folder for a path the Kotlin side named: `<cache>/move/<random>`,
/// when the path is a whole one inside it.
fn root_of(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    // The outermost `move`: a folder inside the copy may be named so too.
    let mut found = None;
    let mut at = path;
    while let Some(parent) = at.parent() {
        if parent.file_name() == Some(std::ffi::OsStr::new(MOVE_FOLDER)) {
            found = Some(at.to_path_buf());
        }
        at = parent;
    }
    found
}

fn real(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

impl Mirror {
    /// The copy whose game folder is `game`, with what was counted inside it.
    pub fn new(game: &Path, counted: Vec<Counted>) -> Option<Self> {
        let root = root_of(game)?;
        let counted = counted
            .into_iter()
            .filter(|c| root_of(&c.path).as_deref() == Some(root.as_path()))
            .take(MAX_COUNTED)
            .collect();
        Some(Self { root, counted })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether a build's game folder is in this copy.
    pub fn holds(&self, path: &Path) -> bool {
        match (real(path), real(&self.root)) {
            (Some(path), Some(root)) => path.starts_with(root),
            _ => false,
        }
    }

    /// Keeps only builds that play inside the copy, numbered again, with the
    /// counted folders of each in its size.
    pub fn confine(&self, batch: &mut Batch) {
        let before = batch.picked.len();
        batch.picked.retain(|p| self.holds(&p.path));
        let dropped = u32::try_from(before - batch.picked.len()).unwrap_or(u32::MAX);
        batch.skipped = batch.skipped.saturating_add(dropped);
        for (key, picked) in batch.picked.iter_mut().enumerate() {
            picked.found.key = u32::try_from(key).unwrap_or(u32::MAX);
            for counted in self.counted_in(&picked.path) {
                picked.found.bytes = picked.found.bytes.saturating_add(counted.bytes);
                picked.found.files = picked.found.files.saturating_add(counted.files);
            }
        }
    }

    /// The counted folders of a game folder: its own worlds, screenshots and packs.
    pub fn counted_in(&self, game: &Path) -> Vec<&Counted> {
        let game = real(game);
        self.counted
            .iter()
            .filter(|c| c.path.parent().and_then(real) == game && game.is_some())
            .collect()
    }

    /// The paths of [`Self::counted_in`], for the second pass.
    pub fn second_pass(&self, game: &Path) -> Vec<PathBuf> {
        self.counted_in(game)
            .into_iter()
            .map(|c| c.path.clone())
            .collect()
    }

    /// A build is in: what the second pass copied for it leaves the cache.
    pub fn moved(&self, game: &Path) {
        for path in self.second_pass(game) {
            let _ = fs::remove_dir_all(path);
        }
    }

    /// The move is over: the copy goes.
    pub fn remove(&self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_folder_named_move_is_inside_the_copy_not_its_root() {
        // An absolute path on every system.
        let cache = std::env::temp_dir().join("cache");
        let copy = cache.join("move").join("3f2a");
        let game = copy.join(".minecraft/versions/move");
        assert_eq!(root_of(&game).as_deref(), Some(copy.as_path()));
        assert_eq!(
            root_of(&copy.join(".minecraft")).as_deref(),
            Some(copy.as_path())
        );
        assert_eq!(root_of(&cache.join("other/x")), None);
    }

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn version(dir: &Path, id: &str) {
        write(
            &dir.join(format!("{id}.json")),
            format!(r#"{{"id":"{id}","inheritsFrom":"1.21.1"}}"#).as_bytes(),
        );
    }

    /// Zalith's game folder as the first pass leaves it: one isolated build
    /// whose world was counted, one in the shared folder.
    fn first_pass(cache: &Path) -> (PathBuf, Vec<Counted>) {
        let mc = cache.join("move/3f2a/.minecraft");
        let own = mc.join("versions/Survival");
        version(&own, "Survival");
        write(
            &own.join("ZalithLauncher/version.config"),
            br#"{"isolationType":"ENABLE"}"#,
        );
        write(&own.join("mods/a.jar"), b"jar");
        version(&mc.join("versions/1.21.1"), "1.21.1");
        // Minecraft writes it on the first start: the first pass copies it.
        write(&mc.join("options.txt"), b"lang:ru_ru");
        let counted = vec![
            Counted {
                path: own.join("saves"),
                bytes: 1_000_000,
                files: 40,
            },
            Counted {
                path: mc.join("saves"),
                bytes: 5,
                files: 1,
            },
            // Named by a junk answer: outside the copy.
            Counted {
                path: cache.join("elsewhere/saves"),
                bytes: 9,
                files: 9,
            },
        ];
        (mc, counted)
    }

    #[test]
    fn builds_get_their_counted_worlds_in_their_size() {
        let dir = tempfile::tempdir().unwrap();
        let (mc, counted) = first_pass(dir.path());
        let mirror = Mirror::new(&mc, counted).unwrap();
        let mut batch = super::super::read_all(&mc).unwrap();
        let before: Vec<u64> = batch.picked.iter().map(|p| p.found.bytes).collect();
        mirror.confine(&mut batch);
        assert_eq!(batch.picked.len(), 2);
        assert_eq!(batch.picked[0].found.bytes, before[0] + 1_000_000);
        assert_eq!(batch.picked[1].found.bytes, before[1] + 5);
        assert_eq!(
            mirror.second_pass(&batch.picked[0].path),
            [mc.join("versions/Survival/saves")]
        );
        // The second pass's folders go once the build is in.
        fs::create_dir_all(mc.join("versions/Survival/saves/W")).unwrap();
        mirror.moved(&batch.picked[0].path);
        assert!(!mc.join("versions/Survival/saves").exists());
        assert!(mc.join("versions/Survival/mods/a.jar").exists());
        mirror.remove();
        assert!(!dir.path().join("move/3f2a").exists());
    }

    #[test]
    fn a_pojav_modpack_gets_its_counted_world() {
        // PojavLauncher's folder as the first pass leaves it (the lab's build): the
        // profile's modpack plays in custom_instances beside .minecraft.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("move/7d");
        let mc = root.join(".minecraft");
        write(
            &mc.join("launcher_profiles.json"),
            br#"{"profiles":{"lab":{"name":"Lab Pojav","lastVersionId":"1.21.1","gameDir":"./custom_instances/LabPack"}}}"#,
        );
        version(&mc.join("versions/1.21.1"), "1.21.1");
        let pack = root.join("custom_instances/LabPack");
        write(&pack.join("mods/lab-mod.jar"), b"lab jar");
        write(&pack.join("options.txt"), b"lang:en_us");
        let counted = vec![Counted {
            path: pack.join("saves"),
            bytes: 9,
            files: 1,
        }];
        let mirror = Mirror::new(&mc, counted).unwrap();
        let mut batch = super::super::read_all(&mc).unwrap();
        mirror.confine(&mut batch);
        let build = batch
            .picked
            .iter()
            .find(|p| p.found.name == "Lab Pojav")
            .expect("the modpack is read");
        assert_eq!(mirror.second_pass(&build.path), [pack.join("saves")]);
        // One build: its files were listed when read, before the second pass.
        assert!(!build.items.is_empty());
        let build = build.clone();
        write(&pack.join("saves/LabWorld/level.dat"), b"lab world");
        let listed = super::super::listed_again(build).unwrap();
        let mut names: Vec<&str> = listed.items.iter().map(|i| i.to.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "mods/lab-mod.jar",
                "options.txt",
                "saves/LabWorld/level.dat"
            ]
        );
    }

    #[test]
    fn a_build_whose_folder_leaves_the_copy_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let mc = dir.path().join("move/9c/.minecraft");
        write(&mc.join("options.txt"), b"lang:ru_ru");
        // The official layout, its profile naming a folder outside the copy.
        fs::create_dir_all(dir.path().join("secret/mods")).unwrap();
        write(
            &mc.join("launcher_profiles.json"),
            br#"{"profiles":{"a":{"name":"Out","lastVersionId":"1.21.1","gameDir":"../../../secret"},
                 "b":{"name":"In","lastVersionId":"1.21.1"}}}"#,
        );
        let mirror = Mirror::new(&mc, Vec::new()).unwrap();
        let mut batch = super::super::read_all(&mc).unwrap();
        mirror.confine(&mut batch);
        let names: Vec<&str> = batch.picked.iter().map(|p| p.found.name.as_str()).collect();
        assert_eq!(names, ["In"]);
        assert_eq!(batch.picked[0].found.key, 0);
        assert!(batch.skipped >= 1);
    }

    #[test]
    fn paths_from_the_kotlin_side_are_taken_only_inside_a_copy() {
        // Absolute on every system the tests run on; nothing is read there.
        let base = std::env::temp_dir().join("x/cache");
        assert!(Mirror::new(&base.join("move/1/.minecraft"), Vec::new()).is_some());
        assert!(Mirror::new(&base.join("picked/1/.minecraft"), Vec::new()).is_none());
        assert!(Mirror::new(Path::new("relative/move/1/.minecraft"), Vec::new()).is_none());
        assert!(Mirror::new(&base.join("move/1/../../files"), Vec::new()).is_none());
        let mirror = Mirror::new(
            &base.join("move/1/.minecraft"),
            vec![
                Counted {
                    path: base.join("move/2/.minecraft/saves"),
                    bytes: 1,
                    files: 1,
                },
                Counted {
                    path: base.join("move/1/.minecraft/../../../etc"),
                    bytes: 1,
                    files: 1,
                },
            ],
        )
        .unwrap();
        assert!(mirror.counted.is_empty());
    }
}
