//! The touch controls of a phone in the launcher:
//! what the card on the installation page shows and changes, the editor
//! (the game screen's own, opened by `GamePlugin.touchEdit`), and layouts given away and
//! taken: as a file, as a code, in a chat. A layout from someone else is read by
//! `touch_layout` and `touch_import`, which let through only known controls and keys.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime, State};

use super::run_blocking;
use crate::error::{LauncherError, LauncherResult};
use crate::state::AppState;
use crate::state::activity::InstanceHold;
use crate::state::dto::MutationRequest;
use crate::storage::models::OperationKind;
use crate::storage::paths::InstanceId;
use crate::touch_import::{self, Refusal, Screen};
use crate::touch_layout::{self, TouchFound, TouchLayoutView};

/// The layouts whose pictures one call draws: the ready ones, the card's and one more.
const MAX_PICTURES: usize = 9;
/// The game behind the buttons when an installation has no screenshot of its own; the
/// interface shows the same one.
const PICTURE: &[u8] = include_bytes!("../../../src/assets/touch-world.webp");
/// A screenshot shown behind the editor, at most.
const MAX_SCREENSHOT: u64 = 32 * 1024 * 1024;

fn game_dir(state: &AppState, id: InstanceId) -> LauncherResult<PathBuf> {
    let (root, _) = crate::mods::content::instance_of(state, id)?;
    Ok(root.game_dir(id))
}

/// The layout for every installation without its own; the app's own file on a phone.
fn for_all() -> Option<PathBuf> {
    phone::for_all()
}

fn view_of(dir: &Path) -> TouchLayoutView {
    TouchLayoutView {
        undo: touch_layout::undoable(),
        ..touch_layout::read(dir, for_all().as_deref())
    }
}

#[tauri::command]
pub async fn touch_layout(
    state: State<'_, AppState>,
    instance_id: InstanceId,
) -> LauncherResult<TouchLayoutView> {
    let dir = game_dir(&state, instance_id)?;
    run_blocking(move || view_of(&dir)).await
}

/// A change of a layout: what the installation has now and the number "Undo" gives back.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchChanged {
    pub undo: u64,
}

/// Keeps the games of these installations from starting while their layouts are written;
/// refused while one plays or installs.
fn hold(
    state: &AppState,
    ids: impl IntoIterator<Item = InstanceId>,
) -> LauncherResult<Vec<InstanceHold>> {
    ids.into_iter()
        .map(|id| state.activity().hold_instance(OperationKind::Backup, id))
        .collect()
}

/// Puts a ready layout in an installation, or takes its own away. Not while it plays or
/// installs: the game screen writes the same file.
#[tauri::command]
pub async fn set_touch_layout(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::TouchLayoutPayload>,
) -> LauncherResult<TouchChanged> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let dir = game_dir(&state, id)?;
    let _held = hold(&state, [id])?;
    let preset = request.payload.preset;
    let undo = run_blocking(move || touch_layout::set(&dir, preset.as_deref())).await??;
    Ok(TouchChanged { undo })
}

/// A layout for an installation, or for every one (`None`). Without `layout`, the one
/// `instance_id` has goes to every installation.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PutTouchLayout {
    pub instance_id: Option<InstanceId>,
    pub layout: Value,
}

/// Puts someone's layout, as [`load_touch_layout`] or [`read_touch_code`] gave it, read
/// again here as from anyone.
#[tauri::command]
pub async fn put_touch_layout<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: MutationRequest<PutTouchLayout>,
) -> LauncherResult<TouchChanged> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let PutTouchLayout {
        instance_id,
        layout,
    } = request.payload;
    let undo = if let Some(id) = instance_id {
        let dir = game_dir(&state, id)?;
        let _held = hold(&state, [id])?;
        let plan = plan(&app, &state, Some(id))?;
        run_blocking(move || {
            let fit = touch_layout::clean(&layout).map(|l| phone::received(&plan, &l).unwrap_or(l));
            touch_layout::put(&dir, &fit.unwrap_or(layout))
        })
        .await??
    } else {
        let ids = state.instance_ids();
        let _held = hold(&state, ids.iter().copied())?;
        let dirs = ids
            .iter()
            .map(|id| game_dir(&state, *id))
            .collect::<LauncherResult<Vec<_>>>()?;
        run_blocking(move || {
            let file = for_all().ok_or_else(only_on_a_phone)?;
            touch_layout::put_everywhere(&file, &dirs, &layout)
        })
        .await??
    };
    Ok(TouchChanged { undo })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UndoTouchLayout {
    pub undo: u64,
}

