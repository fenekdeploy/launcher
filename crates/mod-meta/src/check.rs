//! Whether a set of jars starts on a game version, loader and Java, as the
//! loader would see it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{Loader, Manifest, Side, allows, compare};

/// Where the jars go.
#[derive(Debug, Clone, Copy)]
pub struct Setup<'a> {
    pub game: &'a str,
    pub loader: Loader,
    /// `None`: not known, and what mods ask of it is not checked.
    pub loader_version: Option<&'a str>,
    /// Java's major version, if known.
    pub java: Option<u32>,
    /// `Client` for a game, `Server` for a world's server.
    pub side: Side,
}

/// A jar of the set: its file name and what [`crate::read`] found in it.
#[derive(Debug, Clone, Copy)]
pub struct Jar<'a> {
    pub file: &'a str,
    pub manifests: &'a [Manifest],
}

/// Why a set does not start. `file` is the jar that says so; `from` the jar
/// that gives the mod found (`None`: the game, the loader or Java).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Problem {
    /// `by` needs `id`, which is not there.
    Missing {
        file: String,
        by: String,
        id: String,
        versions: Vec<String>,
    },
    /// `by` needs `id` in `versions`, and `found` is there.
    Wrong {
        file: String,
        by: String,
        id: String,
        versions: Vec<String>,
        found: String,
        from: Option<String>,
    },
    /// `by` does not start with `id`, which is there.
    Breaks {
        file: String,
        by: String,
        id: String,
        found: Option<String>,
        from: Option<String>,
    },
    /// Two files are the same mod.
    Twice { id: String, files: Vec<String> },
    /// A jar made for another loader only.
    OtherLoader { file: String, loader: Loader },
}

/// The descriptor of a jar that `loader` reads: Quilt also reads Fabric's,
/// and NeoForge for 1.20.1 still Forge's.
pub fn for_loader<'m>(
    manifests: &'m [Manifest],
    loader: Loader,
    game: &str,
) -> Option<&'m Manifest> {
    let find = |l: Loader| manifests.iter().find(|m| m.loader == l && !m.mcmod);
    // Forge before 1.13 reads `mcmod.info` only; later ones read it only without a
    // `mods.toml` (and then find the jar is not theirs).
    let forge = |old: bool| {
        let mcmod = manifests
            .iter()
            .find(|m| m.loader == Loader::Forge && m.mcmod);
        if old {
            mcmod.or_else(|| find(Loader::Forge))
        } else {
            find(Loader::Forge).or(mcmod)
        }
    };
    match loader {
        Loader::Quilt => find(Loader::Quilt).or_else(|| find(Loader::Fabric)),
        Loader::NeoForge => {
            find(Loader::NeoForge).or_else(|| (game == "1.20.1").then(|| forge(false)).flatten())
        }
        Loader::Forge => forge(before_1_13(game)),
        other => find(other),
    }
}

/// A release before 1.13 (`1.12.2`, `1.7.10`, `b1.7.3`): the games whose Forge
/// reads `mcmod.info`. Snapshots and anything not read so are later ones.
fn before_1_13(game: &str) -> bool {
    let mut parts = game.split('.');
    parts.next() == Some("1")
        && parts
            .next()
            .and_then(|minor| minor.parse::<u32>().ok())
            .is_some_and(|minor| minor < 13)
}

/// A release from 1.18 on, or a snapshot: the games whose Forge keeps the newest
/// of the jars whose first mod is the same.
fn from_1_18(game: &str) -> bool {
    let mut parts = game.split('.');
    match (parts.next(), parts.next().map(str::parse::<u32>)) {
        (Some("1"), Some(Ok(minor))) => minor >= 18,
        (Some("1"), _) => false,
        _ => !game.starts_with(['a', 'b', 'c', 'r', 'i']),
    }
}

