//! Play of a catalog server with its build of mods.
//!
//! A server whose owner proved the address theirs may give up to four
//! builds: modpack versions of our mods catalog, chosen by the service from
//! the owner's rule. Play of a build installs it as an installation of its
//! own, linked to the server and the build, and brings it to the build's
//! version before each join. The player agrees once to what is installed;
//! a later version asks again only when it changes much: another Minecraft
//! version or loader, more mods, or over 100 MB more to download. The mods
//! the server bans are turned off in that installation before each join, a
//! file the catalog knows by its hash, whoever put it there.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Serialize;

use crate::error::LauncherResult;
use crate::loader::LoaderKind;
use crate::mods::Catalog;
use crate::storage::models::BuildAgreed;
use crate::storage::paths::{DataRoot, InstanceId};

/// More to download than agreed by which a new version asks again.
pub const QUIET_GROWTH: u64 = 100 * 1024 * 1024;
/// Mod files looked at for banned mods at most.
const MAX_LOOKED: usize = 1000;
/// The largest jar hashed to find out which mod it is.
const MAX_JAR: u64 = 512 * 1024 * 1024;

/// A version of a build as the catalog has it, ready to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub game: String,
    pub loader: LoaderKind,
    pub mods: u32,
    pub bytes: u64,
}

/// The installation linked to the build, as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    pub game: String,
    pub loader: Option<LoaderKind>,
    /// The pack version in its game folder; none before the first finished.
    pub installed: Option<String>,
    pub agreed: Option<BuildAgreed>,
}

/// What the player is asked to agree to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildConsent {
    /// What to send back to agree: the version shown.
    pub version: String,
    /// Nothing of this build is installed yet.
    pub first: bool,
    pub mods: u32,
    pub bytes: u64,
    pub game: String,
    pub loader: LoaderKind,
    /// Since what was agreed: another Minecraft version or loader, a new
    /// installation for it.
    pub new_game: bool,
    /// Since what was agreed: mods more, and bytes more to download.
    pub more_mods: u32,
    pub more_bytes: u64,
}

/// What Play of a build does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The installation plays the build's version already.
    Ready,
    /// The pack goes into the installation (again, where it stopped).
    Install,
    /// Another version of the pack, after a backup.
    Update,
    /// The build plays another Minecraft version or loader: a new
    /// installation, the old one let go.
    Move,
    Ask(BuildConsent),
}

impl Offer {
    fn ask(&self, linked: Option<&Linked>) -> Step {
        let agreed = linked.and_then(|l| l.agreed.as_ref());
        Step::Ask(BuildConsent {
            version: self.version.clone(),
            first: linked.is_none_or(|l| l.installed.is_none()),
            mods: self.mods,
            bytes: self.bytes,
            game: self.game.clone(),
            loader: self.loader,
            new_game: linked.is_some_and(|l| !self.fits(l)),
            more_mods: agreed.map_or(0, |a| self.mods.saturating_sub(a.mods)),
            more_bytes: agreed.map_or(0, |a| self.bytes.saturating_sub(a.bytes)),
        })
    }

    fn fits(&self, linked: &Linked) -> bool {
        linked.game == self.game && linked.loader == Some(self.loader)
    }

    /// What the player agrees to by installing it.
    pub fn agreed(&self) -> BuildAgreed {
        BuildAgreed {
            version: self.version.clone(),
            mods: self.mods,
            bytes: self.bytes,
        }
    }
}

/// What Play of `offer` does, given the installation linked to the build and
/// the version the player agreed to now (`accept`), if any.
pub fn step(offer: &Offer, linked: Option<&Linked>, accept: Option<&str>) -> Step {
    let accepted = accept == Some(offer.version.as_str());
    let Some(linked) = linked else {
        return if accepted {
            Step::Install
        } else {
            offer.ask(None)
        };
    };
    if !offer.fits(linked) {
        return if accepted {
            Step::Move
        } else {
            offer.ask(Some(linked))
        };
    }
    let agreed = linked.agreed.as_ref();
    match linked.installed.as_deref() {
        Some(installed) if installed == offer.version => Step::Ready,
        // The first install stopped: it goes on once agreed to.
        None if accepted || agreed.is_some_and(|a| a.version == offer.version) => Step::Install,
        None => offer.ask(Some(linked)),
        Some(_) => {
            let quiet = agreed.is_some_and(|a| {
                offer.mods <= a.mods && offer.bytes <= a.bytes.saturating_add(QUIET_GROWTH)
            });
            if quiet || accepted {
                Step::Update
            } else {
                offer.ask(Some(linked))
            }
        }
    }
}

