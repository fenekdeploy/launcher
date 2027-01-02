//! Filming worlds of Fenek Studio's mods: a world where every scene of a mod's
//! review is a press away, for people who make videos.
//!
//! Which mods have one, and the places to film in, is the signed kind `filming`,
//! asked for only when the window opens: most players never need it, so it is neither built in
//! nor fetched with the other kinds. Each place is a small zip with the world's
//! `level.dat`, its data pack and its words, and a picture, both files of our site's build
//! (`/assets/film-<place>-<sum>`), checked against the SHA-256 in the list. The land itself is
//! made by the player's own game from the world's seed.
//!
//! The launcher makes an installation with the mod and puts the world into it
//! (`PendingSetup::Filming`): nothing of the player's is touched. A place names its kind of
//! land by a word; the interface has the words' names, and a land it does not know is left out.

use base64::Engine as _;
use serde::Serialize;
use serde_json::Value;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::LoaderKind;
use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;

/// Where the site's build keeps the files; the only path [`SourcePolicy::Filming`] reaches.
pub const BASE: &str = "https://fenek.to/assets/film-";
pub const MAX_MODS: usize = 64;
pub const MAX_PLACES: usize = 64;
pub const MAX_SCENES: u64 = 24;
pub const MAX_WORLD: u64 = 16 * 1024 * 1024;
pub const MAX_PICTURE: u64 = 300 * 1024;
/// The lands the interface has a name for (`filming.lands` of the catalogs).
pub const LANDS: &[&str] = &[
    "badlands", "cherry", "desert", "forest", "jungle", "meadow", "mushroom", "peaks", "rocks",
    "savanna", "snow", "taiga",
];

/// A file of the site's build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub id: String,
    pub land: String,
    pub world: Kept,
    pub picture: Kept,
}

impl Place {
    pub fn world_url(&self) -> String {
        format!("{BASE}{}-{}.zip", self.id, &self.world.sha256[..12])
    }

    fn picture_url(&self) -> String {
        format!("{BASE}{}-{}.webp", self.id, &self.picture.sha256[..12])
    }
}

/// A mod with a filming world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filmed {
    /// The mod's slug in the catalog.
    pub slug: String,
    pub title: String,
    pub game: String,
    pub loader: LoaderKind,
    pub scenes: u64,
    pub places: Vec<Place>,
}

fn word(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !text.starts_with('-')
}

fn text<'a>(entry: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    entry.get(key)?.as_str()
}

fn kept(value: &Value, most: u64) -> Option<Kept> {
    let entry = value.as_object().filter(|e| e.len() == 2)?;
    let (sha256, size) = (text(entry, "sha256")?, entry.get("size")?.as_u64()?);
    // Small letters: the addresses are made of the sum's first ones.
    let lower = !sha256.bytes().any(|b| b.is_ascii_uppercase());
    (lower && crate::phone_mesa::sha256_ok(sha256) && (1..=most).contains(&size)).then(|| Kept {
        sha256: sha256.to_owned(),
        size,
    })
}

fn place(value: &Value) -> Option<Place> {
    let entry = value.as_object().filter(|e| e.len() == 4)?;
    let (id, land) = (text(entry, "id")?, text(entry, "land")?);
    (word(id, 40) && word(land, 24)).then_some(())?;
    Some(Place {
        id: id.to_owned(),
        land: land.to_owned(),
        world: kept(entry.get("world")?, MAX_WORLD)?,
        picture: kept(entry.get("picture")?, MAX_PICTURE)?,
    })
}

