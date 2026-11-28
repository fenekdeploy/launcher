//! Commands of the Minecraft skin and cape: what a saved Microsoft
//! account wears in Minecraft, and changing it from the Skins section.

use std::sync::Arc;

use serde::Deserialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::install::service::BoxFuture;
use crate::mc_friends::TokenProblem;
use crate::mc_friends::wire::Person;
use crate::mc_skin::{Host, McSkin, Problem, View};
use crate::secrets::SecretString;
use crate::skins::Skins;
use crate::state::AppState;

/// The longest id or key the interface may name.
const MAX_NAMED: usize = 64;

/// The app as [`McSkin`] sees it.
pub struct TauriHost<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> Host for TauriHost<R> {
    fn token(
        &self,
        profile_id: &str,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>> {
        let id = profile_id.to_owned();
        Box::pin(async move { super::mc_friends::services_token(&self.0, &id, fresh).await })
    }

    fn accounts(&self) -> Vec<Person> {
        super::mc_friends::people(&self.0)
    }

    fn selected(&self) -> Option<String> {
        super::mc_friends::selected(&self.0)
    }

    fn root(&self) -> Option<std::path::PathBuf> {
        self.0
            .state::<AppState>()
            .data_root()
            .map(|root| root.path().to_path_buf())
    }

    fn texture(&self, id: &str) -> BoxFuture<'_, Option<Vec<u8>>> {
        let id = id.to_owned();
        Box::pin(async move {
            let skins = Arc::clone(&self.0.state::<Arc<Skins>>());
            skins.mojang_texture(&id).await
        })
    }

    fn now(&self) -> i64 {
        chrono::Utc::now().timestamp()
    }
}

fn mc_skin<R: Runtime>(app: &AppHandle<R>) -> Arc<McSkin> {
    Arc::clone(&app.state::<Arc<McSkin>>())
}

fn named(text: &str) -> Result<(), Problem> {
    if text.is_empty() || text.len() > MAX_NAMED {
        Err(Problem::NoAccount)
    } else {
        Ok(())
    }
}

/// A word of `usage::SKINS`; never which skin or whose.
fn count<R: Runtime>(app: &AppHandle<R>, result: &Result<View, Problem>, word: &str) {
    let word = match result {
        Ok(_) => word,
        // Asked for nothing the account could wear: not a failure of Minecraft's.
        Err(Problem::NotASkin | Problem::NoAccount) => return,
        Err(_) => "mc_failed",
    };
    crate::stats::event(&app.state::<AppState>(), crate::stats::Area::Skin, word);
}

/// A changed skin shows in the rail's head at once.
fn changed<R: Runtime>(app: &AppHandle<R>, result: &Result<View, Problem>) {
    if let Ok(view) = result {
        app.state::<Arc<Skins>>()
            .forget_microsoft_head(&view.account.id);
    }
}

/// What one of the Microsoft accounts wears in Minecraft; the one played as
/// (or the first) without an id.
#[tauri::command]
pub async fn mc_skin_state<R: Runtime>(
    app: AppHandle<R>,
    profile_id: Option<String>,
) -> Result<View, Problem> {
    if let Some(id) = &profile_id {
        named(id)?;
    }
    mc_skin(&app).view(profile_id.as_deref()).await
}

/// What to put on in Minecraft: the core's picked skin (a file, one from
/// "Create", the editor or by nick), or a texture of our skins service by
/// its hash (the wardrobe, the catalog). Never a picture of the page's.
#[derive(Debug, Deserialize)]
#[serde(tag = "from", rename_all = "camelCase", deny_unknown_fields)]
pub enum Source {
    Picked { slim: bool },
    Texture { hash: String, slim: bool },
}

/// Puts a skin on in Minecraft.
#[tauri::command]
pub async fn mc_skin_wear<R: Runtime>(
    app: AppHandle<R>,
    profile_id: String,
    source: Source,
) -> Result<View, Problem> {
    named(&profile_id)?;
    let skins = Arc::clone(&app.state::<Arc<Skins>>());
    let (png, slim) = match source {
        Source::Picked { slim } => (skins.picked_skin().ok_or(Problem::NotASkin)?, slim),
        Source::Texture { hash, slim } => {
            if !crate::skins::is_hash(&hash) {
                return Err(Problem::NotASkin);
            }
            let png = skins.texture_png(&hash).await.map_err(|e| match e {
                crate::skins::SkinsProblem::Network => Problem::Network,
                _ => Problem::Server,
            })?;
            (png, slim)
        }
    };
    let result = mc_skin(&app).wear(&profile_id, &png, slim).await;
    count(&app, &result, "mc_wore");
    changed(&app, &result);
    result
}

/// Puts back a skin worn before, kept on this computer.
#[tauri::command]
pub async fn mc_skin_restore<R: Runtime>(
    app: AppHandle<R>,
    profile_id: String,
    key: String,
) -> Result<View, Problem> {
    named(&profile_id)?;
    if key.len() > MAX_NAMED {
        return Err(Problem::Gone);
    }
    let result = mc_skin(&app).restore(&profile_id, &key).await;
    count(&app, &result, "mc_returned");
    changed(&app, &result);
    result
}

/// Wears one of the account's capes, or none.
#[tauri::command]
pub async fn mc_skin_cape<R: Runtime>(
    app: AppHandle<R>,
    profile_id: String,
    cape_id: Option<String>,
) -> Result<View, Problem> {
    named(&profile_id)?;
    if cape_id.as_ref().is_some_and(|id| id.len() > MAX_NAMED) {
        return Err(Problem::Gone);
    }
    let result = mc_skin(&app).cape(&profile_id, cape_id.as_deref()).await;
    count(&app, &result, "mc_cape");
    result
}

/// The note about a change made on minecraft.net was read.
#[tauri::command]
pub async fn mc_skin_seen<R: Runtime>(
    app: AppHandle<R>,
    profile_id: String,
) -> Result<View, Problem> {
    named(&profile_id)?;
    mc_skin(&app).seen(&profile_id).await
}