/// "Undo" of the last change of a layout. Not while anything plays: it may be the
/// installation the change was in.
#[tauri::command]
pub async fn undo_touch_layout(
    state: State<'_, AppState>,
    request: MutationRequest<UndoTouchLayout>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let _held = hold(&state, state.instance_ids())?;
    let number = request.payload.undo;
    run_blocking(move || touch_layout::undo(number)).await?
}

/// The layout an installation plays with as a code, for a friend's chat or the clipboard.
#[tauri::command]
pub async fn touch_code(
    state: State<'_, AppState>,
    instance_id: InstanceId,
) -> LauncherResult<String> {
    let dir = game_dir(&state, instance_id)?;
    run_blocking(move || touch_layout::code(&view_of(&dir).layout)).await
}

/// Saves the layout as a file; its name, or none when the player closed the dialog.
#[tauri::command]
pub async fn save_touch_layout<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    instance_id: InstanceId,
    title: Option<String>,
) -> LauncherResult<Option<String>> {
    let dir = game_dir(&state, instance_id)?;
    let title = super::window_title(title, "Save the button layout");
    let filter = crate::file_dialog::Filter {
        name: "JSON",
        extensions: &["json"],
    };
    let name = "fenek-buttons.json".to_owned();
    let target = crate::file_dialog::save_file(&app, title, name, filter)
        .await
        .map_err(crate::file_dialog::FileProblem::launcher_error)?;
    let Some(target) = target else {
        return Ok(None);
    };
    let path = target.path().to_path_buf();
    run_blocking(move || std::fs::write(path, touch_layout::to_file(&view_of(&dir).layout)))
        .await?
        .map_err(|_| LauncherError::internal("Couldn’t save the file."))?;
    target
        .finish()
        .await
        .map_err(crate::file_dialog::FileProblem::launcher_error)
}

/// Where "Load a layout" takes one from.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchFrom {
    File,
    Clipboard,
}

