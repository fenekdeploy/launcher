//! A new installation from a favourites folder (stage 5): the catalog
//! counts, for each release of the game with a loader the launcher makes, how
//! many of the folder's projects have a version for it, and answers the best
//! few; the launcher makes the installation the player picks of them and puts
//! the fitting versions in, as "Install the fitting ones" does.
//!
//! The answer is read strictly: a game version of digits and dots, a loader of
//! the few a new installation can have, counts within the folder and the
//! catalog's own project ids.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Value, json};

use super::favs::MAX_ITEMS;
use super::{Client, MAX_ANSWER_BYTES, our_id, server};
use crate::error::LauncherResult;
use crate::loader::LoaderKind;

/// Pairs the catalog says back at most.
pub const MAX_PAIRS: usize = 6;

/// The loaders a new installation from a folder can have; empty for none.
const LOADERS: &[&str] = &["", "fabric", "neoforge", "forge", "quilt"];

/// A game version with a loader for a new installation, and how much of the
/// folder it takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavPair {
    pub game: String,
    /// Empty for the game without a loader.
    pub loader: String,
    /// The folder's projects with a version for it.
    pub count: u32,
    /// Those without one.
    pub missing: Vec<String>,
}

/// The best pairs for a folder, best first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavPairs {
    /// The folder's projects a new installation can take (mods, resource
    /// packs and shaders the catalog shows).
    pub total: u32,
    pub pairs: Vec<FavPair>,
}

/// A release of the game as the catalog names it: `1.21.1`, `26.1`.
pub fn release_ok(game: &str) -> bool {
    let parts: Vec<&str> = game.split('.').collect();
    game.len() <= 16
        && (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The loader a new installation gets for a loader word of the answer;
/// `None` for a word that is not one of [`LOADERS`].
pub fn loader_of(word: &str) -> Option<Option<LoaderKind>> {
    match word {
        "" => Some(None),
        "fabric" => Some(Some(LoaderKind::Fabric)),
        "quilt" => Some(Some(LoaderKind::Quilt)),
        "forge" => Some(Some(LoaderKind::Forge)),
        "neoforge" => Some(Some(LoaderKind::NeoForge)),
        _ => None,
    }
}

/// The catalog's answer, read strictly; `None` when it is not one.
pub fn pairs_of(value: &Value) -> Option<FavPairs> {
    let total = u32::try_from(value["total"].as_u64()?)
        .ok()
        .filter(|t| *t as usize <= MAX_ITEMS)?;
    let mut seen = HashSet::new();
    let pairs = value["pairs"]
        .as_array()?
        .iter()
        .take(MAX_PAIRS)
        .filter_map(|pair| {
            let game = pair["game"].as_str().filter(|g| release_ok(g))?;
            let loader = pair["loader"].as_str().filter(|l| LOADERS.contains(l))?;
            let count = u32::try_from(pair["count"].as_u64()?)
                .ok()
                .filter(|c| *c >= 1 && *c <= total)?;
            let mut ids = HashSet::new();
            let missing: Vec<String> = pair["missing"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .filter(|id| our_id(id) && ids.insert(*id))
                .take(MAX_ITEMS)
                .map(str::to_owned)
                .collect();
            seen.insert((game, loader)).then(|| FavPair {
                game: game.to_owned(),
                loader: loader.to_owned(),
                count,
                missing,
            })
        })
        .collect();
    Some(FavPairs { total, pairs })
}

impl Client {
    /// The best game versions and loaders for a new installation from these
    /// projects, in one question.
    pub async fn fav_pairs(&self, projects: &[String]) -> LauncherResult<FavPairs> {
        let mut seen = HashSet::new();
        let asked: Vec<&String> = projects
            .iter()
            .filter(|p| our_id(p) && seen.insert(p.as_str()))
            .take(MAX_ITEMS)
            .collect();
        if asked.is_empty() {
            return Ok(FavPairs::default());
        }
        let value = self
            .send(
                self.http
                    .post(Self::url("/v1/favs/pairs"))
                    .json(&json!({ "projects": asked })),
                MAX_ANSWER_BYTES,
            )
            .await?;
        pairs_of(&value).ok_or_else(server)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "1b9d6a3e-2f4c-4f7e-9a1b-3c5d7e9f1a2b";

    #[test]
    fn only_releases_and_the_loaders_a_new_installation_has_are_taken() {
        for game in ["1.21.1", "26.1", "1.7.10"] {
            assert!(release_ok(game), "{game}");
        }
        for game in [
            "",
            "1",
            "25w14a",
            "1.21.5-pre1",
            "26.1-snapshot-2",
            "1..2",
            "1.2.3.4",
        ] {
            assert!(!release_ok(game), "{game}");
        }
        assert_eq!(loader_of(""), Some(None));
        assert_eq!(loader_of("neoforge"), Some(Some(LoaderKind::NeoForge)));
        for junk in ["optifine", "liteloader", "Fabric", "cleanroom", "x"] {
            assert_eq!(loader_of(junk), None, "{junk}");
        }
    }

    #[test]
    fn the_pairs_are_read_strictly() {
        let answer = json!({ "total": 3, "pairs": [
            { "game": "1.21.1", "loader": "fabric", "count": 3, "missing": [] },
            { "game": "1.21.1", "loader": "neoforge", "count": 2, "missing": [P, P, "../x", 4] },
            // A second answer for one pair, more than the folder, none, a
            // snapshot, a loader a new installation does not get.
            { "game": "1.21.1", "loader": "fabric", "count": 1, "missing": [] },
            { "game": "1.20.1", "loader": "forge", "count": 4, "missing": [] },
            { "game": "1.20.1", "loader": "forge", "count": 0, "missing": [] },
            { "game": "25w14a", "loader": "fabric", "count": 1, "missing": [] },
            { "game": "1.21.1", "loader": "optifine", "count": 1, "missing": [] },
        ]});
        let pairs = pairs_of(&answer).unwrap();
        assert_eq!(pairs.total, 3);
        assert_eq!(pairs.pairs.len(), 2, "{pairs:?}");
        assert_eq!(pairs.pairs[1].missing, [P]);
        assert!(pairs_of(&json!({ "total": 501, "pairs": [] })).is_none());
        assert!(pairs_of(&json!({ "total": 1 })).is_none());
        assert!(pairs_of(&json!({ "pairs": [] })).is_none());
    }
}
