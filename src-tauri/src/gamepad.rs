//! "Gamepad": one switch per installation that brings a mod for game
//! controllers from our catalog, and takes back exactly what it added.
//!
//! - The mod is the first of [`MODS`] the catalog has a fitting version of:
//!   Controlify (Fabric, Quilt, NeoForge), MidnightControls (Fabric, Quilt),
//!   Controllable (Forge, NeoForge). It comes through the content installer
//!   (hashes, quarantine, lock) with what it needs.
//! - Controlify before 2.2.0 downloads SDL from the internet when the game
//!   starts; such versions are never picked, MidnightControls takes their place.
//! - A folder that has any controller mod already (by its jar's mod ID) gets no
//!   second one.
//! - An installation without a mod loader gets Fabric (variant A): the switch
//!   puts it in, and turning the switch off takes it out again when the mods
//!   folder holds nothing else.

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::loader::LoaderKind;
use crate::mods::content::LocalJar;
use crate::smooth::AddedMod;

/// Files one turn-on adds at most, with what they need.
pub const MAX_ADDED: usize = 16;

/// A controller mod of the catalog.
pub struct GamepadMod {
    /// The catalog project and the name kept in the record.
    pub project: &'static str,
    pub title: &'static str,
    /// The lowest version number taken: older ones download native code.
    pub from: Option<(u64, u64, u64)>,
}

/// Tried in order; the first with a fitting version wins.
pub const MODS: &[GamepadMod] = &[
    GamepadMod {
        project: "controlify",
        title: "Controlify",
        from: Some((2, 2, 0)),
    },
    GamepadMod {
        project: "midnightcontrols",
        title: "MidnightControls",
        from: None,
    },
    GamepadMod {
        project: "controllable",
        title: "Controllable",
        from: None,
    },
];

/// Mod IDs that mean the folder has a controller mod already.
pub const KNOWN_IDS: &[&str] = &[
    "controlify",
    "midnightcontrols",
    "lambdacontrols",
    "controllable",
];

/// What "Gamepad" added to an installation, kept with it until it is turned off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GamepadRecord {
    pub since: DateTime<Utc>,
    /// The controller mod: one of [`MODS`]' projects, or the mod ID of the one
    /// the folder had already.
    pub part: String,
    /// The folder had a controller mod already; nothing was added.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub there: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<AddedMod>,
    /// Fabric was put in by the switch (variant A) and goes with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loader_added: bool,
}

/// The first three numbers of a version (`3.0.1+lts`, `2.1.2`, `1.2.1+1.19.4`).
pub fn leading_number(number: &str) -> Option<(u64, u64, u64)> {
    let head = number
        .split(|c: char| c == '+' || c == '-' || c.is_whitespace())
        .find(|part| part.starts_with(|c: char| c.is_ascii_digit()))?;
    let mut parts = head.split('.').map(|p| {
        let digits: String = p.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u64>().ok()
    });
    let major = parts.next()??;
    let minor = parts.next().flatten().unwrap_or(0);
    let patch = parts.next().flatten().unwrap_or(0);
    Some((major, minor, patch))
}

/// A version of `entry` that may be installed.
pub fn accepted(entry: &GamepadMod, number: &str) -> bool {
    match entry.from {
        None => true,
        Some(from) => leading_number(number).is_some_and(|n| n >= from),
    }
}

/// The controller mod the catalog has for `target`: the first of [`MODS`] with a
/// version that may be installed, and that version's id.
pub async fn pick<C: crate::mods::Catalog>(
    catalog: &C,
    target: &crate::mods::content::Target,
    phone: Option<&OnPhone>,
) -> crate::error::LauncherResult<Option<(&'static GamepadMod, String)>> {
    use crate::mods::content;
    for entry in MODS {
        if phone.is_some_and(|p| p.stops(entry.project, &target.game)) {
            continue;
        }
        let found = match content::fitting(catalog, entry.project, "mod", target).await {
            Ok(found) => found,
            // A project the catalog does not have: the next one.
            Err(e) if e.code == crate::error::ErrorCode::InvalidInput => continue,
            Err(e) => return Err(e),
        };
        let taken: Vec<_> = found
            .into_iter()
            .filter(|v| accepted(entry, &v.number))
            .collect();
        if let Some(best) = content::best(&taken) {
            return Ok(Some((entry, best.id.clone())));
        }
    }
    Ok(None)
}

/// Games whose Controllable has its gamepad library for computers only.
const STOPS_CONTROLLABLE: &[&str] = &[
    "1.12.2", "1.13.2", "1.14.2", "1.14.3", "1.14.4", "1.15", "1.15.1", "1.15.2", "1.16.1",
    "1.16.2",
];

