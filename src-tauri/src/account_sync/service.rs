//! Sync in the running launcher: turned on by the player, it runs a
//! round a few seconds after start, every few minutes, and when woken (a game
//! ended, a setting changed, the network came back).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::cloud::{Cloud, Provider};
use super::installs::{self, Item, Recipe};
use super::onedrive::OneDrive;
use super::round::{self, Local, Parts};
use super::saves::{self, Shelf, Stop};
use super::worlds::CloudProblem;
use super::{Client, Device, DeviceId, Http, Problem};
use crate::error::ErrorCode;
use crate::launcher_account::{AccountProblem, LauncherAccount};
use crate::state::AppState;
use crate::storage::paths::DataRoot;
use crate::storage::paths::InstanceId;

/// Told to the window whenever the view changes.
pub const STATE_EVENT: &str = "account-sync://state";
/// How often a round runs while nothing wakes it.
const EVERY: Duration = Duration::from_secs(5 * 60);
/// After a refusal to come back later, the longest wait.
const MOST_WAIT: Duration = Duration::from_secs(60 * 60);
const ON_FILE: &str = "on.json";
/// The catalog's kinds a recipe carries; data packs belong to a world.
const SYNCED_KINDS: [&str; 3] = ["mod", "resourcepack", "shader"];

/// What the settings screen shows: no names of other players, no IDs but the
/// account's own devices'.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncView {
    pub on: bool,
    /// This device's ID once sync was turned on, to mark it in the list.
    pub device: Option<String>,
    pub devices: Vec<Device>,
    /// When the last round finished well (Unix seconds).
    pub last: Option<i64>,
    /// Why the last round did not: `signed_out`, `forgotten`, `full`, `later`.
    pub problem: Option<String>,
    /// What goes between devices from here.
    pub parts: Parts,
    /// Installations here made from another device's recipe: installation
    /// ID to the device ID, for the "Came from" note.
    pub came: BTreeMap<String, String>,
    /// Why the worlds' last round stopped: `cloud_signed_out`, `cloud_full`,
    /// `later`.
    pub cloud_problem: Option<String>,
    /// The cloud the worlds go to, once connected on this device.
    pub cloud: Option<CloudView>,
}

/// Settings → Sync's "Where worlds are kept" card.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudView {
    /// `onedrive`.
    pub provider: String,
    /// What the launcher's folder there holds, once a round asked.
    pub used: Option<u64>,
    /// The account's worlds.
    pub worlds: usize,
}

/// Why connecting a cloud did not end connected, as the screen says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectProblem {
    /// The player pressed Cancel, or the browser waited too long.
    Cancelled,
    /// The player said no on Microsoft's page.
    Declined,
    /// This build has no Microsoft app, or the provider is not offered.
    Unavailable,
    Later,
}

impl ConnectProblem {
    pub fn code(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Declined => "declined",
            Self::Unavailable => "unavailable",
            Self::Later => "later",
        }
    }
}

/// A sign-in to a cloud that waits in the browser.
struct Connecting {
    /// Which attempt, so an older one never takes a newer one's place.
    id: u64,
    cancel: tokio::sync::watch::Sender<bool>,
    /// The page it opened, for "Open the browser again".
    url: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct OnFile {
    on: bool,
    /// Missing in files from before the choice: everything goes.
    #[serde(default)]
    parts: Parts,
    /// The launcher account that turned sync on here: another account's
    /// sign-in never runs a round with this device's state. Missing in files
    /// from before the binding: taken by the account signed in at the next
    /// round.
    #[serde(default)]
    account: Option<String>,
    /// The launcher account that connected the cloud for the worlds here:
    /// another account's sign-in forgets that cloud's sign-in, whether sync
    /// is on or off.
    #[serde(default)]
    cloud_account: Option<String>,
}

/// Whose state this device's sync holds, against who is signed in now.
#[derive(Debug, PartialEq, Eq)]
enum Bound {
    /// Off here, or nobody signed in: no round.
    Off,
    /// On for the account signed in now.
    Here,
    /// On from before the binding: the account signed in now takes it.
    Adopt,
    /// Sync here, on or off, or the cloud's sign-in belongs to another
    /// account: forgotten here, no round.
    Other,
}

fn bound(file: &OnFile, signed_in: Option<&str>) -> Bound {
    let Some(now) = signed_in else {
        return Bound::Off;
    };
    let owners = [file.account.as_deref(), file.cloud_account.as_deref()];
    if owners.into_iter().flatten().any(|owner| owner != now) {
        return Bound::Other;
    }
    match (file.on, file.account.is_some()) {
        (false, _) => Bound::Off,
        (true, false) => Bound::Adopt,
        (true, true) => Bound::Here,
    }
}

/// Whether a round that read `owner` before waiting may still run: sync is
/// still on here for that account, and it is still the one signed in.
fn still_bound(file: &OnFile, signed_in: Option<&str>, owner: &str) -> bool {
    signed_in == Some(owner) && matches!(bound(file, signed_in), Bound::Here | Bound::Adopt)
}

/// Forgets this device's sync state: off, no mirror, no world links or pins,
/// no recipe links, a new device ID. What the account keeps stays there.
fn forget_dir(dir: &Path, store: Option<&crate::backup::Store>) {
    let parts = on_file(dir).parts;
    let _ = write_on_file(
        dir,
        &OnFile {
            on: false,
            parts,
            account: None,
            cloud_account: None,
        },
    );
    let _ = std::fs::remove_file(dir.join(super::MIRROR_FILE));
    saves::forget(dir, store);
    installs::Links::forget(dir);
    let _ = DeviceId::renew(dir);
}

fn signed_in<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.state::<AppState>()
        .accounts_file()
        .launcher_account
        .map(|a| a.id)
}

