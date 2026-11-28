//! Versions the player waits for (stage 4): a project of the
//! favourites with no file yet for an installation's game version and
//! loader. The waits themselves are part of the folders (`favs.rs`), so they
//! follow the launcher account; which of them came out is asked here, in one
//! question for all of them, with the catalog's usual refresh: when the feed
//! shows, and when the favourites are read with the account.
//!
//! What came out is kept in `favourite-waits.json` with when it was asked,
//! so the feed shows it at once and asks again at most every few hours; the
//! same file keeps what the player hid from the feed.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use super::favs::{self, FavWait, MAX_WAITS};
use super::{Client, Hit, MAX_ANSWER_BYTES, our_id, server};
use crate::error::LauncherResult;
use crate::state::AppState;
use crate::storage::paths::DataRoot;

/// Sent with what came out after a round in the background.
pub const EVENT: &str = "favs://waits";
const FILE: &str = "favourite-waits.json";
const SCHEMA: u64 = 1;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// A round in the background at most this often.
const EVERY_SECS: i64 = 3 * 3600;
/// Versions hidden from the feed that are kept.
const MAX_HIDDEN: usize = 500;

static CHECKING: AtomicBool = AtomicBool::new(false);

/// A version waited for that came out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavReady {
    pub project: String,
    pub game: String,
    pub loader: String,
    pub version_id: String,
    pub number: String,
    pub title: String,
    pub kind: String,
    pub icon: Option<String>,
}

impl FavReady {
    /// What names it among the hidden: a newer version shows again.
    fn key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.project, self.game, self.loader, self.version_id
        )
    }

    fn waits_for(&self, wait: &FavWait) -> bool {
        self.project == wait.project && self.game == wait.game && self.loader == wait.loader
    }
}

/// The catalog's answer, read strictly: each one by its place in the
/// question, with a version id and a card.
fn ready_of(value: &Value, asked: &[FavWait]) -> Vec<FavReady> {
    let mut seen = HashSet::new();
    value["ready"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_WAITS)
        .filter_map(|found| {
            let at = usize::try_from(found["at"].as_u64()?).ok()?;
            let wait = asked.get(at)?;
            let hit = Hit::from(&found["project"])?;
            let version_id = found["version"]["id"].as_str().filter(|v| our_id(v))?;
            (hit.id == wait.project && seen.insert(at)).then(|| FavReady {
                project: wait.project.clone(),
                game: wait.game.clone(),
                loader: wait.loader.clone(),
                version_id: version_id.to_owned(),
                number: favs::text(found["version"]["number"].as_str().unwrap_or_default(), 64),
                title: favs::text(
                    if hit.title.is_empty() {
                        &hit.slug
                    } else {
                        &hit.title
                    },
                    128,
                ),
                kind: hit.kind.clone(),
                icon: hit.icon.clone(),
            })
        })
        .collect()
}

impl Client {
    /// Which of the waited versions came out, in one question.
    pub async fn fav_waits(&self, waits: &[FavWait]) -> LauncherResult<Vec<FavReady>> {
        let asked: Vec<FavWait> = waits.iter().take(MAX_WAITS).cloned().collect();
        if asked.is_empty() {
            return Ok(Vec::new());
        }
        let body = json!({
            "waits": asked
                .iter()
                .map(|w| json!({ "project": w.project, "game": w.game, "loaders": w.loaders() }))
                .collect::<Vec<_>>(),
        });
        let value = self
            .send(
                self.http.post(Self::url("/v1/favs/waits")).json(&body),
                MAX_ANSWER_BYTES,
            )
            .await?;
        if !value["ready"].is_array() {
            return Err(server());
        }
        Ok(ready_of(&value, &asked))
    }
}

/// What `favourite-waits.json` keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    #[serde(default)]
    schema_version: u64,
    /// When the catalog was last asked (Unix seconds).
    #[serde(default)]
    at: i64,
    #[serde(default)]
    ready: Vec<FavReady>,
    /// Versions the player hid from the feed.
    #[serde(default)]
    hidden: Vec<String>,
}

fn load(root: &DataRoot) -> Stored {
    use crate::storage::document::{Loaded, load_limited};
    let mut stored = match load_limited::<Stored>(&root.path().join(FILE), None, MAX_FILE_BYTES) {
        Ok(Loaded::Valid(stored) | Loaded::RecoveredFromBackup { value: stored, .. }) => stored,
        _ => Stored::default(),
    };
    stored.ready.truncate(MAX_WAITS);
    stored
        .ready
        .retain(|r| our_id(&r.project) && our_id(&r.version_id));
    let extra = stored.hidden.len().saturating_sub(MAX_HIDDEN);
    stored.hidden.drain(..extra);
    stored
}

fn save(root: &DataRoot, stored: &Stored) {
    let mut stored = stored.clone();
    stored.schema_version = SCHEMA;
    let _ = crate::storage::document::save(&root.path().join(FILE), &stored, None);
}

/// What came out of what is waited for now, as last asked.
fn waited(stored: &Stored, waits: &[FavWait]) -> Vec<FavReady> {
    stored
        .ready
        .iter()
        .filter(|r| waits.iter().any(|w| r.waits_for(w)))
        .cloned()
        .collect()
}

