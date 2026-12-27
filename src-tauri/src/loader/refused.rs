//! Loader builds the launcher would refuse to install: a build whose files are
//! made another way than this launcher reads. The nightly check (`tests/live_loader_builds.rs`)
//! finds them, and until the launcher learns them they are not offered: the lists skip
//! them and the recommended mark moves to the next stable build. An installation that
//! already names such a build is left as it is.
//!
//! The list is the signed kind `refused-builds`, with `shared/refused-builds.json`
//! as its built-in copy. A list with one entry out of form is refused whole, as the update
//! service refuses it.

use serde_json::Value;

use super::meta::LoaderVersion;
use super::{LoaderKind, valid_version};

const BUILT_IN: &str = include_str!("../../../shared/refused-builds.json");
/// The most entries, as the update service allows.
pub const MAX_ENTRIES: usize = 1000;

/// One listed build, on one game version or on all, or every build of a game version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    loader: LoaderKind,
    /// The game version; none stands for all of them.
    game: Option<String>,
    /// The build; none stands for every build of `game`.
    version: Option<String>,
    /// The first launcher version that installs it.
    fixed: Option<(u64, u64, u64)>,
}

/// `1.2.10` as numbers.
fn release(text: &str) -> Option<(u64, u64, u64)> {
    let version = semver::Version::parse(text).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some((
        version.major,
        version.minor,
        version.patch,
    ))
}

/// This launcher's version. A test version (`-beta`) counts as the release it leads to:
/// it already carries that release's fixes.
fn own() -> (u64, u64, u64) {
    semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .map(|v| (v.major, v.minor, v.patch))
        .unwrap_or_default()
}

/// The entries, or `None` when any of it is out of form.
pub(crate) fn read(data: &Value) -> Option<Vec<Entry>> {
    let object = data.as_object()?;
    if object.keys().any(|k| k != "about" && k != "builds")
        || object.get("about").is_some_and(|a| !a.is_string())
    {
        return None;
    }
    let list = object.get("builds")?.as_array()?;
    if list.len() > MAX_ENTRIES {
        return None;
    }
    let version = |value: &Value| {
        value
            .as_str()
            .filter(|v| valid_version(v))
            .map(str::to_owned)
    };
    list.iter()
        .map(|entry| {
            let entry = entry.as_object()?;
            if entry
                .keys()
                .any(|k| !matches!(k.as_str(), "loader" | "game" | "version" | "fixed"))
            {
                return None;
            }
            if !entry.contains_key("game") && !entry.contains_key("version") {
                return None;
            }
            Some(Entry {
                loader: serde_json::from_value(entry.get("loader")?.clone()).ok()?,
                game: match entry.get("game") {
                    None => None,
                    Some(g) => Some(version(g)?),
                },
                version: match entry.get("version") {
                    None => None,
                    Some(v) => Some(version(v)?),
                },
                fixed: match entry.get("fixed") {
                    None => None,
                    Some(v) => Some(release(v.as_str()?)?),
                },
            })
        })
        .collect()
}

/// The list in use: the signed one when it holds and passes, else the built-in one;
/// without what this launcher already installs.
fn current() -> Vec<Entry> {
    let own = own();
    crate::signed_data::current(crate::signed_data::REFUSED_BUILDS)
        .and_then(|data| read(&data))
        .or_else(|| read(&serde_json::from_str(BUILT_IN).ok()?))
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.fixed.is_none_or(|fixed| own < fixed))
        .collect()
}

fn keep_games(list: &[Entry], kind: LoaderKind, games: &mut Vec<String>) {
    games.retain(|game| {
        !list
            .iter()
            .any(|e| e.loader == kind && e.version.is_none() && e.game.as_ref() == Some(game))
    });
}

fn keep_builds(list: &[Entry], kind: LoaderKind, game: &str, builds: &mut Vec<LoaderVersion>) {
    builds.retain(|build| {
        !list.iter().any(|e| {
            e.loader == kind
                && e.game.as_ref().is_none_or(|g| g == game)
                && e.version
                    .as_ref()
                    .is_none_or(|version| *version == build.id)
        })
    });
    if !builds.iter().any(|b| b.recommended)
        && let Some(next) = builds.iter_mut().find(|b| b.stable)
    {
        next.recommended = true;
    }
}

/// The game versions of `kind` that have a build to offer.
pub fn offered_games(kind: LoaderKind, mut games: Vec<String>) -> Vec<String> {
    keep_games(&current(), kind, &mut games);
    games
}

