//! Commands of the "Minecraft" tab in "Friends and chats": Minecraft's own
//! friends of a saved Microsoft account, and what the core needs from the app for them.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::auth::service::AuthService;
use crate::install::service::BoxFuture;
use crate::mc_friends::wire::{Person, Prefs};
use crate::mc_friends::{ActProblem, Ask, Host, McFriends, Note, STATE_EVENT, TokenProblem, View};
use crate::secrets::SecretString;
use crate::state::AppState;
use crate::storage::models::OperationKind;
use crate::storage::models::ProfileRef;
use crate::switches::{self, Switch};

/// The Minecraft services token of a saved account; `fresh` after a refusal.
pub(super) async fn services_token<R: Runtime>(
    app: &AppHandle<R>,
    profile_id: &str,
    fresh: bool,
) -> Result<SecretString, TokenProblem> {
    let auth = Arc::clone(&app.state::<Arc<AuthService>>());
    auth.services_token(profile_id, fresh)
        .await
        .map_err(|e| TokenProblem::of(e.code))
}

/// The saved Microsoft accounts.
pub(super) fn people<R: Runtime>(app: &AppHandle<R>) -> Vec<Person> {
    app.state::<AppState>()
        .accounts_file()
        .accounts
        .into_iter()
        .map(|a| Person {
            id: a.profile_id,
            name: a.profile_name,
        })
        .collect()
}

/// The chosen account when it is a Microsoft one.
pub(super) fn selected<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    match app.state::<AppState>().accounts_file().default_profile {
        Some(ProfileRef::Microsoft { id }) => Some(id),
        _ => None,
    }
}

/// The app as [`McFriends`] sees it.
pub struct TauriHost<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> Host for TauriHost<R> {
    fn token(
        &self,
        profile_id: &str,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>> {
        let id = profile_id.to_owned();
        Box::pin(async move { services_token(&self.0, &id, fresh).await })
    }

    fn accounts(&self) -> Vec<Person> {
        people(&self.0)
    }

    fn selected(&self) -> Option<String> {
        selected(&self.0)
    }

    fn playing(&self) -> bool {
        self.0
            .state::<AppState>()
            .activity()
            .current()
            .is_some_and(|a| a.kind == OperationKind::Launch)
    }

    fn switched_off(&self) -> bool {
        switches::is_off(Switch::MinecraftFriends)
    }

    fn refresh_switches(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let now = chrono::Utc::now().timestamp();
            if switches::fresh(now) {
                return;
            }
            let state = self.0.state::<AppState>();
            if state.network() == crate::state::dto::NetworkStatus::Offline {
                return;
            }
            let Ok(client) = crate::net::PublicClient::new(
                crate::net::SourcePolicy::Routes,
                state.app_version(),
            ) else {
                return;
            };
            switches::refresh(state.data_root().as_ref(), &client, now).await;
        })
    }

    fn now(&self) -> i64 {
        chrono::Utc::now().timestamp()
    }

    fn emit(&self, view: &View) {
        let _ = self.0.emit(STATE_EVENT, view);
    }

    fn was_used(&self) -> bool {
        let root = self.0.state::<AppState>().data_root();
        root.as_ref().is_some_and(|root| {
            crate::download::resolve_managed_path(root, USED).is_ok_and(|path| path.is_file())
        })
    }

    fn remember_used(&self) {
        let root = self.0.state::<AppState>().data_root();
        let Some(root) = root.as_ref() else {
            return;
        };
        if let Ok(path) = crate::download::resolve_managed_path(root, USED) {
            let _ = path
                .parent()
                .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                && crate::storage::atomic::write(&path, b"{}").is_ok();
        }
    }

    /// As the launcher's own friends tell about requests: only when the player
    /// wants notifications and the launcher is not in front. The name is
    /// checked by the core (1 to 16 of `[A-Za-z0-9_]`).
    fn notify(&self, note: &Note) {
        use tauri_plugin_notification::NotificationExt as _;
        let app = &self.0;
        let settings = app.state::<AppState>().settings();
        if !settings.chat_notifications
            || crate::lifecycle::main_window_in_front(app)
            || !crate::lifecycle::can_notify()
        {
            return;
        }
        let (name, words) = match note {
            Note::Request(name) => (
                name,
                crate::friends::mc_request_words(settings.language.as_str()),
            ),
            Note::OpenedWorld(name) => (
                name,
                crate::friends::mc_world_words(settings.language.as_str()),
            ),
        };
        let _ = app
            .notification()
            .builder()
            .title(crate::friends::notification_text(name, 64))
            .body(words)
            .extra(
                crate::clicked::KEY,
                crate::clicked::Target::Minecraft.extra(),
            )
            .show();
    }
}

/// Kept once the tab was opened on this computer, so the list is kept up to
/// date in the next runs too.
const USED: &str = "shared/mc-friends.json";

fn mc_friends<R: Runtime>(app: &AppHandle<R>) -> Arc<McFriends> {
    Arc::clone(&app.state::<Arc<McFriends>>())
}

/// What the tab shows now.
#[tauri::command]
pub fn mc_friends_state<R: Runtime>(app: AppHandle<R>) -> View {
    mc_friends(&app).view()
}

/// The tab opened or closed: it is kept up to date at the game's pace while open.
#[tauri::command]
pub fn mc_friends_open<R: Runtime>(app: AppHandle<R>, open: bool) {
    mc_friends(&app).set_open(open);
    if open {
        count(&app, "opened");
    }
}

/// "Play together" was pressed: counted, as the installation starts through the
/// launch bar like any other.
#[tauri::command]
pub fn mc_friends_play_together<R: Runtime>(app: AppHandle<R>) {
    count(&app, "play_together");
}

/// One more of a word of `usage::MC_FRIENDS`, while the statistics are on.
fn count<R: Runtime>(app: &AppHandle<R>, word: &'static str) {
    crate::stats::event(
        &app.state::<AppState>(),
        crate::stats::Area::McFriends,
        word,
    );
}

/// Shows another saved Microsoft account's friends.
#[tauri::command]
pub fn mc_friends_choose<R: Runtime>(app: AppHandle<R>, profile_id: String) -> Option<View> {
    let friends = mc_friends(&app);
    (profile_id.len() <= 64 && friends.choose(&profile_id)).then(|| friends.view())
}

/// A request by name, or accepting, declining, cancelling or removing by id.
#[tauri::command]
pub async fn mc_friends_act<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    target: String,
) -> Result<View, ActProblem> {
    if target.len() > 64 {
        return Err(ActProblem::BadTarget);
    }
    let counted = match action.as_str() {
        "request" => Some("requested"),
        "accept" => Some("accepted"),
        _ => None,
    };
    let ask = match action.as_str() {
        "request" => Ask::Request(target.trim().to_owned()),
        "accept" => Ask::Accept(target),
        "decline" => Ask::Decline(target),
        "cancel" => Ask::Cancel(target),
        "remove" => Ask::Remove(target),
        _ => return Err(ActProblem::BadTarget),
    };
    let view = mc_friends(&app).act(ask).await?;
    if let Some(word) = counted {
        count(&app, word);
    }
    Ok(view)
}

/// The game's two switches, "Friend list" and "Accept friend requests".
#[tauri::command]
pub async fn mc_friends_set_prefs<R: Runtime>(
    app: AppHandle<R>,
    friends: bool,
    accept_invites: bool,
) -> Result<View, ActProblem> {
    mc_friends(&app)
        .set_prefs(Prefs {
            friends,
            accept_invites,
        })
        .await
}