fn dir_of(root: &DataRoot) -> PathBuf {
    root.path().join("sync")
}

fn on_file(dir: &Path) -> OnFile {
    crate::icons::read_small(&dir.join(ON_FILE), 1024)
        .and_then(|b| serde_json::from_slice::<OnFile>(&b).ok())
        .unwrap_or_default()
}

fn write_on_file(dir: &Path, file: &OnFile) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let bytes = serde_json::to_vec(file).unwrap_or_default();
    crate::storage::atomic::write_private(&dir.join(ON_FILE), &bytes)
}

fn set_on(dir: &Path, on: bool) -> std::io::Result<()> {
    let file = on_file(dir);
    write_on_file(dir, &OnFile { on, ..file })
}

/// The data folder as a round sees it.
struct Here<R: Runtime> {
    root: DataRoot,
    app: AppHandle<R>,
    parts: Parts,
}

impl<R: Runtime> Local for Here<R> {
    fn parts(&self) -> Parts {
        self.parts
    }

    fn launcher_values(&self) -> BTreeMap<String, serde_json::Value> {
        let settings = self.app.state::<AppState>().settings();
        let Ok(serde_json::Value::Object(all)) = serde_json::to_value(settings) else {
            return BTreeMap::new();
        };
        all.into_iter()
            .filter(|(name, _)| round::LAUNCHER_SETTINGS.contains(&name.as_str()))
            .collect()
    }

    fn take_launcher_values(&mut self, values: &BTreeMap<String, serde_json::Value>) -> usize {
        let state = self.app.state::<AppState>();
        values
            .iter()
            .filter(|(name, _)| round::LAUNCHER_SETTINGS.contains(&name.as_str()))
            .filter_map(|(name, value)| {
                // One setting at a time, through the same checks as the
                // settings screen: a value this launcher does not take is
                // left out, the others still go in.
                let patch = serde_json::from_value::<crate::state::dto::SettingsPatch>(
                    serde_json::json!({ name: value }),
                )
                .ok()?;
                state
                    .set_app_settings(crate::state::dto::MutationRequest {
                        request_id: uuid::Uuid::new_v4().to_string(),
                        payload: patch,
                    })
                    .ok()
            })
            .count()
    }

    fn game_values(&self) -> BTreeMap<String, String> {
        crate::game_settings::kept_values(&self.root)
    }

    fn take_game_values(&mut self, values: &BTreeMap<String, String>) -> usize {
        crate::game_settings::take_values(&self.root, values).unwrap_or(0)
    }

    fn recipes(&self) -> BTreeMap<String, Recipe> {
        let state = self.app.state::<AppState>();
        state
            .instance_ids()
            .into_iter()
            .filter_map(|id| {
                let instance = state.instance(id)?;
                let mut name = super::clean_name(&instance.display_name)?;
                if name.chars().count() > installs::MAX_NAME {
                    name = name.chars().take(installs::MAX_NAME).collect::<String>();
                    name = super::clean_name(&name)?;
                }
                let lock = crate::mods::content::load_lock(&self.root, id);
                let mut items: Vec<Item> = lock
                    .items
                    .iter()
                    .filter(|i| !i.dependency && SYNCED_KINDS.contains(&i.kind.as_str()))
                    .map(|i| Item {
                        project: i.project_id.clone(),
                        version: i.version_id.clone(),
                    })
                    .collect();
                items.sort();
                items.dedup_by(|a, b| a.project == b.project);
                items.truncate(installs::MAX_ITEMS);
                Some((
                    id.to_string(),
                    Recipe {
                        name,
                        version: instance.version_id,
                        loader: instance.loader,
                        items,
                    },
                ))
            })
            .collect()
    }

    fn make_install(&mut self, recipe: &Recipe) -> Option<String> {
        let state = self.app.state::<AppState>();
        let made = state
            .create_instance(crate::state::dto::MutationRequest {
                request_id: uuid::Uuid::new_v4().to_string(),
                payload: crate::state::dto::CreateInstancePayload {
                    display_name: recipe.name.clone(),
                    version_id: recipe.version.clone(),
                    loader: recipe.loader.clone(),
                    liteloader: false,
                },
            })
            .ok()?;
        let id = made.id.to_string();
        self.add_items(&id, &recipe.items);
        Some(id)
    }

