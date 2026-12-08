//! Key-binding conflicts of an installation: the list, a key changed or
//! cleared, and "Not in the way". Nothing of the keys, actions or mods is logged.

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::error::{LauncherError, LauncherResult};
use crate::game_settings::conflicts::{self, Action, FineEntry, MODIFIERS, NO_KEY, View};
use crate::state::AppState;
use crate::state::dto::MutationRequest;
use crate::storage::models::InstanceFile;
use crate::storage::paths::InstanceId;

/// The longest action ID taken from the window (the file's own are at most 124).
const MAX_ACTION: usize = 124;

fn modifiers_of(instance: &InstanceFile) -> bool {
    crate::game_settings::keeps_modifiers(instance.loader.as_ref().map(|l| l.kind))
}

fn not_read() -> LauncherError {
    LauncherError::internal("Couldn’t read the game’s keys.")
}

fn not_written() -> LauncherError {
    LauncherError::internal("Couldn’t save the key.")
}

/// The installation's key conflicts, each action named by its mod's files.
#[tauri::command(async)]
pub async fn key_conflicts(
    state: State<'_, AppState>,
    instance_id: InstanceId,
) -> LauncherResult<View> {
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let running = super::instance_plays(&state, instance_id);
    let modifiers = modifiers_of(&instance);
    tauri::async_runtime::spawn_blocking(move || {
        conflicts::view(&root, instance_id, modifiers, running).map_err(|_| not_read())
    })
    .await
    .map_err(|_| not_read())?
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeySetPayload {
    pub instance_id: InstanceId,
    /// The action, as the list named it: `key.jei.showRecipe`.
    pub action: String,
    /// The new key's name (`key.keyboard.b`, `key.mouse.4`), or none to clear it.
    pub key: Option<String>,
    /// Forge's modifier: `CONTROL`, `SHIFT` or `ALT`.
    #[serde(default)]
    pub modifier: Option<String>,
    /// Write even though another action has the key.
    #[serde(default)]
    pub anyway: bool,
}

/// What `key_set` answers: the actions that already have the key, and nothing
/// written; or the list after the change.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeySetAnswer {
    pub taken: Vec<Action>,
    pub view: Option<View>,
}

/// Bounds a payload's action, key and modifier before anything reads them.
fn checked(payload: &KeySetPayload, modifiers: bool) -> LauncherResult<(String, Option<String>)> {
    let bad = || LauncherError::invalid_input("The game doesn’t have this key.");
    let action = &payload.action;
    if action.is_empty()
        || action.len() > MAX_ACTION
        || !crate::game_settings::options::plain_key(&format!("key_{action}"))
    {
        return Err(bad());
    }
    let key = payload.key.clone().unwrap_or_else(|| NO_KEY.to_owned());
    if !conflicts::writable_key(&key) {
        return Err(bad());
    }
    let modifier = match payload.modifier.as_deref() {
        None | Some("NONE") => None,
        Some(m) if modifiers && MODIFIERS.contains(&m) && key != NO_KEY => Some(m.to_owned()),
        Some(_) => return Err(bad()),
    };
    Ok((key, modifier))
}

/// The installation and its file's text, when its keys may be changed now.
fn changeable(
    state: &AppState,
    id: InstanceId,
) -> LauncherResult<(crate::storage::paths::DataRoot, InstanceFile)> {
    let (root, instance) = crate::mods::content::instance_of(state, id)?;
    state.activity().ensure_instance_idle(id)?;
    if super::instance_plays(state, id) {
        return Err(LauncherError::invalid_input(
            "The game for this installation is running. Change its keys after it closes.",
        ));
    }
    Ok((root, instance))
}