/// Turns off the mods of `banned` projects in an installation: every jar in
/// its `mods` folder that is on, known by the catalog from its hash, and every
/// one whose file name holds one of `by_name` (banned names the catalog could
/// not be asked about). Returns how many were turned off.
pub async fn keep_banned_off<C: Catalog>(
    catalog: &C,
    root: &DataRoot,
    id: InstanceId,
    banned: &[String],
    by_name: &[String],
) -> LauncherResult<usize> {
    if banned.is_empty() && by_name.is_empty() {
        return Ok(0);
    }
    let by_name: Vec<String> = by_name
        .iter()
        .map(|n| squeezed(n))
        .filter(|n| n.len() >= 3)
        .collect();
    let banned: HashSet<&str> = banned.iter().map(String::as_str).collect();
    let lock = crate::mods::content::load_lock(root, id);
    // What the launcher put there names its project already.
    let known: HashMap<&str, &str> = lock
        .items
        .iter()
        .map(|i| (i.path.as_str(), i.project_id.as_str()))
        .collect();
    let game = root.game_dir(id);
    let mut by_hash: HashMap<String, Vec<String>> = HashMap::new();
    let mut off = Vec::new();
    let mut unknown = Vec::new();
    for path in jars_on(&game).await {
        let relative = format!("mods/{path}");
        let name = squeezed(path.trim_end_matches(".jar"));
        if by_name.iter().any(|n| name.contains(n.as_str())) {
            off.push(relative);
            continue;
        }
        match known.get(relative.as_str()) {
            Some(project) if banned.contains(project) => off.push(relative),
            Some(_) => {}
            None => unknown.push(relative),
        }
    }
    // The game may still run: a jar is read without following a link or waiting on a
    // pipe it left, and away from the async threads.
    let hashed = {
        let game = game.clone();
        tokio::task::spawn_blocking(move || {
            unknown
                .into_iter()
                .filter_map(|relative| {
                    let sha = crate::mods::pack::sha256_in(&game, &relative, MAX_JAR)?;
                    Some((sha, relative))
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default()
    };
    for (sha, relative) in hashed {
        by_hash.entry(sha).or_default().push(relative);
    }
    let hashes: Vec<String> = by_hash.keys().cloned().collect();
    for chunk in hashes.chunks(200) {
        for found in catalog.lookup(chunk).await? {
            if banned.contains(found.project_id.as_str())
                && let Some(paths) = by_hash.remove(&found.hash)
            {
                off.extend(paths);
            }
        }
    }
    for path in &off {
        crate::mods::content::set_enabled(root, id, path, false)?;
    }
    Ok(off.len())
}

/// A name in lower case with only its letters and digits, as a project's name
/// and its file's name are compared (`Free-Cam`, `freecam_fabric-1.2`).
fn squeezed(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Names of the jars that are on in a game folder's `mods`, at most `MAX_LOOKED`; none
/// when `mods` is a link the game left in its place.
async fn jars_on(game: &Path) -> Vec<String> {
    let game = game.to_path_buf();
    tokio::task::spawn_blocking(move || listed(&game))
        .await
        .unwrap_or_default()
}

fn listed(game: &Path) -> Vec<String> {
    if !crate::sandbox::plain_way(game, Path::new("mods/x")) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(game.join("mods")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".jar") && crate::mods::content::plain_name(name))
        .collect();
    names.sort();
    names.truncate(MAX_LOOKED);
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest as _;

    fn offer(version: &str, mods: u32, bytes: u64) -> Offer {
        Offer {
            version: version.into(),
            game: "1.21.1".into(),
            loader: LoaderKind::Fabric,
            mods,
            bytes,
        }
    }

    fn linked(installed: Option<&str>, agreed: Option<(&str, u32, u64)>) -> Linked {
        Linked {
            game: "1.21.1".into(),
            loader: Some(LoaderKind::Fabric),
            installed: installed.map(str::to_owned),
            agreed: agreed.map(|(version, mods, bytes)| BuildAgreed {
                version: version.into(),
                mods,
                bytes,
            }),
        }
    }

    #[test]
    fn the_first_play_asks_and_installs_only_what_was_shown() {
        let new = offer("v2", 60, 400 << 20);
        let Step::Ask(consent) = step(&new, None, None) else {
            panic!("asks");
        };
        assert!(consent.first && !consent.new_game);
        assert_eq!((consent.version.as_str(), consent.mods), ("v2", 60));
        // A yes to another version is no yes.
        assert!(matches!(step(&new, None, Some("v1")), Step::Ask(_)));
        assert_eq!(step(&new, None, Some("v2")), Step::Install);
    }

    #[test]
    fn small_updates_go_quietly_and_big_ones_ask_again() {
        let agreed = Some(("v1", 60, 400 << 20));
        let have = linked(Some("v1"), agreed);
        assert_eq!(
            step(&offer("v1", 60, 400 << 20), Some(&have), None),
            Step::Ready
        );
        // The same mods, a little more to download.
        assert_eq!(
            step(&offer("v2", 60, 450 << 20), Some(&have), None),
            Step::Update
        );
        assert_eq!(
            step(&offer("v2", 55, 300 << 20), Some(&have), None),
            Step::Update
        );
        // A new mod, or over 100 MB more.
        let Step::Ask(more) = step(&offer("v2", 61, 400 << 20), Some(&have), None) else {
            panic!("asks");
        };
        assert_eq!((more.first, more.more_mods), (false, 1));
        let Step::Ask(bigger) = step(&offer("v2", 60, 601 << 20), Some(&have), None) else {
            panic!("asks");
        };
        assert_eq!(bigger.more_bytes, 201 << 20);
        assert_eq!(
            step(&offer("v2", 61, 400 << 20), Some(&have), Some("v2")),
            Step::Update
        );
    }

    #[test]
    fn another_game_or_loader_asks_and_moves_to_a_new_installation() {
        let have = linked(Some("v1"), Some(("v1", 60, 1)));
        let mut newer = offer("v2", 60, 1);
        newer.game = "1.21.4".into();
        let Step::Ask(consent) = step(&newer, Some(&have), None) else {
            panic!("asks");
        };
        assert!(consent.new_game);
        assert_eq!(step(&newer, Some(&have), Some("v2")), Step::Move);
        let mut other = offer("v2", 60, 1);
        other.loader = LoaderKind::NeoForge;
        assert!(matches!(step(&other, Some(&have), None), Step::Ask(_)));
    }

    #[test]
    fn a_first_install_that_stopped_goes_on_once_agreed() {
        let stopped = linked(None, Some(("v1", 60, 1)));
        assert_eq!(
            step(&offer("v1", 60, 1), Some(&stopped), None),
            Step::Install
        );
        // Agreed to an older version that never finished: asks for this one.
        assert!(matches!(
            step(&offer("v2", 60, 1), Some(&stopped), None),
            Step::Ask(_)
        ));
        let never = linked(None, None);
        assert!(matches!(
            step(&offer("v1", 60, 1), Some(&never), None),
            Step::Ask(_)
        ));
    }

    /// The catalog: projects by the SHA-256 of their files.
    struct Fake(HashMap<String, String>);

    impl Catalog for Fake {
        async fn version(&self, _id: &str) -> LauncherResult<crate::mods::Version> {
            Err(crate::error::LauncherError::invalid_input("none"))
        }

        async fn project(&self, _id: &str) -> LauncherResult<crate::mods::Project> {
            Err(crate::error::LauncherError::invalid_input("none"))
        }

        async fn versions(
            &self,
            _project: &str,
            _game: Option<&str>,
            _loader: Option<&str>,
        ) -> LauncherResult<Vec<crate::mods::Version>> {
            Ok(Vec::new())
        }

        async fn fetch(&self, _id: &str) -> LauncherResult<()> {
            Ok(())
        }

        async fn lookup(&self, hashes: &[String]) -> LauncherResult<Vec<crate::mods::Found>> {
            Ok(hashes
                .iter()
                .filter_map(|h| {
                    Some(crate::mods::Found {
                        hash: h.clone(),
                        project_id: self.0.get(h)?.clone(),
                        ..crate::mods::Found::default()
                    })
                })
                .collect())
        }
    }

    #[tokio::test]
    async fn banned_mods_are_turned_off_whoever_put_them_there() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let id = InstanceId::generate();
        let mods = root.game_dir(id).join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        let mut known = HashMap::new();
        for (name, bytes, project) in [
            ("freecam-renamed.jar", &b"freecam"[..], Some("banned")),
            ("sodium.jar", &b"sodium"[..], Some("fine")),
            ("mine.jar", &b"my own"[..], None),
        ] {
            std::fs::write(mods.join(name), bytes).unwrap();
            if let Some(project) = project {
                known.insert(hex::encode(sha2::Sha256::digest(bytes)), project.to_owned());
            }
        }
        // Already off, and not a jar: left as they are.
        std::fs::write(mods.join("old.jar.disabled"), b"freecam").unwrap();
        std::fs::write(mods.join("notes.txt"), b"freecam").unwrap();
        let catalog = Fake(known);
        let banned = ["banned".to_owned()];
        assert_eq!(
            keep_banned_off(&catalog, &root, id, &banned, &[])
                .await
                .unwrap(),
            1
        );
        let mut left: Vec<String> = std::fs::read_dir(&mods)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "freecam-renamed.jar.disabled",
                "mine.jar",
                "notes.txt",
                "old.jar.disabled",
                "sodium.jar"
            ]
        );
        // Again: nothing more to do; and no rules, nothing looked at.
        assert_eq!(
            keep_banned_off(&catalog, &root, id, &banned, &[])
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            keep_banned_off(&catalog, &root, id, &[], &[])
                .await
                .unwrap(),
            0
        );
        // The catalog could not be asked about a name: its files go off by their names.
        std::fs::write(mods.join("Mine_Fabric-2.0.jar"), b"other").unwrap();
        assert_eq!(
            keep_banned_off(&catalog, &root, id, &[], &["mine".to_owned()])
                .await
                .unwrap(),
            2
        );
        assert!(mods.join("mine.jar.disabled").is_file());
        assert!(mods.join("Mine_Fabric-2.0.jar.disabled").is_file());
        assert!(mods.join("sodium.jar").is_file());
    }

    /// A game in the sandbox may still run: a `mods` it swapped for a link is not
    /// listed, and a jar it swapped for a pipe is passed over at once.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_linked_mods_folder_or_a_pipe_is_never_read() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        std::fs::create_dir_all(&game).unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("freecam.jar"), b"freecam").unwrap();
        let known = HashMap::from([(
            hex::encode(sha2::Sha256::digest(b"freecam")),
            "banned".to_owned(),
        )]);
        let catalog = Fake(known);
        let banned = ["banned".to_owned()];
        std::os::unix::fs::symlink(&outside, game.join("mods")).unwrap();
        assert_eq!(
            keep_banned_off(&catalog, &root, id, &banned, &[])
                .await
                .unwrap(),
            0
        );
        assert!(outside.join("freecam.jar").exists());
        // A pipe in place of a jar, named as one.
        std::fs::remove_file(game.join("mods")).unwrap();
        std::fs::create_dir_all(game.join("mods")).unwrap();
        crate::test_script::fifo(game.join("mods/pipe.jar"));
        let started = std::time::Instant::now();
        assert!(crate::mods::pack::sha256_in(&game, "mods/pipe.jar", MAX_JAR).is_none());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let done = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            keep_banned_off(&catalog, &root, id, &banned, &[]),
        )
        .await;
        assert_eq!(done.expect("returns at once").unwrap(), 0);
    }

    #[test]
    fn nothing_agreed_asks_before_any_update() {
        let have = linked(Some("v1"), None);
        assert!(matches!(
            step(&offer("v2", 1, 1), Some(&have), None),
            Step::Ask(_)
        ));
    }
}