    fn add_items(&mut self, local: &str, items: &[Item]) {
        let Ok(id) = local.parse::<crate::storage::paths::InstanceId>() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let app = self.app.clone();
        let items = items.to_vec();
        // One version after another, as the player adds them; one the
        // catalog does not have, or that does not fit, is left out.
        tauri::async_runtime::spawn(async move {
            for item in items {
                let _ = crate::commands::mods_install(
                    app.clone(),
                    crate::state::dto::MutationRequest {
                        request_id: uuid::Uuid::new_v4().to_string(),
                        payload: crate::commands::ModsInstallPayload {
                            instance_id: id,
                            version: item.version,
                            world: None,
                            replaces: None,
                            without_copy: false,
                        },
                    },
                )
                .await;
            }
        });
    }

    fn played_here(&self) -> (NaiveDate, u64) {
        let (day, seconds) = crate::parental::shared().played_here(None);
        (day, seconds / 60)
    }

    fn played_elsewhere(&mut self, day: NaiveDate, minutes: u64) {
        crate::parental::shared().played_elsewhere(day, minutes);
    }
}

/// The installations and the game of this device, for the worlds' round.
struct HereShelf<R: Runtime> {
    root: DataRoot,
    app: AppHandle<R>,
    /// Recipe keys to installation IDs here.
    keys: BTreeMap<String, String>,
}

impl<R: Runtime> Shelf for HereShelf<R> {
    fn installs(&self) -> BTreeMap<String, (InstanceId, PathBuf)> {
        let state = self.app.state::<AppState>();
        self.keys
            .iter()
            .filter_map(|(key, local)| {
                let id: InstanceId = local.parse().ok()?;
                state.instance(id)?;
                Some((key.clone(), (id, self.root.game_dir(id))))
            })
            .collect()
    }

    fn playing(&self) -> Option<InstanceId> {
        self.app
            .state::<AppState>()
            .current_run()
            .and_then(|run| run.instance_id)
    }

    fn back_up(&mut self, instance: InstanceId, folder: &str) -> bool {
        let app = self.app.clone();
        let folder = folder.to_owned();
        // A backup reads the whole world; this round's thread may wait for it.
        tokio::task::block_in_place(move || {
            crate::backup::create(
                &app.state::<AppState>(),
                instance,
                crate::backup::Scope::World { name: folder },
                crate::backup::Reason::BeforeSync,
            )
            .is_ok()
        })
    }

    fn hold(&self, instance: InstanceId) -> Option<Box<dyn Send>> {
        let permit = self
            .app
            .state::<AppState>()
            .activity()
            .try_acquire(
                crate::storage::models::OperationKind::Restore,
                Some(instance),
                uuid::Uuid::new_v4().to_string(),
            )
            .ok()?;
        Some(Box::new(permit))
    }
}

/// What a stopped worlds' round shows.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn cloud_code(problem: &CloudProblem) -> &'static str {
    match problem {
        CloudProblem::SignedOut => "cloud_signed_out",
        CloudProblem::Full => "cloud_full",
        CloudProblem::Later | CloudProblem::Junk => "later",
    }
}

fn woken() -> &'static tokio::sync::Notify {
    static WAKE: std::sync::OnceLock<tokio::sync::Notify> = std::sync::OnceLock::new();
    WAKE.get_or_init(tokio::sync::Notify::new)
}

/// A round soon, from anywhere: a game ended, a setting changed.
pub fn wake() {
    woken().notify_one();
}

/// How often cloud storage usage is re-queried when no world was uploaded.
const QUOTA_EVERY: Duration = Duration::from_secs(30 * 60);

pub struct AccountSync {
    client: Client,
    /// The player's OneDrive for the worlds, when connected here.
    onedrive: Arc<OneDrive>,
    /// Reused OneDrive blob client, initialized lazily once OneDrive is active.
    onedrive_cloud: Mutex<Option<Arc<Cloud>>>,
    /// Last `cloud.used()` result and timestamp so idle 5m ticks skip quota calls.
    last_quota: Mutex<Option<(std::time::Instant, Option<u64>)>>,
    app_version: String,
    view: Mutex<SyncView>,
    /// One round at a time, also against the commands.
    busy: tokio::sync::Mutex<()>,
    connecting: Mutex<Option<Connecting>>,
}

pub fn code(problem: &Problem) -> &'static str {
    match problem {
        Problem::SignedOut => "signed_out",
        Problem::Forgotten => "forgotten",
        Problem::Full(_) => "full",
        Problem::TooMany | Problem::Later => "later",
        Problem::Refused(_) => "refused",
    }
}