/// Changes or clears one action's key through the shared game settings
/// A key another action has is written only with `anyway`.
#[tauri::command(async)]
pub async fn key_set(
    state: State<'_, AppState>,
    request: MutationRequest<KeySetPayload>,
) -> LauncherResult<KeySetAnswer> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let id = payload.instance_id;
    let (root, instance) = changeable(&state, id)?;
    let modifiers = modifiers_of(&instance);
    let (key, modifier) = checked(&payload, modifiers)?;
    let choice = state.settings().game_settings;
    let groups = if instance.own_game_settings {
        Vec::new()
    } else {
        choice.groups()
    };
    let action = payload.action;
    let anyway = payload.anyway;
    let cleared = key == NO_KEY;
    let answer = tauri::async_runtime::spawn_blocking(move || {
        let game = root.game_dir(id);
        let text = crate::game_settings::read_options(&game)
            .map_err(|_| not_read())?
            .ok_or_else(|| LauncherError::invalid_input("The game doesn’t have this key."))?;
        let listed = text
            .lines()
            .filter_map(|l| l.split_once(':'))
            .any(|(k, _)| {
                crate::game_settings::options::canonical_key(k) == format!("key_{action}")
            });
        if !listed {
            return Err(LauncherError::invalid_input(
                "The game doesn’t have this key.",
            ));
        }
        if !cleared && !anyway {
            let taken = conflicts::taken(
                &root,
                id,
                &text,
                modifiers,
                &action,
                &key,
                modifier.as_deref(),
            );
            if !taken.is_empty() {
                return Ok(KeySetAnswer { taken, view: None });
            }
        }
        let value = match &modifier {
            Some(m) => format!("{key}:{m}"),
            None => key,
        };
        crate::game_settings::set_key(
            &root,
            id,
            &format!("key_{action}"),
            &value,
            &groups,
            modifiers,
        )
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidInput {
                LauncherError::invalid_input(
                    "This version of the game stores its key settings differently.",
                )
            } else {
                not_written()
            }
        })?;
        let view = conflicts::view(&root, id, modifiers, false).map_err(|_| not_read())?;
        Ok(KeySetAnswer {
            taken: Vec::new(),
            view: Some(view),
        })
    })
    .await
    .map_err(|_| not_written())??;
    if answer.view.is_some() {
        crate::stats::keys(
            &state,
            if cleared {
                crate::stats::KeysStep::Cleared
            } else {
                crate::stats::KeysStep::Changed
            },
        );
    }
    Ok(answer)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyFinePayload {
    pub instance_id: InstanceId,
    pub key: String,
    #[serde(default)]
    pub modifier: Option<String>,
}

/// Marks the conflict on a key "Not in the way": it leaves the count until another
/// action comes onto that key. The actions are the ones the core reads now.
#[tauri::command(async)]
pub async fn key_fine(
    state: State<'_, AppState>,
    request: MutationRequest<KeyFinePayload>,
) -> LauncherResult<View> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let id = payload.instance_id;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    let modifiers = modifiers_of(&instance);
    let bad = || LauncherError::invalid_input("This key has no conflict.");
    if !conflicts::writable_key(&payload.key) || payload.key == NO_KEY {
        return Err(bad());
    }
    let modifier = match payload.modifier.as_deref() {
        None | Some("NONE") => None,
        Some(m) if modifiers && MODIFIERS.contains(&m) => Some(m.to_owned()),
        Some(_) => return Err(bad()),
    };
    let running = super::instance_plays(&state, id);
    let key = payload.key;
    let view = tauri::async_runtime::spawn_blocking(move || {
        let text = crate::game_settings::read_options(&root.game_dir(id))
            .map_err(|_| not_read())?
            .ok_or_else(bad)?;
        let (bound, _) = conflicts::bound(&text, modifiers);
        let group = conflicts::groups(&bound)
            .into_iter()
            .find(|((k, m), _)| *k == key && *m == modifier)
            .ok_or_else(bad)?;
        let ((key, modifier), actions) = group;
        conflicts::add_fine(
            &root,
            id,
            FineEntry {
                key,
                modifier,
                actions,
                pack: false,
            },
        )
        .map_err(|_| not_written())?;
        conflicts::view(&root, id, modifiers, running).map_err(|_| not_read())
    })
    .await
    .map_err(|_| not_written())??;
    crate::stats::keys(&state, crate::stats::KeysStep::Fine);
    Ok(view)
}

/// Counts that the installation page showed conflicts (once a day at most by the
/// statistics' own limit). Nothing of the installation goes with it.
#[tauri::command]
pub fn key_conflicts_shown(state: State<'_, AppState>) {
    crate::stats::keys(&state, crate::stats::KeysStep::Shown);
}
