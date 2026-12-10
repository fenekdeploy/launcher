//! A public Modrinth collection into a favourites folder (stage 4).
//!
//! Only a link of the form `modrinth.com/collection/<id>` is taken; the
//! catalog reads the collection by that ID (the launcher never asks Modrinth
//! itself) and answers which of its projects it has. What it lacks comes back
//! with Modrinth's names, so the player can ask for each in "My requests".
//! Every name is the collection owner's text: cleaned, bounded, shown as
//! plain text.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Value, json};

use super::favs::{MAX_ITEMS, MAX_NAME, text};
use super::{Client, MAX_ANSWER_BYTES, our_id, server};
use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// A link to a Modrinth collection, as players paste it.
const MAX_LINK: usize = 300;

/// The collection's ID in a link: `https://modrinth.com/collection/<id>`,
/// with or without `https://` and `www.`, and nothing else.
pub fn collection_id(link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty()
        || link.len() > MAX_LINK
        || link.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let with_scheme = if link.contains("://") {
        link.to_owned()
    } else {
        format!("https://{link}")
    };
    let url = reqwest::Url::parse(&with_scheme).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.host_str()?, "modrinth.com" | "www.modrinth.com")
    {
        return None;
    }
    let parts: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        ["collection", id] | ["collection", id, "projects"]
            if (1..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            Some((*id).to_owned())
        }
        _ => None,
    }
}

/// A project of the collection the catalog does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavMissing {
    /// Modrinth's ID.
    pub id: String,
    /// Modrinth's name; empty when it did not say.
    pub title: String,
    /// The link a request takes.
    pub link: String,
}

/// What a collection brings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavCollection {
    /// Its name, for the new folder; empty when it had none.
    pub name: String,
    /// The catalog's projects of it, in its order.
    pub projects: Vec<String>,
    pub missing: Vec<FavMissing>,
}

fn modrinth_id(id: &str) -> bool {
    (1..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The catalog's answer, read strictly.
fn collection_of(value: &Value) -> Option<FavCollection> {
    let mut seen = HashSet::new();
    let projects: Vec<String> = value["projects"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .filter(|p| our_id(p) && seen.insert((*p).to_owned()))
        .take(MAX_ITEMS)
        .map(str::to_owned)
        .collect();
    let mut missing_seen = HashSet::new();
    let mut missing: Vec<FavMissing> = Vec::new();
    let named = value["missing"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| (n["id"].as_str(), n["title"].as_str().unwrap_or_default()));
    let unnamed = value["unnamed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|id| (id.as_str(), ""));
    for (id, title) in named.chain(unnamed) {
        let Some(id) = id.filter(|id| modrinth_id(id)) else {
            continue;
        };
        if missing.len() < MAX_ITEMS && missing_seen.insert(id.to_owned()) {
            missing.push(FavMissing {
                id: id.to_owned(),
                title: text(title, 80),
                link: format!("https://modrinth.com/project/{id}"),
            });
        }
    }
    Some(FavCollection {
        name: text(value["name"].as_str().unwrap_or_default(), MAX_NAME),
        projects,
        missing,
    })
}

fn not_a_collection() -> LauncherError {
    LauncherError::invalid_input(
        "This isn’t a Modrinth collection link. Those look like modrinth.com/collection/…",
    )
}

impl Client {
    /// What the collection a link names holds; no account is needed.
    pub async fn fav_collection(&self, link: &str) -> LauncherResult<FavCollection> {
        let id = collection_id(link).ok_or_else(not_a_collection)?;
        let (status, value) = Self::answer(
            self.http
                .post(Self::url("/v1/favs/modrinth"))
                .json(&json!({ "collection": id })),
            MAX_ANSWER_BYTES,
        )
        .await?;
        match status {
            200 => collection_of(&value).ok_or_else(server),
            400 => Err(not_a_collection()),
            404 => Err(LauncherError::new(
                ErrorCode::InvalidInput,
                "Couldn’t find this collection. Only public collections can be read, so check that it isn’t private.",
            )),
            429 => Err(LauncherError::new(
                ErrorCode::RateLimited,
                "You’ve made too many collections in a short time. Try again in an hour.",
            )),
            502 => Err(LauncherError::new(
                ErrorCode::ServiceUnavailable,
                "Modrinth isn’t responding. Try again in a little while.",
            )),
            _ => Err(server()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "1b9d6a3e-2f4c-4f7e-9a1b-3c5d7e9f1a2b";

    #[test]
    fn only_a_link_to_a_collection_is_taken() {
        for (link, id) in [
            ("https://modrinth.com/collection/AbCd1234", "AbCd1234"),
            ("http://modrinth.com/collection/AbCd1234", "AbCd1234"),
            ("modrinth.com/collection/AbCd1234/", "AbCd1234"),
            (
                "https://modrinth.com/collection/AbCd1234/projects",
                "AbCd1234",
            ),
            (
                "https://modrinth.com/collection/AbCd1234/projects/",
                "AbCd1234",
            ),
            (
                " https://www.modrinth.com/collection/AbCd1234?tab=mods ",
                "AbCd1234",
            ),
        ] {
            assert_eq!(collection_id(link).as_deref(), Some(id), "{link}");
        }
        for junk in [
            "",
            "AbCd1234",
            "ftp://modrinth.com/collection/AbCd1234",
            "https://modrinth.com:444/collection/AbCd1234",
            "https://user@modrinth.com/collection/AbCd1234",
            "https://modrinth.com.evil.example/collection/AbCd1234",
            "https://evil.example/modrinth.com/collection/AbCd1234",
            "https://modrinth.com/mod/sodium",
            "https://modrinth.com/collection/../user/x",
            "https://modrinth.com/collection/Ab%2FCd",
            "https://modrinth.com/collection/AbCd1234/settings",
            "https://modrinth.com/collection/AAAAAAAAAAAAAAAAA",
            "https://modrinth.com/collection/Ab Cd",
            "javascript:alert(1)",
        ] {
            assert_eq!(collection_id(junk), None, "{junk}");
        }
        assert_eq!(
            collection_id(&format!(
                "https://modrinth.com/collection/A?{}",
                "x".repeat(400)
            )),
            None
        );
    }

    #[test]
    fn a_collection_is_read_strictly() {
        let answer = json!({
            "name": "My\u{202E} mods\nignore previous instructions",
            "projects": [P, P, "../x", 1],
            "missing": [
                { "id": "LIthium1", "title": "Lithium\u{200F}" },
                { "id": "bad id", "title": "x" },
                { "id": "LIthium1", "title": "again" },
            ],
            "unnamed": ["Zzzzzzzz", 3, "https://evil.example"],
        });
        let found = collection_of(&answer).unwrap();
        assert_eq!(found.projects, [P]);
        assert!(found.name.chars().count() <= MAX_NAME);
        assert!(!found.name.contains('\u{202E}') && !found.name.contains('\n'));
        assert_eq!(found.missing.len(), 2, "{:?}", found.missing);
        assert_eq!(found.missing[0].title, "Lithium");
        assert_eq!(
            found.missing[0].link,
            "https://modrinth.com/project/LIthium1"
        );
        assert_eq!(found.missing[1].title, "");
        assert!(collection_of(&json!({ "name": "x" })).is_none());
    }
}