/// What "Load a layout" found.
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TouchLoaded {
    /// The player closed the dialog.
    Nothing,
    Found {
        #[serde(flatten)]
        found: TouchFound,
        /// The launcher the layout was made in.
        launcher: &'static str,
        /// The words on the buttons that have nothing like them here.
        lost: Vec<String>,
    },
    /// Not a layout, or one with no buttons to take over.
    NotALayout,
    /// A layout of a newer version of `launcher`.
    Newer { launcher: &'static str },
}

const OURS: &str = "Fenek Launcher";

/// Reads what a player picked: our own file or a code in a text file, else another
/// launcher's layout, placed for this phone's screen.
fn loaded(bytes: &[u8], screen: Screen) -> TouchLoaded {
    let ours = match std::str::from_utf8(bytes) {
        Ok(text) if text.trim_start().starts_with('{') => touch_layout::from_json(bytes),
        Ok(text) => touch_layout::from_code(text),
        Err(_) => Err(false),
    };
    match ours {
        Ok(found) => {
            return TouchLoaded::Found {
                found,
                launcher: OURS,
                lost: Vec::new(),
            };
        }
        Err(true) => return TouchLoaded::Newer { launcher: OURS },
        Err(false) => {}
    }
    match touch_import::import(bytes, screen) {
        Ok(got) => match TouchFound::of(&got.layout) {
            Some(found) => TouchLoaded::Found {
                found,
                launcher: got.family.name(),
                lost: got.lost,
            },
            None => TouchLoaded::NotALayout,
        },
        Err(Refusal::Newer(family)) => TouchLoaded::Newer {
            launcher: family.name(),
        },
        Err(Refusal::NotALayout | Refusal::Empty) => TouchLoaded::NotALayout,
    }
}

#[tauri::command]
pub async fn load_touch_layout<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    from: TouchFrom,
    title: Option<String>,
) -> LauncherResult<TouchLoaded> {
    if matches!(from, TouchFrom::Clipboard) {
        return run_blocking(|| {
            let text = phone::pasted().ok_or_else(only_on_a_phone)?;
            Ok(match touch_layout::from_code(&text) {
                Ok(found) => TouchLoaded::Found {
                    found,
                    launcher: OURS,
                    lost: Vec::new(),
                },
                Err(true) => TouchLoaded::Newer { launcher: OURS },
                Err(false) => TouchLoaded::NotALayout,
            })
        })
        .await?;
    }
    let title = super::window_title(title, "Choose a button layout");
    let filter = crate::file_dialog::Filter {
        name: "JSON, ZIP",
        extensions: &["json", "zip", "txt"],
    };
    let limit = touch_import::MAX_BYTES as u64;
    let picked = match crate::file_dialog::pick_file(&app, title, filter, limit).await {
        Ok(picked) => picked,
        Err(crate::file_dialog::FileProblem::TooLarge) => return Ok(TouchLoaded::NotALayout),
        Err(problem) => return Err(problem.launcher_error()),
    };
    let Some(picked) = picked else {
        return Ok(TouchLoaded::Nothing);
    };
    let plan = plan(&app, &state, None)?;
    run_blocking(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        let read = std::fs::File::open(picked.path())
            .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes));
        if read.is_err() {
            return Err(crate::file_dialog::FileProblem::Unreadable.launcher_error());
        }
        Ok(loaded(&bytes, phone::screen(&plan)))
    })
    .await?
}

/// The layout a chat message carries, or none when its code is damaged.
#[tauri::command]
pub async fn read_touch_code(text: String) -> LauncherResult<Option<TouchFound>> {
    run_blocking(move || touch_layout::from_code(&text).ok()).await
}

/// Pictures of layouts as this phone's game screen places them (`GamePlugin
/// .touchPictures`); none where there is no phone, and the interface draws them itself.
#[tauri::command]
pub async fn touch_pictures<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    instance_id: Option<InstanceId>,
    layouts: Vec<Value>,
) -> LauncherResult<Option<Value>> {
    let plan = plan(&app, &state, instance_id)?;
    run_blocking(move || {
        let layouts: Vec<Value> = layouts
            .iter()
            .take(MAX_PICTURES)
            .map(|one| touch_layout::clean(one).unwrap_or(json!({"version": 2, "preset": 0})))
            .collect();
        phone::pictures(&plan, &layouts)
    })
    .await
}

/// Opens the game screen's editor of an installation's buttons over its last screenshot;
/// whether the player kept what they moved, once it is closed.
#[tauri::command]
pub async fn arrange_touch_layout<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    instance_id: InstanceId,
) -> LauncherResult<bool> {
    state.activity().ensure_instance_idle(instance_id)?;
    let plan = plan(&app, &state, Some(instance_id))?;
    let kept = run_blocking(move || {
        // An installation not started yet has no folder for the game.
        std::fs::create_dir_all(&plan.dir)
            .map_err(|_| LauncherError::internal("Couldn’t open the layout editor."))?;
        phone::edit(&plan)
    })
    .await??;
    Ok(kept)
}

fn only_on_a_phone() -> LauncherError {
    LauncherError::invalid_input("Touch controls are only on a phone.")
}

/// What the phone's side needs of an installation (`TouchPlan` in TouchEditor.kt).
struct Plan {
    dir: PathBuf,
    /// The launcher's own folder for the mods' pictures and the editor's background.
    scratch: PathBuf,
    language: String,
    mods: bool,
}