impl AccountSync {
    pub fn new(app_version: &str) -> crate::error::LauncherResult<Self> {
        let client_id = crate::auth::client_id::build_time_client_id()
            .ok()
            .flatten();
        Ok(Self {
            client: Client::new(Box::new(Http::new(app_version)?)),
            onedrive: Arc::new(OneDrive::new(
                crate::auth::http::AuthHttp::production(app_version)?,
                client_id,
                crate::auth::vault::system_store(),
            )),
            onedrive_cloud: Mutex::new(None),
            last_quota: Mutex::new(None),
            app_version: app_version.to_owned(),
            view: Mutex::new(SyncView::default()),
            busy: tokio::sync::Mutex::new(()),
            connecting: Mutex::new(None),
        })
    }

    /// A sync whose OneDrive sign-in is kept in `store`.
    #[cfg(test)]
    fn with_store(store: Arc<dyn crate::auth::vault::SecretStore>) -> Self {
        let mut sync = Self::new("test").unwrap();
        sync.onedrive = Arc::new(OneDrive::new(
            crate::auth::http::AuthHttp::production("test").unwrap(),
            None,
            store,
        ));
        sync
    }

    fn onedrive_cloud(&self) -> Result<Arc<Cloud>, Problem> {
        let mut slot = self
            .onedrive_cloud
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(cloud) = slot.as_ref() {
            return Ok(Arc::clone(cloud));
        }
        let web = super::cloud::Http::new(Provider::OneDrive, &self.app_version)
            .map_err(|_| Problem::Later)?;
        let cloud = Arc::new(Cloud::new(
            Provider::OneDrive,
            Box::new(web),
            Box::new(Arc::clone(&self.onedrive)),
        ));
        *slot = Some(Arc::clone(&cloud));
        Ok(cloud)
    }

    pub fn view(&self) -> SyncView {
        self.view.lock().map(|v| v.clone()).unwrap_or_default()
    }

    /// A round soon: a game ended, a setting changed, the network is back.
    pub fn wake(&self) {
        wake();
    }

    fn set_view<R: Runtime>(&self, app: &AppHandle<R>, change: impl FnOnce(&mut SyncView)) {
        let view = {
            let Ok(mut view) = self.view.lock() else {
                return;
            };
            change(&mut view);
            view.clone()
        };
        let _ = app.emit(STATE_EVENT, view);
    }

    async fn token<R: Runtime>(&self, app: &AppHandle<R>) -> Result<String, Problem> {
        let account = Arc::clone(&app.state::<Arc<LauncherAccount>>());
        match account.access_token(&app.state::<AppState>()).await {
            Ok(token) => Ok(token.expose().to_owned()),
            Err(AccountProblem::Network | AccountProblem::Server | AccountProblem::TooMany) => {
                Err(Problem::Later)
            }
            Err(_) => Err(Problem::SignedOut),
        }
    }

    /// Turns sync on here: registers this device, then runs a round.
    pub async fn turn_on<R: Runtime>(&self, app: &AppHandle<R>) -> Result<SyncView, Problem> {
        let root = app.state::<AppState>().data_root().ok_or(Problem::Later)?;
        let dir = dir_of(&root);
        // The account whose token registers this device is the one sync
        // here belongs to.
        let owner = signed_in(app).ok_or(Problem::SignedOut)?;
        let token = self.token(app).await?;
        // Another account's state here, left on or off, is never taken over.
        self.check_account(app).await;
        let _one = self.busy.lock().await;
        let me = DeviceId::load_or_make(&dir).map_err(|_| Problem::Later)?;
        let phone = crate::smooth::PHONE;
        self.client
            .register(&token, &me, &crate::transfer::app::device_name(), phone)
            .await?;
        // Another account signed in meanwhile: its sign-in forgets what was
        // here, and nothing is bound to it with this token's device.
        if signed_in(app).as_deref() != Some(owner.as_str()) {
            return Err(Problem::SignedOut);
        }
        write_on_file(
            &dir,
            &OnFile {
                on: true,
                account: Some(owner),
                ..on_file(&dir)
            },
        )
        .map_err(|_| Problem::Later)?;
        let devices = self.client.devices(&token).await.unwrap_or_default();
        self.set_view(app, |v| {
            v.on = true;
            v.device = Some(me.as_str().to_owned());
            v.devices = devices;
            v.problem = None;
            v.parts = on_file(&dir).parts;
        });
        drop(_one);
        self.wake();
        Ok(self.view())
    }