struct Giver<'a> {
    version: Option<&'a str>,
    file: Option<&'a str>,
    nested: bool,
    /// Named only by `mcmod.info`, which Forge before 1.13 reads for names: what
    /// it matches against is the `@Mod` in the code, so two jars may well name
    /// the same (`examplemod`, Statues copying Chisel's).
    mcmod: bool,
    /// The jar's own first mod.
    first: bool,
}

/// Two mods known not to start together though neither jar says so (the
/// catalog's list): reported as `a` breaking `b`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clash {
    pub a: String,
    pub b: String,
}

/// The clashes known when this was built; the catalog's owner keeps the list
/// that is used, starting from these.
pub const CLASHES: &[(&str, &str)] = &[
    ("sodium", crate::jar::OPTIFINE),
    ("iris", crate::jar::OPTIFINE),
    ("embeddium", crate::jar::OPTIFINE),
    ("rubidium", crate::jar::OPTIFINE),
    ("oculus", crate::jar::OPTIFINE),
];

impl Clash {
    /// Whether both are mod IDs as the reader cleans them, and not the same.
    pub fn is_clean(&self) -> bool {
        let id = |id: &str| crate::jar::clean_id(id).as_deref() == Some(id);
        id(&self.a) && id(&self.b) && self.a != self.b
    }
}

/// [`CLASHES`] as a list.
pub fn clashes() -> Vec<Clash> {
    CLASHES
        .iter()
        .map(|(a, b)| Clash {
            a: (*a).to_owned(),
            b: (*b).to_owned(),
        })
        .collect()
}

/// The versions of the game or the loader a loader also takes where a mod
/// asks for them, beside its own (FML's `VersionSupportMatrix`): Forge on
/// 1.19.2 takes mods made for 1.19.1 and Forge 42.0.9, on 1.20.1 those for
/// Forge 47.1.79, on 1.21.1 those for 1.21 and Forge 51.0.33; NeoForge on
/// 1.21.1 those for 1.21 and NeoForge 21.0.166, on 1.21.8 those for 1.21.7
/// and NeoForge 21.7.26-beta.
fn also_taken(setup: &Setup<'_>, id: &str) -> &'static [&'static str] {
    match (setup.loader, setup.game, id) {
        (Loader::Forge, "1.19.2", "minecraft") => &["1.19.1"],
        (Loader::Forge, "1.19.2", "forge") => &["42.0.9"],
        (Loader::Forge, "1.20.1", "forge") => &["47.1.79"],
        (Loader::Forge, "1.21.1", "minecraft") => &["1.21"],
        (Loader::Forge, "1.21.1", "forge") => &["51.0.33"],
        (Loader::NeoForge, "1.21.1", "minecraft") => &["1.21"],
        (Loader::NeoForge, "1.21.1", "neoforge") => &["21.0.166"],
        (Loader::NeoForge, "1.21.8", "minecraft") => &["1.21.7"],
        (Loader::NeoForge, "1.21.8", "neoforge") => &["21.7.26-beta"],
        _ => &[],
    }
}

/// FML's newest version in NeoForge for each game, from NeoForge's installers
/// (2026-11-25): the version of its language providers (`javafml`), which a
/// `mods.toml` asks for in `loaderVersion`. A game not here is not checked.
const NEOFORGE_FML: &[(&str, &str)] = &[
    ("1.20.2", "1.0.16"),
    ("1.20.3", "1.0.16"),
    ("1.20.4", "2.0.17"),
    ("1.20.5", "3.0.18"),
    ("1.20.6", "3.0.45"),
    ("1.21", "4.0.23"),
    ("1.21.1", "4.0.45"),
    ("1.21.2", "4.0.29"),
    ("1.21.3", "5.0.8"),
    ("1.21.4", "6.0.18"),
    ("1.21.5", "7.0.13"),
    ("1.21.6", "9.0.2"),
    ("1.21.7", "9.0.14"),
    ("1.21.8", "9.0.18"),
    ("1.21.9", "10.0.14"),
    ("1.21.10", "10.0.32"),
    ("1.21.11", "10.0.36"),
    ("26.1", "11.0.15"),
    ("26.2", "11.0.16"),
    ("26.3", "12.0.17"),
];

/// The version of the language providers here: on Forge (and NeoForge for
/// 1.20.1, which is Forge's) its major version, on NeoForge its FML's.
fn language_version(setup: &Setup<'_>) -> Option<String> {
    match setup.loader {
        Loader::NeoForge if setup.game != "1.20.1" => NEOFORGE_FML
            .iter()
            .find(|(game, _)| *game == setup.game)
            .map(|(_, fml)| (*fml).to_owned()),
        Loader::Forge | Loader::NeoForge => setup
            .loader_version
            .and_then(|v| v.split(['.', '-']).next())
            .filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_owned),
        _ => None,
    }
}