fn plan<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    id: Option<InstanceId>,
) -> LauncherResult<Plan> {
    let scratch = app
        .path()
        .app_cache_dir()
        .map_err(|_| LauncherError::internal("The data folder isn’t ready yet."))?
        .join("touch-editor");
    let language = state.settings().language.as_str().to_owned();
    let (dir, mods) = match id {
        Some(id) => {
            let (root, instance) = crate::mods::content::instance_of(state, id)?;
            (root.game_dir(id), instance.loader.is_some())
        }
        // No installation: only the phone's screen matters.
        None => (scratch.clone(), false),
    };
    Ok(Plan {
        dir,
        scratch,
        language,
        mods,
    })
}

/// The newest screenshot of the game, for the editor's background; never through a link
/// a mod put in the folder's place.
fn last_screenshot(game_dir: &Path) -> Option<PathBuf> {
    if !crate::sandbox::plain_way(game_dir, Path::new("screenshots/shot.png")) {
        return None;
    }
    let files = std::fs::read_dir(game_dir.join("screenshots")).ok()?;
    files
        .flatten()
        .take(10_000)
        .filter(|entry| {
            let name = entry.file_name();
            name.to_str().is_some_and(crate::gallery::valid_file_name)
        })
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            (meta.is_file() && meta.len() <= MAX_SCREENSHOT)
                .then_some(())
                .and(meta.modified().ok())
                .map(|at| (at, entry.path()))
        })
        .max()
        .map(|(_, path)| path)
}

/// The plan as the phone's side reads it.
fn told(plan: &Plan, editor: bool) -> Option<Value> {
    std::fs::create_dir_all(&plan.scratch).ok()?;
    let mods = if plan.mods {
        crate::mod_keys::buttons(
            &plan.dir.join("mods"),
            &plan.scratch,
            &crate::mod_keys::list(),
            &plan.language,
            &crate::download::cancel::CancelToken::default(),
        )
    } else {
        Vec::new()
    };
    let picture = editor.then(|| {
        last_screenshot(&plan.dir).or_else(|| {
            let file = plan.scratch.join("world.webp");
            crate::storage::plain::replace(&plan.scratch, "world.webp", PICTURE, false).ok()?;
            Some(file)
        })
    });
    let dir = if plan.dir.is_dir() {
        &plan.dir
    } else {
        &plan.scratch
    };
    Some(json!({
        "dir": dir,
        "scratch": plan.scratch,
        "words": crate::launch::phone::TouchWords::for_language(&plan.language),
        "mods": mods,
        "picture": picture.flatten(),
    }))
}

/// The phone's side; elsewhere there is none.
mod phone {
    #[cfg(target_os = "android")]
    use super::json;
    use super::{LauncherResult, PathBuf, Plan, Screen, Value, only_on_a_phone, told};

    #[cfg(target_os = "android")]
    fn ask(command: &str, plan: &Plan, layouts: &[Value], editor: bool) -> Option<Value> {
        let told = told(plan, editor)?.to_string();
        let layouts = Value::from(layouts.to_vec()).to_string();
        crate::launch::android::touch(command, json!({"plan": told, "layouts": layouts}))
    }

    #[cfg(not(target_os = "android"))]
    fn ask(_command: &str, plan: &Plan, _layouts: &[Value], editor: bool) -> Option<Value> {
        // Read all the same, so a computer's tests see what a phone is told.
        let _ = told(plan, editor);
        None
    }

    pub fn for_all() -> Option<PathBuf> {
        #[cfg(target_os = "android")]
        {
            let answer = crate::launch::android::touch("touchForAll", json!({}))?;
            let path = PathBuf::from(answer.get("path")?.as_str()?);
            path.is_absolute().then_some(path)
        }
        #[cfg(not(target_os = "android"))]
        None
    }

