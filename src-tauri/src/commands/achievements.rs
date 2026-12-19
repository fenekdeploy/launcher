//! Commands of the achievements: what was earned now, the screen, and
//! the screen seen. The work runs off the main thread: the first check reads
//! every world on this computer, and the screen reads game and mod jars.

use tauri::{AppHandle, Manager, Runtime};

use crate::achievements::{self, Check, View};
use crate::error::{LauncherError, LauncherResult};
use crate::state::AppState;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Works out what is earned now; what was earned by this check and how much
/// the player has not seen. None before a data folder is chosen. Signed in to
/// a Fenek account, it first takes what the account's other devices earned and
/// afterwards sends what this one did, at most every two minutes, and at once
/// when this check earned something.
#[tauri::command]
pub async fn achievements_check<R: Runtime>(
    app: AppHandle<R>,
    language: String,
) -> LauncherResult<Option<Check>> {
    if !crate::advancements::valid_language(&language) {
        return Err(LauncherError::invalid_input(
            "This language does not exist.",
        ));
    }
    let friends = std::sync::Arc::clone(&app.state::<std::sync::Arc<crate::friends::Friends>>());
    let view = friends.view();
    let count = view.signed_in.then_some(view.friends.len() as u64);
    let root = app.state::<AppState>().data_root();
    // Another account than the store's last exchanged with: at once, so what it
    // holds and what goes to it are its own.
    let unbound = match (friends.me(), &root) {
        (Some(me), Some(root)) => !achievements::account::bound(root, &me),
        _ => false,
    };
    let exchange = view.signed_in && root.is_some() && achievements::account::due(unbound);
    if exchange && let Some(root) = &root {
        achievements::account::pull(&friends, &app, root).await;
    }
    let checking = app.clone();
    let check = tauri::async_runtime::spawn_blocking(move || {
        achievements::check(&checking.state::<AppState>(), count, &language, now())
    })
    .await
    .map_err(|_| LauncherError::internal("The achievements check stopped."))?;
    // Something just earned goes at once: the cosmetics it opens wait for it.
    let fresh = check.as_ref().is_some_and(|c| !c.fresh.is_empty());
    if view.signed_in
        && (exchange || fresh)
        && let Some(root) = &root
    {
        achievements::account::push(&friends, &app, root).await;
    }
    Ok(check)
}

/// Everything on the achievements screen, in the launcher's `language`.
#[tauri::command]
pub async fn achievements_view<R: Runtime>(
    app: AppHandle<R>,
    language: String,
) -> LauncherResult<Option<View>> {
    if !crate::advancements::valid_language(&language) {
        return Err(LauncherError::invalid_input(
            "This language does not exist.",
        ));
    }
    let friends = std::sync::Arc::clone(&app.state::<std::sync::Arc<crate::friends::Friends>>());
    let signed_in = friends.view().signed_in;
    let root = app.state::<AppState>().data_root();
    let viewing = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        achievements::view_with_tabs_changed(&viewing.state::<AppState>(), &language)
    })
    .await
    .map_err(|_| LauncherError::internal("The achievements screen stopped."))?;
    let Some((view, tabs_changed)) = result else {
        return Ok(None);
    };
    // Whole-tab cosmetics check `tab/<root>` on the server: push right away when
    // viewing the screen records a newly completed tab (or an earlier push failed).
    if signed_in
        && let Some(root) = &root
        && (tabs_changed || achievements::account::has_unsent_tabs(root))
    {
        achievements::account::push(&friends, &app, root).await;
    }
    Ok(Some(view))
}

/// The player opened the achievements: what was new is seen.
#[tauri::command]
pub fn achievements_seen(state: tauri::State<'_, AppState>) {
    achievements::seen(&state, now());
}

/// Shows up to three of the account's achievements to its friends by the nick
/// (an empty list shows none).
#[tauri::command]
pub async fn achievements_show<R: Runtime>(
    app: AppHandle<R>,
    ids: Vec<String>,
) -> Result<(), crate::friends::FriendsProblem> {
    let friends = std::sync::Arc::clone(&app.state::<std::sync::Arc<crate::friends::Friends>>());
    let Some(root) = app.state::<AppState>().data_root() else {
        return Err(crate::friends::FriendsProblem::Invalid);
    };
    achievements::account::show(&friends, &app, &root, ids).await
}

/// An achievement's drawing that the signed book brought, as a `data:` URL; none when
/// the book has none for `id`.
#[tauri::command]
pub fn achievements_picture(id: String, moving: bool) -> LauncherResult<Option<String>> {
    if !achievements::book::plain(&id) {
        return Err(LauncherError::invalid_input("This answer isn’t valid."));
    }
    Ok(achievements::picture(&id, moving).map(|webp| {
        use base64::Engine as _;
        format!(
            "data:image/webp;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(webp)
        )
    }))
}