    /// Chooses what goes between devices from here, and runs a round.
    pub fn set_parts<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        parts: Parts,
    ) -> Result<SyncView, Problem> {
        let root = app.state::<AppState>().data_root().ok_or(Problem::Later)?;
        let dir = dir_of(&root);
        let file = on_file(&dir);
        write_on_file(&dir, &OnFile { parts, ..file }).map_err(|_| Problem::Later)?;
        self.set_view(app, |v| v.parts = parts);
        self.wake();
        Ok(self.view())
    }

    /// Turns sync off here; what the account keeps stays for its other devices.
    pub fn turn_off<R: Runtime>(&self, app: &AppHandle<R>) -> Result<SyncView, Problem> {
        let root = app.state::<AppState>().data_root().ok_or(Problem::Later)?;
        set_on(&dir_of(&root), false).map_err(|_| Problem::Later)?;
        // The other devices' minutes heard today still count.
        self.set_view(app, |v| *v = SyncView::default());
        Ok(self.view())
    }

    /// Forgets another device of the account.
    pub async fn forget<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        device: &str,
    ) -> Result<SyncView, Problem> {
        let token = self.token(app).await?;
        let _one = self.busy.lock().await;
        self.client.forget(&token, device).await?;
        let devices = self.client.devices(&token).await?;
        self.set_view(app, |v| v.devices = devices);
        Ok(self.view())
    }

    /// Erases everything the service keeps for the account, and turns sync
    /// off here. The player's own cloud is not touched.
    pub async fn erase<R: Runtime>(&self, app: &AppHandle<R>) -> Result<SyncView, Problem> {
        let token = self.token(app).await?;
        let _one = self.busy.lock().await;
        self.client.erase(&token).await?;
        if let Some(root) = app.state::<AppState>().data_root() {
            let dir = dir_of(&root);
            let _ = std::fs::remove_file(dir.join(super::MIRROR_FILE));
            let _ = DeviceId::renew(&dir);
            // Off before the next round may start: it must not send this
            // device's state back to the account just erased.
            set_on(&dir, false).map_err(|_| Problem::Later)?;
        }
        drop(_one);
        self.turn_off(app)
    }

    /// Forgets this device's sync and its cloud sign-in: the launcher account
    /// signed out, or another one is signed in now. What the account and the
    /// cloud keep stays there.
    pub async fn forget_here<R: Runtime>(&self, app: &AppHandle<R>) {
        self.cancel_cloud();
        let _one = self.busy.lock().await;
        if let Some(root) = app.state::<AppState>().data_root() {
            let store = crate::backup::Store::new(root.path());
            forget_dir(&dir_of(&root), Some(&store));
        }
        let _ = self.onedrive.disconnect();
        crate::parental::shared().played_elsewhere(chrono::Local::now().date_naive(), 0);
        self.set_view(app, |v| *v = SyncView::default());
    }

    /// Forgets this device's sync and cloud sign-in when they belong to
    /// another launcher account than the one signed in now (a sign-in over
    /// another account, sync on or off).
    pub async fn check_account<R: Runtime>(&self, app: &AppHandle<R>) {
        let Some(root) = app.state::<AppState>().data_root() else {
            return;
        };
        if bound(&on_file(&dir_of(&root)), signed_in(app).as_deref()) == Bound::Other {
            self.forget_here(app).await;
        }
    }

    /// The card's value now: the account's worlds as this device last heard.
    fn cloud_view(&self, dir: &Path, used: Option<u64>) -> Option<CloudView> {
        self.onedrive.connected().then(|| CloudView {
            provider: "onedrive".to_owned(),
            used,
            worlds: saves::in_mirror(&super::Mirror::load(dir)).len(),
        })
    }

    /// Connects the player's cloud for the worlds in the browser `open`
    /// shows; waits until they sign in there, cancel, or the wait ends.
    pub async fn connect_cloud<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        provider: &str,
        open: &(dyn Fn(&str) -> crate::error::LauncherResult<()> + Send + Sync),
    ) -> Result<SyncView, ConnectProblem> {
        if provider != "onedrive" {
            return Err(ConnectProblem::Unavailable);
        }
        let root = app
            .state::<AppState>()
            .data_root()
            .ok_or(ConnectProblem::Later)?;
        let owner = signed_in(app).ok_or(ConnectProblem::Later)?;
        self.check_account(app).await;
        static ATTEMPTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = ATTEMPTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (cancel, wait) = tokio::sync::watch::channel(false);
        let attempt = Connecting {
            id,
            cancel,
            url: None,
        };
        if let Some(old) = lock(&self.connecting).replace(attempt) {
            let _ = old.cancel.send(true);
        }
        let opened = |url: &str| {
            if let Some(c) = lock(&self.connecting).as_mut().filter(|c| c.id == id) {
                c.url = Some(url.to_owned());
            }
            open(url)
        };
        let result = self.onedrive.connect(&opened, wait).await;
        // Cancel, or a newer attempt, takes this one away first.
        let cancelled = {
            let mut connecting = lock(&self.connecting);
            let mine = connecting.as_ref().is_some_and(|c| c.id == id);
            if mine {
                connecting.take();
            }
            !mine
        };
        if let Err(error) = result {
            return Err(match error.code {
                _ if cancelled => ConnectProblem::Cancelled,
                ErrorCode::AuthCancelled => ConnectProblem::Declined,
                ErrorCode::AuthTimeout => ConnectProblem::Cancelled,
                ErrorCode::AuthNotConfigured => ConnectProblem::Unavailable,
                _ => ConnectProblem::Later,
            });
        }
        // Cancelled while the sign-in finished, or another account signed in
        // meanwhile: the new sign-in is not kept.
        let dir = dir_of(&root);
        let kept = !cancelled
            && signed_in(app).as_deref() == Some(owner.as_str())
            && write_on_file(
                &dir,
                &OnFile {
                    cloud_account: Some(owner),
                    ..on_file(&dir)
                },
            )
            .is_ok();
        if !kept {
            let _ = self.onedrive.disconnect();
            return Err(if cancelled {
                ConnectProblem::Cancelled
            } else {
                ConnectProblem::Later
            });
        }
        let card = self.cloud_view(&dir, None);
        self.set_view(app, |v| {
            v.cloud = card;
            v.cloud_problem = None;
        });
        self.wake();
        Ok(self.view())
    }

    /// Opens the waiting sign-in's page again; false when none waits.
    pub fn reopen_cloud(
        &self,
        open: &(dyn Fn(&str) -> crate::error::LauncherResult<()> + Send + Sync),
    ) -> bool {
        let url = lock(&self.connecting).as_ref().and_then(|c| c.url.clone());
        url.is_some_and(|url| open(&url).is_ok())
    }

    /// Stops the waiting sign-in.
    pub fn cancel_cloud(&self) {
        if let Some(c) = lock(&self.connecting).take() {
            let _ = c.cancel.send(true);
        }
    }

    /// Forgets the cloud's sign-in here; the worlds in it stay there.
    pub async fn disconnect_cloud<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<SyncView, ConnectProblem> {
        let _one = self.busy.lock().await;
        self.onedrive
            .disconnect()
            .map_err(|_| ConnectProblem::Later)?;
        if let Some(root) = app.state::<AppState>().data_root() {
            let dir = dir_of(&root);
            let _ = write_on_file(
                &dir,
                &OnFile {
                    cloud_account: None,
                    ..on_file(&dir)
                },
            );
        }
        self.set_view(app, |v| {
            v.cloud = None;
            v.cloud_problem = None;
        });
        Ok(self.view())
    }

    /// One round, when sync is on here.
    async fn tick<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), Problem> {
        let Some(root) = app.state::<AppState>().data_root() else {
            return Ok(());
        };
        let dir = dir_of(&root);
        let Some(owner) = signed_in(app) else {
            return Ok(());
        };
        match bound(&on_file(&dir), Some(&owner)) {
            Bound::Off => return Ok(()),
            Bound::Other => {
                self.forget_here(app).await;
                return Ok(());
            }
            Bound::Adopt | Bound::Here => {}
        }
        let token = self.token(app).await?;
        let _one = self.busy.lock().await;
        // While this round waited, sync may have been erased, turned off or
        // forgotten here, or another account signed in: then it does not run.
        let file = on_file(&dir);
        if !still_bound(&file, signed_in(app).as_deref(), &owner) {
            return Ok(());
        }
        if file.account.is_none() {
            write_on_file(
                &dir,
                &OnFile {
                    account: Some(owner),
                    ..file
                },
            )
            .map_err(|_| Problem::Later)?;
        }
        let me = DeviceId::load_or_make(&dir).map_err(|_| Problem::Later)?;
        if self.view().device.as_deref() != Some(me.as_str()) {
            // First round of this run: say the device is still here.
            let phone = crate::smooth::PHONE;
            self.client
                .register(&token, &me, &crate::transfer::app::device_name(), phone)
                .await?;
            let devices = self.client.devices(&token).await?;
            self.set_view(app, |v| {
                v.on = true;
                v.device = Some(me.as_str().to_owned());
                v.devices = devices;
                v.parts = on_file(&dir).parts;
            });
        }
        let parts = on_file(&dir).parts;
        let mut here = Here {
            root,
            app: app.clone(),
            parts,
        };
        round::round(&self.client, &token, &me, &dir, &mut here).await?;
        if parts.worlds && parts.installs && self.onedrive.connected() {
            let cloud = self.onedrive_cloud()?;
            let store = crate::backup::Store::new(here.root.path());
            let mut shelf = HereShelf {
                root: here.root.clone(),
                app: app.clone(),
                keys: installs::Links::load(&dir).keys,
            };
            let worlds = saves::round(
                &self.client,
                &token,
                &me,
                &dir,
                "onedrive",
                &store,
                cloud.as_ref(),
                &mut shelf,
            )
            .await;
            match worlds {
                Ok(report) => {
                    let cached_used = {
                        let slot = self.last_quota.lock().unwrap_or_else(|e| e.into_inner());
                        slot.as_ref()
                            .filter(|(at, _)| report.sent == 0 && at.elapsed() < QUOTA_EVERY)
                            .map(|(_, used)| *used)
                    };
                    let used = match cached_used {
                        Some(used) => used,
                        None => {
                            let fresh = cloud.used().await.ok().flatten();
                            *self.last_quota.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some((std::time::Instant::now(), fresh));
                            fresh
                        }
                    };
                    let card = self.cloud_view(&dir, used);
                    self.set_view(app, |v| {
                        v.cloud_problem = None;
                        v.cloud = card;
                    });
                }
                Err(Stop::Sync(problem)) => return Err(problem),
                Err(Stop::Cloud(problem)) => {
                    let code = cloud_code(&problem);
                    self.set_view(app, |v| v.cloud_problem = Some(code.to_owned()));
                }
            }
        }
        let now = chrono::Utc::now().timestamp();
        let came = installs::Links::load(&dir).from;
        self.set_view(app, |v| {
            v.last = Some(now);
            v.problem = None;
            v.came = came;
        });
        Ok(())
    }

    /// Runs rounds for as long as the launcher runs.
    pub async fn run<R: Runtime>(self: Arc<Self>, app: AppHandle<R>) {
        let mut wait = EVERY;
        loop {
            match self.tick(&app).await {
                Ok(()) => wait = EVERY,
                Err(problem) => {
                    if problem == Problem::Forgotten
                        && let Some(root) = app.state::<AppState>().data_root()
                    {
                        // Forgotten on another device: off here, with a new
                        // ID for the next time the player turns it on.
                        let dir = dir_of(&root);
                        let _ = set_on(&dir, false);
                        let _ = DeviceId::renew(&dir);
                    }
                    let on = problem != Problem::Forgotten;
                    self.set_view(&app, |v| {
                        v.problem = Some(code(&problem).to_owned());
                        v.on = v.on && on;
                    });
                    wait = if matches!(problem, Problem::TooMany | Problem::Later) {
                        (wait * 2).min(MOST_WAIT)
                    } else {
                        EVERY
                    };
                }
            }
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = woken().notified() => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(on: bool, account: Option<&str>) -> OnFile {
        OnFile {
            on,
            parts: Parts::default(),
            account: account.map(str::to_owned),
            cloud_account: None,
        }
    }

    #[test]
    fn a_round_runs_only_for_the_account_that_turned_sync_on() {
        assert_eq!(bound(&file(true, Some("a")), Some("a")), Bound::Here);
        assert_eq!(bound(&file(true, Some("a")), Some("b")), Bound::Other);
        assert_eq!(bound(&file(true, Some("a")), None), Bound::Off);
        assert_eq!(bound(&file(false, Some("a")), Some("a")), Bound::Off);
        assert_eq!(bound(&file(false, None), Some("b")), Bound::Off);
        // Turned off, it still belongs to its account: another one's sign-in
        // or turn-on starts from nothing.
        assert_eq!(bound(&file(false, Some("a")), Some("b")), Bound::Other);
        // Files from before the binding go to whoever is signed in at the next
        // round; a sign-out forgets them from now on.
        assert_eq!(bound(&file(true, None), Some("b")), Bound::Adopt);
        assert_eq!(bound(&file(true, None), None), Bound::Off);
    }

    /// A device with sync and OneDrive of account `a`, and `who` signed in.
    fn device_of_a(
        who: Option<&str>,
    ) -> (
        tempfile::TempDir,
        tauri::App<tauri::test::MockRuntime>,
        Arc<crate::auth::vault::MemoryStore>,
    ) {
        let root = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            DataRoot::new(root.path().to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let who = who.map(str::to_owned);
        state
            .update_accounts_file(Box::new(move |file| {
                file.launcher_account =
                    who.map(|id| crate::storage::models::LauncherAccountRecord {
                        id,
                        nick: "Steve".to_owned(),
                        email_verified: true,
                    });
            }))
            .unwrap();
        let dir = root.path().join("sync");
        write_on_file(
            &dir,
            &OnFile {
                on: false,
                account: Some("a".to_owned()),
                cloud_account: Some("a".to_owned()),
                ..OnFile::default()
            },
        )
        .unwrap();
        super::super::Mirror {
            rev: 3,
            ..Default::default()
        }
        .save(&dir)
        .unwrap();
        let vault = Arc::new(crate::auth::vault::MemoryStore::default());
        crate::auth::vault::SecretStore::put(
            vault.as_ref(),
            super::super::onedrive::VAULT_KEY,
            &crate::secrets::SecretString::new("refresh-of-a"),
        )
        .unwrap();
        let app = tauri::test::mock_app();
        app.manage(state);
        app.manage(Arc::new(AccountSync::with_store(vault.clone())));
        (root, app, vault)
    }

    fn forgotten(root: &Path, vault: &crate::auth::vault::MemoryStore) -> bool {
        let dir = root.join("sync");
        let file = on_file(&dir);
        let token = crate::auth::vault::SecretStore::get(vault, super::super::onedrive::VAULT_KEY);
        file.account.is_none()
            && file.cloud_account.is_none()
            && !dir.join(super::super::MIRROR_FILE).exists()
            && matches!(token, Ok(None))
    }

    #[tokio::test]
    async fn an_account_that_left_takes_its_sync_and_cloud_sign_in_along() {
        // Deleted on the server: the account file no longer names it.
        let (root, app, vault) = device_of_a(None);
        crate::launcher_account::account_left(app.handle()).await;
        assert!(forgotten(root.path(), &vault));
        let sync = Arc::clone(&app.state::<Arc<AccountSync>>());
        assert_eq!(sync.view(), SyncView::default());
    }

    #[tokio::test]
    async fn another_account_s_sign_in_forgets_sync_left_off() {
        let (root, app, vault) = device_of_a(Some("a"));
        let sync = Arc::clone(&app.state::<Arc<AccountSync>>());
        sync.check_account(app.handle()).await;
        assert!(!forgotten(root.path(), &vault), "its own account keeps it");

        let (root, app, vault) = device_of_a(Some("b"));
        let sync = Arc::clone(&app.state::<Arc<AccountSync>>());
        sync.check_account(app.handle()).await;
        assert!(forgotten(root.path(), &vault));
    }

    #[test]
    fn a_round_that_waited_runs_only_if_nothing_changed_meanwhile() {
        assert!(still_bound(&file(true, Some("a")), Some("a"), "a"));
        // From before the binding: it is taken under the lock.
        assert!(still_bound(&file(true, None), Some("a"), "a"));
        // Erased or turned off meanwhile.
        assert!(!still_bound(&file(false, Some("a")), Some("a"), "a"));
        // Forgotten at a sign-out: off, nobody's, and nobody signed in.
        assert!(!still_bound(&file(false, None), None, "a"));
        assert!(!still_bound(&file(true, None), None, "a"));
        // Another account signed in, or took the state over.
        assert!(!still_bound(&file(true, Some("a")), Some("b"), "a"));
        assert!(!still_bound(&file(true, Some("b")), Some("b"), "a"));
        assert!(!still_bound(&file(true, None), Some("b"), "a"));
    }

    #[test]
    fn the_cloud_sign_in_belongs_to_the_account_that_connected_it() {
        let cloud = |on, account: Option<&str>, owner: &str| OnFile {
            cloud_account: Some(owner.to_owned()),
            ..file(on, account)
        };
        assert_eq!(bound(&cloud(false, None, "a"), Some("a")), Bound::Off);
        assert_eq!(bound(&cloud(true, Some("a"), "a"), Some("a")), Bound::Here);
        // Sync never turned on, or on for this account: another account's
        // cloud is still forgotten.
        assert_eq!(bound(&cloud(false, None, "a"), Some("b")), Bound::Other);
        assert_eq!(bound(&cloud(true, Some("b"), "a"), Some("b")), Bound::Other);
        assert_eq!(bound(&cloud(true, None, "a"), Some("b")), Bound::Other);
        assert_eq!(bound(&cloud(true, Some("a"), "a"), None), Bound::Off);
    }

    #[test]
    fn forgetting_leaves_nothing_for_the_next_account() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("sync");
        let parts = Parts {
            settings: false,
            installs: true,
            worlds: true,
        };
        write_on_file(
            &dir,
            &OnFile {
                on: true,
                parts,
                account: Some("a".to_owned()),
                cloud_account: Some("a".to_owned()),
            },
        )
        .unwrap();
        let before = DeviceId::load_or_make(&dir).unwrap();
        super::super::Mirror {
            rev: 7,
            ..Default::default()
        }
        .save(&dir)
        .unwrap();
        let key = "0123456789abcdef0123456789abcdef";
        let mut kept = saves::Kept::default();
        kept.pending.insert(key.to_owned(), None);
        kept.save(&dir).unwrap();
        let mut links = installs::Links::default();
        links.keys.insert("recipe".to_owned(), "inst".to_owned());
        links.save(&dir).unwrap();
        let store = crate::backup::Store::new(root.path());
        let pins = root.path().join("backups").join("pinned");
        std::fs::create_dir_all(&pins).unwrap();
        std::fs::write(pins.join(format!("sync-{key}.json")), b"{}").unwrap();

        forget_dir(&dir, Some(&store));

        let after = on_file(&dir);
        assert!(!after.on);
        assert_eq!(after.account, None);
        assert_eq!(after.cloud_account, None);
        assert_eq!(after.parts, parts, "the player's choice stays");
        assert_eq!(bound(&after, Some("b")), Bound::Off);
        assert_eq!(super::super::Mirror::load(&dir).rev, 0);
        assert!(saves::Kept::load(&dir).pending.is_empty());
        assert!(installs::Links::load(&dir).keys.is_empty());
        assert!(!pins.join(format!("sync-{key}.json")).exists());
        let renewed = DeviceId::load_or_make(&dir).unwrap();
        assert_ne!(renewed.as_str(), before.as_str());
    }
}
