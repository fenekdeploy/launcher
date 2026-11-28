//! Other launchers' games on this computer, counted while the files copy.
//!
//! The installer looks only in the places these launchers use by default and reads
//! only folder and file names: nothing is opened, copied or sent. The welcome then
//! offers to bring them in.

use std::fs;
use std::path::{Path, PathBuf};

/// More than this in one folder is not counted further.
const MAX_ENTRIES: usize = 2000;
/// Instances looked into for their worlds.
const MAX_INSTANCES: usize = 200;

/// Where the default places are.
#[derive(Debug, Clone)]
pub struct Bases {
    /// `%APPDATA%` (roaming).
    pub appdata: PathBuf,
    /// `%USERPROFILE%`.
    pub profile: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launcher {
    /// The official Minecraft Launcher and those that share its `.minecraft`.
    Official,
    Prism,
    CurseForge,
}

/// What one launcher holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub launcher: Launcher,
    /// Game versions (the official launcher's `versions`).
    pub versions: u32,
    /// Instances (builds) of Prism or CurseForge.
    pub instances: u32,
    /// Worlds with a `level.dat`.
    pub worlds: u32,
}

/// Folders right inside `dir` that `keep` accepts; links are not followed.
fn folders(dir: &Path, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .take(MAX_ENTRIES)
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| keep(p))
        .collect()
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn worlds_in(game: &Path) -> usize {
    folders(&game.join("saves"), |w| w.join("level.dat").is_file()).len()
}

/// The game folder of an instance: Prism uses `.minecraft` or `minecraft` inside it,
/// CurseForge the instance folder itself.
fn instance_worlds(instances: &[PathBuf], inner: &[&str]) -> usize {
    instances
        .iter()
        .take(MAX_INSTANCES)
        .map(|i| {
            if inner.is_empty() {
                worlds_in(i)
            } else {
                inner
                    .iter()
                    .map(|name| i.join(name))
                    .find(|g| g.is_dir())
                    .map_or(0, |g| worlds_in(&g))
            }
        })
        .sum()
}

/// What the default places hold; launchers with nothing in them are left out.
pub fn scan(bases: &Bases) -> Vec<Found> {
    let mut found = Vec::new();

    let official = bases.appdata.join(".minecraft");
    let versions = folders(&official.join("versions"), |v| {
        v.file_name()
            .map(|name| v.join(format!("{}.json", name.to_string_lossy())))
            .is_some_and(|json| json.is_file())
    })
    .len();
    let worlds = worlds_in(&official);
    if versions > 0 || worlds > 0 {
        found.push(Found {
            launcher: Launcher::Official,
            versions: count(versions),
            instances: 0,
            worlds: count(worlds),
        });
    }

    let prism = folders(
        &bases.appdata.join("PrismLauncher").join("instances"),
        |i| i.join("instance.cfg").is_file(),
    );
    if !prism.is_empty() {
        found.push(Found {
            launcher: Launcher::Prism,
            versions: 0,
            instances: count(prism.len()),
            worlds: count(instance_worlds(&prism, &[".minecraft", "minecraft"])),
        });
    }

    let curse = folders(
        &bases
            .profile
            .join("curseforge")
            .join("minecraft")
            .join("Instances"),
        |i| i.join("minecraftinstance.json").is_file(),
    );
    if !curse.is_empty() {
        found.push(Found {
            launcher: Launcher::CurseForge,
            versions: 0,
            instances: count(curse.len()),
            worlds: count(instance_worlds(&curse, &[])),
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("setup-found-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(path: PathBuf) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"").unwrap();
    }

    #[test]
    fn nothing_on_a_clean_computer() {
        let dir = temp("clean");
        let bases = Bases {
            appdata: dir.join("Roaming"),
            profile: dir.clone(),
        };
        assert!(scan(&bases).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn counts_versions_instances_and_worlds() {
        let dir = temp("all");
        let roaming = dir.join("Roaming");
        let mc = roaming.join(".minecraft");
        touch(mc.join("versions/1.21.1/1.21.1.json"));
        touch(mc.join("versions/fabric-loader/fabric-loader.json"));
        fs::create_dir_all(mc.join("versions/broken")).unwrap(); // no json: not a version
        touch(mc.join("saves/World/level.dat"));
        touch(mc.join("saves/Other/level.dat"));
        fs::create_dir_all(mc.join("saves/empty")).unwrap();
        touch(mc.join("saves/notes.txt"));
        let prism = roaming.join("PrismLauncher/instances");
        touch(prism.join("Pack/instance.cfg"));
        touch(prism.join("Pack/.minecraft/saves/A/level.dat"));
        touch(prism.join("Vanilla/instance.cfg"));
        touch(prism.join("Vanilla/minecraft/saves/B/level.dat"));
        fs::create_dir_all(prism.join("_LAUNCHER_TEMP")).unwrap();
        let curse = dir.join("curseforge/minecraft/Instances");
        touch(curse.join("RLCraft/minecraftinstance.json"));
        touch(curse.join("RLCraft/saves/C/level.dat"));
        let bases = Bases {
            appdata: roaming,
            profile: dir.clone(),
        };
        assert_eq!(
            scan(&bases),
            vec![
                Found {
                    launcher: Launcher::Official,
                    versions: 2,
                    instances: 0,
                    worlds: 2
                },
                Found {
                    launcher: Launcher::Prism,
                    versions: 0,
                    instances: 2,
                    worlds: 2
                },
                Found {
                    launcher: Launcher::CurseForge,
                    versions: 0,
                    instances: 1,
                    worlds: 1
                },
            ]
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let dir = temp("links");
        let elsewhere = dir.join("elsewhere");
        touch(elsewhere.join("World/level.dat"));
        let mc = dir.join("Roaming/.minecraft");
        fs::create_dir_all(mc.join("saves")).unwrap();
        std::os::unix::fs::symlink(elsewhere.join("World"), mc.join("saves/World")).unwrap();
        let bases = Bases {
            appdata: dir.join("Roaming"),
            profile: dir.clone(),
        };
        assert!(scan(&bases).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