/// Which controller mods stop a phone's game at start (`gamepadPhone` of the signed
/// `mod-knowledge`, with [`OnPhone::built_in`] behind it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnPhone {
    /// Mods that do not start without a native library of their own.
    needs_library: Vec<String>,
    /// Mods with no version that starts in a game: the mod and its games.
    stops: Vec<(String, Vec<String>)>,
}

impl OnPhone {
    /// The list in use; none on a computer.
    pub fn in_use() -> Option<Self> {
        cfg!(target_os = "android").then(crate::signed_data::mod_knowledge::gamepad_phone)
    }

    /// The same as `shared/mod-knowledge.json`, which a test checks.
    pub fn built_in() -> Self {
        let games = STOPS_CONTROLLABLE.iter().map(|&g| g.to_owned()).collect();
        Self {
            needs_library: vec!["controllable".to_owned()],
            stops: vec![("controllable".to_owned(), games)],
        }
    }

    pub fn new(needs_library: Vec<String>, stops: Vec<(String, Vec<String>)>) -> Self {
        Self {
            needs_library,
            stops,
        }
    }

    /// No version of `project` starts in `game`.
    fn stops(&self, project: &str, game: &str) -> bool {
        self.stops
            .iter()
            .any(|(id, games)| id == project && games.iter().any(|g| g == game))
    }

    /// Nothing to turn on: Controllable is the only controller mod for Forge.
    pub fn none_for(&self, game: &str, loader: Option<LoaderKind>) -> bool {
        loader == Some(LoaderKind::Forge) && self.stops("controllable", game)
    }

    /// The jar added for `project` would stop the game: it needs its native library, has
    /// it for computers only, and we have none for phones in its place.
    pub fn stopped_by(&self, project: &str, local: &[LocalJar]) -> bool {
        self.needs_library.iter().any(|id| id == project)
            && local.iter().any(|jar| {
                jar.natives.computers_only()
                    && jar
                        .manifests
                        .iter()
                        .flat_map(|m| &m.mods)
                        .any(|m| !m.nested && m.id == project)
            })
    }
}

/// The controller mod the folder has already, by its mod ID.
pub fn present(local: &[LocalJar]) -> Option<String> {
    // And those our server knows of since this launcher was built.
    let more = crate::signed_data::mod_knowledge::gamepad_has();
    local.iter().find_map(|jar| {
        jar.manifests.iter().find_map(|m| {
            m.mods
                .iter()
                .find(|p| KNOWN_IDS.contains(&p.id.as_str()) || more.contains(&p.id))
                .map(|p| p.id.clone())
        })
    })
}

/// Loaders a controller mod may run on: the switch has nothing for OptiFine
/// or LiteLoader alone, nor a mod checked on Cleanroom or lwjgl3ify, and adds
/// Fabric to an installation without a loader.
pub fn usable(loader: Option<LoaderKind>) -> bool {
    !matches!(
        loader,
        Some(
            LoaderKind::OptiFine
                | LoaderKind::LiteLoader
                | LoaderKind::Cleanroom
                | LoaderKind::Lwjgl3ify
        )
    )
}