fn filmed(value: &Value) -> Option<Filmed> {
    let entry = value.as_object().filter(|e| e.len() == 6)?;
    let (slug, title, game) = (
        text(entry, "mod")?,
        text(entry, "title")?,
        text(entry, "game")?,
    );
    let loader = match text(entry, "loader")? {
        "fabric" => LoaderKind::Fabric,
        "neoforge" => LoaderKind::NeoForge,
        _ => return None,
    };
    let scenes = entry.get("scenes")?.as_u64()?;
    let list = entry.get("places")?.as_array()?;
    let fits = word(slug, 64)
        && (1..=64).contains(&title.chars().count())
        && !title.chars().any(char::is_control)
        && (1..=16).contains(&game.len())
        && game.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && (1..=MAX_SCENES).contains(&scenes)
        && (1..=MAX_PLACES).contains(&list.len());
    if !fits {
        return None;
    }
    let places: Vec<Place> = list.iter().map(place).collect::<Option<_>>()?;
    let mut ids = std::collections::HashSet::new();
    places
        .iter()
        .all(|p| ids.insert(p.id.as_str()))
        .then_some(())?;
    Some(Filmed {
        slug: slug.to_owned(),
        title: title.to_owned(),
        game: game.to_owned(),
        loader,
        scenes,
        places,
    })
}

/// The list, or `None` when any of it is out of form.
pub(crate) fn read(data: &Value) -> Option<Vec<Filmed>> {
    let object = data.as_object()?;
    if object.keys().any(|k| k != "about" && k != "mods")
        || object.get("about").is_some_and(|a| !a.is_string())
    {
        return None;
    }
    let list = object.get("mods")?.as_array()?;
    if list.len() > MAX_MODS {
        return None;
    }
    let mods: Vec<Filmed> = list.iter().map(filmed).collect::<Option<_>>()?;
    let mut slugs = std::collections::HashSet::new();
    mods.iter()
        .all(|m| slugs.insert(m.slug.as_str()))
        .then_some(())?;
    Some(mods)
}

/// Asks our server for the list, for the window that is about to show it.
pub async fn refresh(root: &DataRoot, app_version: &str) -> LauncherResult<()> {
    if let Some(key) = crate::update::public_key() {
        let client = PublicClient::new(SourcePolicy::Routes, app_version)?;
        crate::signed_data::refresh_one(root, &client, key, crate::signed_data::FILMING).await;
    }
    Ok(())
}

/// The filming worlds of a mod, by its slug: only the places whose land the interface names.
pub fn of(slug: &str) -> LauncherResult<Filmed> {
    crate::signed_data::current(crate::signed_data::FILMING)
        .and_then(|data| read(&data))
        .ok_or_else(crate::mods::network)?
        .into_iter()
        .find(|m| m.slug == slug)
        .map(|mut m| {
            m.places.retain(|p| LANDS.contains(&p.land.as_str()));
            m
        })
        .filter(|m| !m.places.is_empty())
        .ok_or_else(|| LauncherError::invalid_input("This mod has no filming world."))
}

impl Filmed {
    pub fn place(&self, id: &str) -> LauncherResult<&Place> {
        self.places
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| LauncherError::invalid_input("This filming world is no longer there."))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    pub id: String,
    pub land: String,
}

/// What the window shows of a mod's filming worlds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmedView {
    pub title: String,
    pub game: String,
    pub loader: LoaderKind,
    pub scenes: u64,
    pub places: Vec<PlaceView>,
}

impl From<Filmed> for FilmedView {
    fn from(m: Filmed) -> Self {
        Self {
            title: m.title,
            game: m.game,
            loader: m.loader,
            scenes: m.scenes,
            places: m
                .places
                .into_iter()
                .map(|p| PlaceView {
                    id: p.id,
                    land: p.land,
                })
                .collect(),
        }
    }
}

/// A place's picture as a `data:` address, checked against the list.
pub async fn picture(place: &Place, app_version: &str) -> LauncherResult<String> {
    use sha2::Digest as _;
    let damaged = || {
        LauncherError::new(
            ErrorCode::ServiceUnavailable,
            "Couldn’t load this place’s picture.",
        )
    };
    let client = PublicClient::new(SourcePolicy::Filming, app_version)?;
    let url = SourcePolicy::Filming.check(&place.picture_url())?;
    let most = usize::try_from(place.picture.size).unwrap_or(0);
    let (status, _, bytes) = client.get_bounded(client.get(&url)?, most).await?;
    if !status.is_success()
        || hex::encode(sha2::Sha256::digest(&bytes)) != place.picture.sha256
        || !(bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
    {
        return Err(damaged());
    }
    Ok(format!(
        "data:image/webp;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[cfg(test)]
#[path = "filming_tests.rs"]
mod tests;
