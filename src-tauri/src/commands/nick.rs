//! Commands of the nick in Minecraft: the nick window's account, a
//! nick checked, free nicks suggested, the first nick made and a nick changed.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime};

use crate::auth::service::AuthService;
use crate::install::service::BoxFuture;
use crate::mc_friends::TokenProblem;
use crate::nick::{Check, Host, Nick, Problem, View};
use crate::secrets::SecretString;
use crate::state::AppState;

/// The longest id or nick the interface may name.
const MAX_NAMED: usize = 64;

/// The app as [`Nick`] sees it.
pub struct TauriHost<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> TauriHost<R> {
    fn auth(&self) -> Arc<AuthService> {
        Arc::clone(&self.0.state::<Arc<AuthService>>())
    }
}

impl<R: Runtime> Host for TauriHost<R> {
    fn token(
        &self,
        profile_id: Option<&str>,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>> {
        let id = profile_id.map(str::to_owned);
        Box::pin(async move {
            let auth = self.auth();
            match id {
                Some(id) => auth.services_token(&id, fresh).await,
                None => auth.setup_token(fresh).await,
            }
            .map_err(|e| TokenProblem::of(e.code))
        })
    }

    fn waiting(&self) -> bool {
        self.auth().nick_setup() == Some(crate::state::dto::NickSetup::Nick)
    }

    fn accounts(&self) -> Vec<(String, String)> {
        self.0
            .state::<AppState>()
            .accounts_file()
            .accounts
            .into_iter()
            .map(|a| (a.profile_id, a.profile_name))
            .collect()
    }

    fn created(&self) -> BoxFuture<'_, Result<(), TokenProblem>> {
        Box::pin(async move {
            self.auth()
                .recheck_setup()
                .await
                .map_err(|e| TokenProblem::of(e.code))
        })
    }

    fn renamed(&self, profile_id: &str, name: &str) {
        let _ = self.auth().renamed(profile_id, name);
    }

    fn root(&self) -> Option<std::path::PathBuf> {
        self.0
            .state::<AppState>()
            .data_root()
            .map(|root| root.path().to_path_buf())
    }

    fn count(&self, word: &'static str) {
        crate::stats::event(&self.0.state::<AppState>(), crate::stats::Area::Nick, word);
    }

    fn now(&self) -> i64 {
        chrono::Utc::now().timestamp()
    }
}

fn nick<R: Runtime>(app: &AppHandle<R>) -> Arc<Nick> {
    Arc::clone(&app.state::<Arc<Nick>>())
}

fn named(text: &str) -> Result<(), Problem> {
    if text.is_empty() || text.len() > MAX_NAMED {
        Err(Problem::NoAccount)
    } else {
        Ok(())
    }
}

fn typed(name: &str) -> Result<(), Problem> {
    if name.len() > MAX_NAMED {
        Err(Problem::NotAllowed)
    } else {
        Ok(())
    }
}

/// The nick window's account: the sign-in waiting for its nick without an id.
#[tauri::command]
pub async fn nick_view<R: Runtime>(
    app: AppHandle<R>,
    profile_id: Option<String>,
) -> Result<View, Problem> {
    if let Some(id) = &profile_id {
        named(id)?;
    }
    nick(&app).view(profile_id.as_deref()).await
}

/// Whether Minecraft has a nick free.
#[tauri::command]
pub async fn nick_check<R: Runtime>(
    app: AppHandle<R>,
    profile_id: Option<String>,
    name: String,
) -> Result<Check, Problem> {
    if let Some(id) = &profile_id {
        named(id)?;
    }
    typed(&name)?;
    nick(&app).check(profile_id.as_deref(), &name).await
}

/// Up to three free nicks made of words.
#[tauri::command]
pub async fn nick_suggest<R: Runtime>(
    app: AppHandle<R>,
    profile_id: Option<String>,
) -> Result<Vec<String>, Problem> {
    if let Some(id) = &profile_id {
        named(id)?;
    }
    nick(&app).suggest(profile_id.as_deref()).await
}

/// Makes the first nick of the sign-in waiting for one, which saves it.
#[tauri::command]
pub async fn nick_create<R: Runtime>(
    app: AppHandle<R>,
    name: String,
    suggested: bool,
) -> Result<View, Problem> {
    typed(&name)?;
    nick(&app).create(&name, suggested).await
}

/// Changes a saved account's nick.
#[tauri::command]
pub async fn nick_change<R: Runtime>(
    app: AppHandle<R>,
    profile_id: String,
    name: String,
    suggested: bool,
) -> Result<View, Problem> {
    named(&profile_id)?;
    typed(&name)?;
    nick(&app).change(&profile_id, &name, suggested).await
}

/// Checks the sign-in waiting for its Xbox profile or nick again (back from
/// xbox.com). What it finds reaches the interface with the account's state.
#[tauri::command]
pub async fn nick_recheck<R: Runtime>(app: AppHandle<R>) -> Result<(), Problem> {
    let auth = Arc::clone(&app.state::<Arc<AuthService>>());
    if auth.nick_setup().is_none() {
        return Ok(());
    }
    // A failure is already the sign-in's own error, as the account shows it.
    let _ = auth.recheck_setup().await;
    Ok(())
}