/// Whether the mods folder holds anything once the switch's own files are gone:
/// only then does the Fabric it added stay. Our skins mod's jar, put there at
/// launch, does not count; a folder that cannot be read keeps Fabric.
pub fn others_in_mods(game: &Path) -> bool {
    let entries = match std::fs::read_dir(game.join("mods")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => return true,
    };
    for entry in entries {
        let Ok(entry) = entry else { return true };
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return true;
        };
        if name.starts_with('.') || crate::skins_mod::is_ours(name) {
            continue;
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jar(path: &str, id: &str) -> LocalJar {
        LocalJar {
            natives: mod_meta::Natives::default(),
            path: path.to_owned(),
            manifests: vec![mod_meta::Manifest {
                loader: mod_meta::Loader::Fabric,
                mcmod: false,
                mods: vec![mod_meta::Provided {
                    id: id.to_owned(),
                    version: Some("1.0.0".to_owned()),
                    name: None,
                    nested: false,
                    side: mod_meta::Side::default(),
                    alias: false,
                }],
                needs: vec![],
                breaks: vec![],
            }],
        }
    }

    #[test]
    fn a_mod_with_a_library_for_computers_only_stops_a_phone() {
        let mut own = jar("mods/controllable-0.11.2-1.12.2.jar", "controllable");
        let phone = OnPhone::built_in();
        // 0.16 to 0.18 bring no library of their own.
        assert!(!phone.stopped_by("controllable", std::slice::from_ref(&own)));
        own.natives = mod_meta::Natives::from_words(["windows", "macos", "linux"]);
        assert!(phone.stopped_by("controllable", std::slice::from_ref(&own)));
        // Controlify plays on without its library, and another mod's is not its own.
        own.manifests[0].mods[0].id = "controlify".to_owned();
        assert!(!phone.stopped_by("controlify", std::slice::from_ref(&own)));
        assert!(!phone.stopped_by("controllable", &[own]));
    }

    #[test]
    fn version_numbers_are_read_from_the_start() {
        assert_eq!(leading_number("3.0.1+lts"), Some((3, 0, 1)));
        assert_eq!(leading_number("2.1.2"), Some((2, 1, 2)));
        assert_eq!(leading_number("1.2.1+1.19.4"), Some((1, 2, 1)));
        assert_eq!(leading_number("3.5.3+mc26.1"), Some((3, 5, 3)));
        assert_eq!(leading_number("3.0.0-beta.3"), Some((3, 0, 0)));
        assert_eq!(leading_number("Controllable 0.21.9"), Some((0, 21, 9)));
        assert_eq!(leading_number("2"), Some((2, 0, 0)));
        assert_eq!(leading_number(""), None);
        assert_eq!(leading_number("beta"), None);
        assert_eq!(leading_number("99999999999999999999999.1"), None);
    }

    #[test]
    fn controlify_that_downloads_sdl_is_never_taken() {
        let controlify = &MODS[0];
        assert_eq!(controlify.project, "controlify");
        assert!(!accepted(controlify, "2.1.2"));
        assert!(!accepted(controlify, "1.2.1+1.19.4"));
        assert!(!accepted(controlify, "nonsense"));
        assert!(accepted(controlify, "2.2.0"));
        assert!(accepted(controlify, "3.0.1+lts"));
        assert!(accepted(&MODS[1], "1.9.4+1.20"));
        assert!(accepted(&MODS[2], "Controllable 0.11.2"));
    }

    /// The catalog: versions as (project, number, game, loader).
    struct Fake(Vec<(&'static str, &'static str, &'static str, &'static str)>);

    impl crate::mods::Catalog for Fake {
        async fn version(&self, _id: &str) -> crate::error::LauncherResult<crate::mods::Version> {
            Err(crate::error::LauncherError::invalid_input("none"))
        }

        async fn project(&self, _id: &str) -> crate::error::LauncherResult<crate::mods::Project> {
            Err(crate::error::LauncherError::invalid_input("none"))
        }

        async fn versions(
            &self,
            project: &str,
            game: Option<&str>,
            loader: Option<&str>,
        ) -> crate::error::LauncherResult<Vec<crate::mods::Version>> {
            Ok(self
                .0
                .iter()
                .filter(|(p, _, g, l)| {
                    *p == project && game.is_none_or(|x| x == *g) && loader.is_none_or(|x| x == *l)
                })
                .map(|(p, n, g, l)| crate::mods::Version {
                    id: format!("{p}-{n}"),
                    project_id: (*p).to_owned(),
                    number: (*n).to_owned(),
                    name: (*n).to_owned(),
                    changelog: vec![],
                    channel: "release".to_owned(),
                    published: 0,
                    downloads: 0,
                    saved: "all".to_owned(),
                    games: vec![(*g).to_owned()],
                    loaders: vec![(*l).to_owned()],
                    files: vec![],
                    dependencies: vec![],
                    gone_at: None,
                    source: None,
                    phone: Vec::new(),
                    phone_fail: Vec::new(),
                    pc_only: Vec::new(),
                    phone_risks: Vec::new(),
                    native_targets: Vec::new(),
                    incompatible_os: Vec::new(),
                    native_compat: "ok",
                    native_platforms: Vec::new(),
                    pack_check: None,
                })
                .collect())
        }

        async fn fetch(&self, _id: &str) -> crate::error::LauncherResult<()> {
            Ok(())
        }

        async fn lookup(
            &self,
            _hashes: &[String],
        ) -> crate::error::LauncherResult<Vec<crate::mods::Found>> {
            Ok(vec![])
        }
    }

    fn target(game: &str, loader: LoaderKind) -> crate::mods::content::Target {
        crate::mods::content::Target {
            game: game.to_owned(),
            loader: Some(loader),
            loader_version: Some("1".to_owned()),
        }
    }

    #[tokio::test]
    async fn the_first_mod_with_a_safe_version_is_picked() {
        let catalog = Fake(vec![
            ("controlify", "3.0.1+lts", "1.21.4", "fabric"),
            ("controlify", "2.1.2", "1.20.1", "fabric"),
            ("midnightcontrols", "1.9.4+1.20", "1.20.1", "fabric"),
            ("controlify", "3.0.1+lts", "1.21.1", "neoforge"),
            ("controllable", "Controllable 0.21.9", "1.20.1", "forge"),
        ]);
        let picked = |game, loader| {
            let target = target(game, loader);
            let catalog = &catalog;
            async move {
                pick(catalog, &target, None)
                    .await
                    .unwrap()
                    .map(|(m, v)| (m.project, v))
            }
        };
        assert_eq!(
            picked("1.21.4", LoaderKind::Fabric).await,
            Some(("controlify", "controlify-3.0.1+lts".to_owned()))
        );
        // Controlify 2.1.2 would download SDL: MidnightControls instead.
        assert_eq!(
            picked("1.20.1", LoaderKind::Fabric).await,
            Some(("midnightcontrols", "midnightcontrols-1.9.4+1.20".to_owned()))
        );
        assert_eq!(
            picked("1.21.1", LoaderKind::NeoForge).await.map(|p| p.0),
            Some("controlify")
        );
        assert_eq!(
            picked("1.20.1", LoaderKind::Forge).await.map(|p| p.0),
            Some("controllable")
        );
        assert_eq!(picked("1.8.9", LoaderKind::Forge).await, None);
    }

    #[tokio::test]
    async fn a_phone_gets_no_mod_that_stops_its_game() {
        let phone = OnPhone::built_in();
        let catalog = Fake(vec![
            ("controllable", "Controllable 0.11.2", "1.12.2", "forge"),
            ("controllable", "Controllable 0.16.5", "1.16.5", "forge"),
        ]);
        let (old, new) = (
            target("1.12.2", LoaderKind::Forge),
            target("1.16.5", LoaderKind::Forge),
        );
        assert!(pick(&catalog, &old, Some(&phone)).await.unwrap().is_none());
        assert!(pick(&catalog, &old, None).await.unwrap().is_some());
        assert!(pick(&catalog, &new, Some(&phone)).await.unwrap().is_some());
        assert!(phone.none_for("1.12.2", Some(LoaderKind::Forge)));
        assert!(!phone.none_for("1.16.5", Some(LoaderKind::Forge)));
        assert!(!phone.none_for("1.12.2", None));
    }

    #[test]
    fn a_controller_mod_the_folder_has_is_found() {
        assert_eq!(present(&[]), None);
        assert_eq!(present(&[jar("mods/sodium.jar", "sodium")]), None);
        assert_eq!(
            present(&[
                jar("mods/sodium.jar", "sodium"),
                jar("mods/lc.jar", "lambdacontrols")
            ]),
            Some("lambdacontrols".to_owned())
        );
    }

    #[test]
    fn optifine_alone_takes_no_controller_mod() {
        assert!(usable(None));
        assert!(usable(Some(LoaderKind::Fabric)));
        assert!(usable(Some(LoaderKind::Forge)));
        assert!(!usable(Some(LoaderKind::OptiFine)));
        assert!(!usable(Some(LoaderKind::LiteLoader)));
        assert!(!usable(Some(LoaderKind::Cleanroom)));
    }

    #[test]
    fn fabric_stays_only_for_other_mods() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!others_in_mods(dir.path()));
        let mods = dir.path().join("mods");
        std::fs::create_dir(&mods).unwrap();
        assert!(!others_in_mods(dir.path()));
        std::fs::write(mods.join(".DS_Store"), b"").unwrap();
        std::fs::write(mods.join("fenekskins-1.0.0-fabric.jar"), b"").unwrap();
        assert!(!others_in_mods(dir.path()));
        std::fs::write(mods.join("sodium.jar.disabled"), b"").unwrap();
        assert!(others_in_mods(dir.path()));
    }

    #[test]
    fn a_record_reads_back_and_refuses_junk() {
        let record = GamepadRecord {
            since: Utc::now(),
            part: "controlify".to_owned(),
            there: false,
            mods: vec![AddedMod {
                path: "mods/controlify.jar".to_owned(),
                title: "Controlify".to_owned(),
                number: "3.0.1+lts".to_owned(),
            }],
            loader_added: true,
        };
        let text = serde_json::to_string(&record).unwrap();
        assert_eq!(
            serde_json::from_str::<GamepadRecord>(&text).unwrap(),
            record
        );
        assert!(
            serde_json::from_str::<GamepadRecord>(
                r#"{"since":"2026-11-09T00:00:00Z","part":"x","evil":1}"#
            )
            .is_err()
        );
    }
}