/// Everything in the way of the set starting; none when it should.
pub fn check(setup: &Setup<'_>, jars: &[Jar<'_>]) -> Vec<Problem> {
    check_with(setup, jars, &[])
}

/// [`check`], with clashes known from elsewhere.
pub fn check_with(setup: &Setup<'_>, jars: &[Jar<'_>], clashes: &[Clash]) -> Vec<Problem> {
    let java = setup.java.map(|j| j.to_string());
    let language = language_version(setup);
    let mut given: BTreeMap<&str, Vec<Giver<'_>>> = BTreeMap::new();
    // What the game, the loader and Java give; loaders of today carry
    // MixinExtras.
    let mut own: Vec<(&str, Option<&str>)> = vec![
        ("minecraft", Some(setup.game)),
        (setup.loader.id(), setup.loader_version),
        ("java", java.as_deref()),
        ("mixinextras", None),
    ];
    if matches!(setup.loader, Loader::Forge | Loader::NeoForge) {
        for provider in crate::jar::LANGUAGE_PROVIDERS {
            own.push((provider, language.as_deref()));
        }
    }
    match setup.loader {
        Loader::Quilt => own.push(("fabricloader", None)),
        Loader::NeoForge if setup.game == "1.20.1" => own.push(("forge", setup.loader_version)),
        _ => {}
    }
    for (id, version) in own {
        given.entry(id).or_default().push(Giver {
            version,
            file: None,
            nested: false,
            mcmod: false,
            first: false,
        });
    }

    let mut problems = Vec::new();
    let mut chosen: Vec<(&str, &Manifest)> = Vec::new();
    for jar in jars {
        if jar.manifests.is_empty() {
            continue;
        }
        match for_loader(jar.manifests, setup.loader, setup.game) {
            Some(m) => chosen.push((jar.file, m)),
            None => problems.push(Problem::OtherLoader {
                file: jar.file.to_owned(),
                loader: jar.manifests[0].loader,
            }),
        }
    }
    for (file, m) in &chosen {
        for (at, p) in m.mods.iter().enumerate() {
            if !p.side.applies(setup.side) {
                continue;
            }
            given.entry(&p.id).or_default().push(Giver {
                version: p.version.as_deref(),
                file: Some(file),
                nested: p.nested,
                mcmod: m.mcmod,
                first: at == 0 && !p.nested,
            });
        }
    }

    // Forge from 1.18 on and NeoForge keep the newest of the jars whose first mod
    // is the same (All the Mods 9 ships two CC: Tweaked); a second copy of any
    // other mod still stops them.
    let newest_wins = setup.loader == Loader::NeoForge
        || (setup.loader == Loader::Forge && from_1_18(setup.game));
    for (id, givers) in &given {
        let copies: Vec<&Giver<'_>> = givers
            .iter()
            .filter(|g| !g.nested && !g.mcmod && g.file.is_some())
            .collect();
        let files: BTreeSet<&str> = copies.iter().filter_map(|g| g.file).collect();
        if newest_wins && copies.iter().all(|g| g.first) {
            continue;
        }
        if files.len() > 1 {
            problems.push(Problem::Twice {
                id: (*id).to_owned(),
                files: files.into_iter().map(str::to_owned).collect(),
            });
        }
    }

    for (file, m) in &chosen {
        // A mod of the set runs only where its side is.
        // The game version `mcmod.info` names is no requirement: Forge reads it
        // for the mods list only (ReAuth's `[1.12]` on 1.12.2).
        for need in m
            .needs
            .iter()
            .filter(|n| n.side.applies(setup.side))
            .filter(|n| !(m.mcmod && n.id == "minecraft"))
        {
            let Some(givers) = given.get(need.id.as_str()) else {
                // A mod that needs another loader is that loader's, whatever file
                // it came in (a NeoForge mod whose `mods.toml` also names Forge).
                if let Some(loader) = Loader::of_id(&need.id) {
                    let problem = Problem::OtherLoader {
                        file: (*file).to_owned(),
                        loader,
                    };
                    if !problems.contains(&problem) {
                        problems.push(problem);
                    }
                    continue;
                }
                problems.push(Problem::Missing {
                    file: (*file).to_owned(),
                    by: need.by.clone(),
                    id: need.id.clone(),
                    versions: need.versions.clone(),
                });
                continue;
            };
            // Fine when any copy fits, or when that cannot be told.
            let mut wrong: Option<&Giver<'_>> = None;
            let also = also_taken(setup, &need.id);
            let fits = givers.iter().any(|g| match g.version {
                None => true,
                Some(version) => match allows(m.loader, &need.versions, version) {
                    Some(false)
                        if g.file.is_none()
                            && also
                                .iter()
                                .any(|v| allows(m.loader, &need.versions, v) == Some(true)) =>
                    {
                        true
                    }
                    Some(false) => {
                        if wrong.is_none_or(|w| {
                            w.version.and_then(|w| compare(version, w)) == Some(Ordering::Greater)
                        }) {
                            wrong = Some(g);
                        }
                        false
                    }
                    _ => true,
                },
            });
            if !fits && let Some(w) = wrong {
                problems.push(Problem::Wrong {
                    file: (*file).to_owned(),
                    by: need.by.clone(),
                    id: need.id.clone(),
                    versions: need.versions.clone(),
                    found: w.version.unwrap_or_default().to_owned(),
                    from: w.file.map(str::to_owned),
                });
            }
        }
        for breaks in m.breaks.iter().filter(|n| n.side.applies(setup.side)) {
            let Some(givers) = given.get(breaks.id.as_str()) else {
                continue;
            };
            let hit = givers
                .iter()
                .filter(|g| g.file != Some(file))
                .find(|g| match g.version {
                    None => breaks.versions.is_empty(),
                    Some(version) => allows(m.loader, &breaks.versions, version) == Some(true),
                });
            if let Some(g) = hit {
                problems.push(Problem::Breaks {
                    file: (*file).to_owned(),
                    by: breaks.by.clone(),
                    id: breaks.id.clone(),
                    found: g.version.map(str::to_owned),
                    from: g.file.map(str::to_owned),
                });
            }
        }
        for p in m.mods.iter().filter(|p| p.side.applies(setup.side)) {
            for clash in clashes.iter().filter(|c| c.a == p.id && c.b != p.id) {
                let hit = given.get(clash.b.as_str()).and_then(|givers| {
                    givers
                        .iter()
                        .find(|g| g.file.is_some() && g.file != Some(file))
                });
                if let Some(g) = hit {
                    problems.push(Problem::Breaks {
                        file: (*file).to_owned(),
                        by: p.id.clone(),
                        id: clash.b.clone(),
                        found: g.version.map(str::to_owned),
                        from: g.file.map(str::to_owned),
                    });
                }
            }
        }
    }
    problems.sort();
    problems.dedup();
    problems
}