    pub fn pasted() -> Option<String> {
        #[cfg(target_os = "android")]
        {
            let answer = crate::launch::android::touch("touchPaste", json!({}))?;
            Some(answer.get("text")?.as_str()?.to_owned())
        }
        #[cfg(not(target_os = "android"))]
        None
    }

    /// The layout fit for the installation's mods (`TouchControls.received`).
    pub fn received(plan: &Plan, layout: &Value) -> Option<Value> {
        let answer = ask("touchReceived", plan, std::slice::from_ref(layout), false)?;
        crate::touch_layout::clean(answer.get("layout")?)
    }

    pub fn pictures(plan: &Plan, layouts: &[Value]) -> Option<Value> {
        ask("touchPictures", plan, layouts, false)
    }

    pub fn edit(plan: &Plan) -> LauncherResult<bool> {
        let answer = ask("touchEdit", plan, &[], true).ok_or_else(only_on_a_phone)?;
        Ok(answer.get("kept").and_then(Value::as_bool) == Some(true))
    }

    /// The phone's screen held across; a usual one when it does not answer.
    pub fn screen(plan: &Plan) -> Screen {
        ask("touchPictures", plan, &[], false)
            .and_then(|answer| {
                let number = |key: &str| answer.get(key).and_then(Value::as_f64);
                let cut = |n: usize| answer.get("cut")?.get(n)?.as_f64();
                Some(Screen {
                    width: number("width")?,
                    height: number("height")?,
                    left: cut(0)?,
                    top: cut(1)?,
                    right: cut(2)?,
                    bottom: cut(3)?,
                    density: number("density")?,
                })
            })
            .unwrap_or(Screen {
                width: 888.0,
                height: 400.0,
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                density: 2.75,
            })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const SCREEN: Screen = Screen {
        width: 888.0,
        height: 400.0,
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        density: 2.75,
    };

    #[test]
    fn a_picked_file_says_whose_layout_it_is() {
        let launcher = |bytes: &[u8]| match loaded(bytes, SCREEN) {
            TouchLoaded::Found { launcher, .. } => Some(launcher),
            _ => None,
        };
        let own = br#"{"version":2,"scheme":"pad","controls":{"jump":{"x":0.5,"y":0.5}}}"#;
        assert_eq!(launcher(own), Some(OURS));
        let code = touch_layout::code(&serde_json::from_slice(own).unwrap());
        assert_eq!(launcher(format!("Hi! {code}").as_bytes()), Some(OURS));
        let pojav = br#"{"version":8,"mControlDataList":[{"name":"Q","keycodes":[81,0,0,0],
            "dynamicX":"0.5 * ${screen_width}","dynamicY":"0.5 * ${screen_height}","width":50,"height":50}]}"#;
        assert_eq!(launcher(pojav), Some("PojavLauncher"));
        assert_eq!(
            loaded(br#"{"version":7,"controls":{}}"#, SCREEN),
            TouchLoaded::Newer { launcher: OURS }
        );
        assert_eq!(
            loaded(br#"{"editorVersion":99,"layers":[]}"#, SCREEN),
            TouchLoaded::Newer {
                launcher: "Zalith Launcher"
            }
        );
        for junk in [&b""[..], b"{}", b"[]", b"\xff\xfe", b"PK\x03\x04", b"text"] {
            assert_eq!(loaded(junk, SCREEN), TouchLoaded::NotALayout);
        }
    }

    #[test]
    fn the_editor_opens_over_the_newest_screenshot() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(last_screenshot(dir.path()), None);
        let shots = dir.path().join("screenshots");
        std::fs::create_dir_all(shots.join("folder.png")).unwrap();
        std::fs::write(shots.join("old.png"), "a").unwrap();
        std::fs::write(shots.join("new.png"), "b").unwrap();
        std::fs::write(shots.join("notes.txt"), "c").unwrap();
        let old = std::fs::File::options()
            .write(true)
            .open(shots.join("old.png"))
            .unwrap();
        old.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(last_screenshot(dir.path()), Some(shots.join("new.png")));
    }
}