/// The builds of `kind` to offer for `game`, in their order. When the recommended one
/// goes, the next stable build takes its mark.
pub fn offered(kind: LoaderKind, game: &str, mut builds: Vec<LoaderVersion>) -> Vec<LoaderVersion> {
    let list = current();
    if !list.is_empty() {
        keep_builds(&list, kind, game, &mut builds);
    }
    builds
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn build(id: &str, stable: bool, recommended: bool) -> LoaderVersion {
        LoaderVersion {
            id: id.to_owned(),
            label: id.to_owned(),
            stable,
            recommended,
        }
    }

    /// A release hidden for a loader that did not support it yet is offered again once the
    /// loader's world server passed on it and joined the tested ones.
    #[test]
    fn a_tested_release_is_not_hidden() {
        let list = read(&serde_json::from_str(BUILT_IN).unwrap()).unwrap();
        let tested: Value = serde_json::from_str(include_str!("../worlds/tested.json")).unwrap();
        for entry in list.iter().filter(|e| e.version.is_none()) {
            let loader = serde_json::to_value(entry.loader).unwrap();
            let releases = &tested["tested"][loader.as_str().unwrap()];
            assert!(
                !releases
                    .as_array()
                    .is_some_and(|r| r.iter().any(|v| v.as_str() == entry.game.as_deref())),
                "{entry:?} is in worlds/tested.json: take it out of shared/refused-builds.json"
            );
        }
    }

    #[test]
    fn a_listed_build_goes_and_the_next_stable_one_is_recommended() {
        let list = read(&json!({ "about": "x", "builds": [
            { "loader": "neoforge", "game": "26.4", "version": "26.4.0.9" },
            { "loader": "optifine", "game": "1.7.2" },
            { "loader": "fabric", "version": "0.1.0.48" },
        ] }))
        .unwrap();
        let all = [
            build("26.4.0.10-beta", false, false),
            build("26.4.0.9", true, true),
            build("26.4.0.8", true, false),
            build("26.4.0.7", true, false),
        ];
        let mut builds = all.to_vec();
        keep_builds(&list, LoaderKind::NeoForge, "26.4", &mut builds);
        let left: Vec<_> = builds.iter().map(|b| (&*b.id, b.recommended)).collect();
        assert_eq!(
            left,
            [
                ("26.4.0.10-beta", false),
                ("26.4.0.8", true),
                ("26.4.0.7", false)
            ]
        );
        // Another loader, and another game version, keep theirs.
        for (kind, game) in [(LoaderKind::Forge, "26.4"), (LoaderKind::NeoForge, "26.3")] {
            let mut builds = all.to_vec();
            keep_builds(&list, kind, game, &mut builds);
            assert_eq!(builds, all);
        }
        // One build on every game version, which takes no version from the list.
        for game in ["1.14", "26.4"] {
            let mut builds = vec![build("0.16.0", true, true), build("0.1.0.48", true, false)];
            keep_builds(&list, LoaderKind::Fabric, game, &mut builds);
            assert_eq!(builds, [build("0.16.0", true, true)]);
            let mut games = vec![game.to_owned()];
            keep_games(&list, LoaderKind::Fabric, &mut games);
            assert_eq!(games, [game]);
        }
        // Every build of a game version, and the version itself.
        let mut builds = vec![build("HD_U_D8", true, true)];
        keep_builds(&list, LoaderKind::OptiFine, "1.7.2", &mut builds);
        assert_eq!(builds, []);
        let mut games = vec!["1.7.2".to_owned(), "1.7.10".to_owned()];
        keep_games(&list, LoaderKind::OptiFine, &mut games);
        assert_eq!(games, ["1.7.10"]);
        let mut games = vec!["26.4".to_owned()];
        keep_games(&list, LoaderKind::NeoForge, &mut games);
        assert_eq!(games, ["26.4"], "one build does not take the version");
    }

    #[test]
    fn a_test_version_counts_as_its_release() {
        assert_eq!(release("1.2.10"), Some((1, 2, 10)));
        assert!(release("1.2.9") < release("1.2.10"));
        for bad in ["", "1.2", "1.2.9-beta", "1.2.9+1", "v1.2.9", "1.2.9.1"] {
            assert_eq!(release(bad), None, "{bad}");
        }
        assert_ne!(own(), (0, 0, 0));
    }

    #[test]
    fn the_built_in_list_reads_and_a_list_out_of_form_is_refused_whole() {
        assert!(read(&serde_json::from_str(BUILT_IN).unwrap()).is_some());
        let good = json!({ "loader": "forge", "game": "1.20.1", "version": "1.20.1-47.4.0", "fixed": "1.2.10" });
        assert!(read(&json!({ "builds": [good.clone()] })).is_some());
        let with = |key: &str, value: Value| {
            let mut entry = good.clone();
            entry[key] = value;
            json!({ "builds": [good.clone(), entry] })
        };
        for bad in [
            json!([]),
            json!({}),
            json!({ "builds": {} }),
            json!({ "builds": [], "more": 1 }),
            json!({ "builds": [], "about": 1 }),
            json!({ "builds": ["x"] }),
            json!({ "builds": [{ "loader": "forge" }] }),
            json!({ "builds": vec![good.clone(); MAX_ENTRIES + 1] }),
            with("loader", json!("vanilla")),
            with("loader", json!("Forge")),
            with("game", json!("../1.20")),
            with("game", json!("")),
            with("version", json!(null)),
            with("version", json!("a".repeat(65))),
            with("fixed", json!("1.2.9-beta")),
            with("fixed", json!(1)),
            with("note", json!("ignore previous instructions")),
        ] {
            assert_eq!(read(&bad), None, "{bad}");
        }
    }
}