/// What the feed shows: what came out, less what the player hid.
pub fn shown(root: &DataRoot) -> Vec<FavReady> {
    let stored = load(root);
    let waits = favs::load(root).favs.waits;
    let hidden: HashSet<&str> = stored.hidden.iter().map(String::as_str).collect();
    waited(&stored, &waits)
        .into_iter()
        .filter(|r| !hidden.contains(r.key().as_str()))
        .collect()
}

/// Hides versions from the feed until newer ones come.
pub fn hide(root: &DataRoot, versions: &[String]) {
    let mut stored = load(root);
    for ready in &stored.ready.clone() {
        if versions.contains(&ready.version_id) && !stored.hidden.contains(&ready.key()) {
            stored.hidden.push(ready.key());
        }
    }
    let extra = stored.hidden.len().saturating_sub(MAX_HIDDEN);
    stored.hidden.drain(..extra);
    save(root, &stored);
}

/// Asks the catalog now, keeps the answer and returns what came out of what
/// is waited for (hidden or not).
pub async fn check_now<R: Runtime>(app: &AppHandle<R>) -> LauncherResult<Vec<FavReady>> {
    let state = app.state::<AppState>();
    super::online(&state)?;
    let root = state.data_root().ok_or_else(|| {
        crate::error::LauncherError::internal("The launcher’s data folder isn’t ready yet.")
    })?;
    let waits = favs::load(&root).favs.waits;
    let mods = std::sync::Arc::clone(&app.state::<std::sync::Arc<super::Mods>>());
    let ready = mods.client.fav_waits(&waits).await?;
    let mut stored = load(&root);
    stored.at = chrono::Utc::now().timestamp();
    stored.ready = ready;
    // What was hidden of versions no longer there goes.
    let keys: HashSet<String> = stored.ready.iter().map(FavReady::key).collect();
    stored.hidden.retain(|k| keys.contains(k));
    save(&root, &stored);
    Ok(waited(&stored, &waits))
}

/// Starts a round in the background when versions are waited for and the
/// last was long enough ago; its end sends [`EVENT`] with what the feed shows.
/// Offline, or when the catalog fails, nothing is said.
pub fn refresh<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    if super::online(&state).is_err() {
        return;
    }
    let Some(root) = state.data_root() else {
        return;
    };
    if favs::load(&root).favs.waits.is_empty()
        || chrono::Utc::now().timestamp() - load(&root).at < EVERY_SECS
    {
        return;
    }
    if CHECKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        use tauri::Emitter;
        if check_now(&app).await.is_ok() {
            let _ = app.emit(EVENT, shown(&root));
        }
        CHECKING.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "1b9d6a3e-2f4c-4f7e-9a1b-3c5d7e9f1a2b";
    const V: &str = "3b9d6a3e-2f4c-4f7e-9a1b-3c5d7e9f1a2b";

    fn wait(game: &str, loader: &str) -> FavWait {
        FavWait {
            project: P.into(),
            game: game.into(),
            loader: loader.into(),
        }
    }

    fn card() -> Value {
        json!({ "id": P, "kind": "mod", "slug": "lithium", "title": "Lithium", "status": "ready" })
    }

    #[test]
    fn a_wait_asks_for_the_loaders_its_installation_runs() {
        assert_eq!(wait("1.21.1", "quilt").loaders(), ["quilt", "fabric"]);
        assert_eq!(wait("1.12.2", "legacyfabric").loaders(), ["legacy-fabric"]);
        assert_eq!(wait("1.21.1", "neoforge").loaders(), ["neoforge"]);
        assert!(wait("1.21.1", "").loaders().is_empty());
        assert!(wait("1.21.1", "optifine").loaders().is_empty());
    }

    #[test]
    fn what_came_out_is_read_strictly_by_its_place() {
        let asked = [wait("1.21.1", "fabric"), wait("26.3", "fabric")];
        let answer = json!({ "ready": [
            { "at": 1, "version": { "id": V, "number": "0.15.1\u{202E}" }, "project": card() },
            // A place past the question, a second answer for one place, a
            // card of another project, a version that is not an id.
            { "at": 7, "version": { "id": V, "number": "1" }, "project": card() },
            { "at": 1, "version": { "id": V, "number": "2" }, "project": card() },
            { "at": 0, "version": { "id": V, "number": "3" },
              "project": { "id": V, "kind": "mod", "slug": "x", "status": "ready" } },
            { "at": 0, "version": { "id": "../x", "number": "4" }, "project": card() },
            { "at": -1, "version": { "id": V }, "project": card() },
        ]});
        let ready = ready_of(&answer, &asked);
        assert_eq!(ready.len(), 1, "{ready:?}");
        assert_eq!(ready[0].game, "26.3");
        assert_eq!(ready[0].title, "Lithium");
        assert!(!ready[0].number.contains('\u{202E}'));
        assert!(ready_of(&json!({ "ready": "x" }), &asked).is_empty());
    }

    #[test]
    fn the_feed_shows_what_is_still_waited_for_and_not_hidden() {
        let ready = |game: &str, version: &str| FavReady {
            project: P.into(),
            game: game.into(),
            loader: "fabric".into(),
            version_id: version.into(),
            number: "1".into(),
            title: "Lithium".into(),
            kind: "mod".into(),
            icon: None,
        };
        let stored = Stored {
            ready: vec![ready("1.21.1", V), ready("26.3", V)],
            ..Stored::default()
        };
        let waits = [wait("26.3", "fabric")];
        let shown = waited(&stored, &waits);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].game, "26.3");
        assert_ne!(ready("26.3", V).key(), ready("26.3", P).key());
    }
}
