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
use super::round::{self, Local, Parts};
use super::saves::{self, Shelf, Stop};
use super::sign_in::{self, CloudSignIn};
use super::worlds::Blobs as _;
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
/// Before the round in which a device the account forgot registers again.
const AGAIN: Duration = Duration::from_secs(5);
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
    /// Where a move of the worlds between clouds stands while it runs, so
    /// its window can come back.
    pub moving: Option<MoveStep>,
    /// The world going to or coming from the cloud now, for Downloads.
    pub transfer: Option<CloudTransfer>,
}

/// The world a round sends or takes now: its bytes after whole files, of
/// `total`, and the cloud's streamed bytes then.
#[derive(Clone)]
struct Going {
    up: bool,
    name: String,
    done: u64,
    total: u64,
    mark: u64,
}

/// A world on its way to or from the cloud, as Downloads shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTransfer {
    /// `up` to the cloud, `down` from it, or `move` between two.
    pub way: &'static str,
    /// `onedrive` or `google`: where it goes, or where it comes from.
    pub cloud: String,
    /// The world's folder.
    pub name: String,
    pub bytes: u64,
    /// The world's bytes, or every world's for a move.
    pub total: u64,
}

/// Settings → Sync's "Where worlds are kept" card.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudView {
    /// `onedrive` or `google`.
    pub provider: String,
    /// What the launcher's folder there holds, once a round asked.
    pub used: Option<u64>,
    /// The account's worlds.
    pub worlds: usize,
    /// Each of the account's worlds, for "Worlds in the cloud".
    pub list: Vec<CloudWorld>,
}

/// One of the account's worlds in "Worlds in the cloud".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudWorld {
    /// The world's key, for "Download".
    pub key: String,
    /// Its folder, which the game shows as its name until the player renames it.
    pub name: String,
    /// The installation's name here, or its recipe's.
    pub install: String,
    pub bytes: u64,
    /// The name of the device that sent this version, when it is the account's.
    pub device: Option<String>,
    /// On this device already, or kept here by the player.
    pub here: bool,
}

/// Where one world here stands with the cloud, for its line on the
/// installation's page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSync {
    /// `cloud`, `sending`, `waiting`, `hereOnly`, `copy` or `openElsewhere`.
    pub state: &'static str,
    /// The device a copy came from or the device holding the world open.
    pub device: Option<String>,
}

/// How a move of the worlds to the cloud connected here goes, for its window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "stage")]
pub enum MoveStep {
    /// The old cloud's sign-in waits in the browser.
    SignIn,
    /// `done` worlds went; `name` goes now; `bytes` of the worlds' `total`
    /// moved.
    Moving {
        done: usize,
        count: usize,
        name: String,
        bytes: u64,
        total: u64,
    },
}

/// Told to the window while the worlds move between clouds.
pub const MOVE_EVENT: &str = "account-sync://move";

/// Told to Downloads as worlds go to and come from the cloud; `null` once
/// none does.
pub const TRANSFER_EVENT: &str = "account-sync://transfer";

/// How often at most a move tells the window its bytes.
const MOVE_TELL_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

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
        // One version after another in the content queue, as the player adds
        // them; one the catalog does not have, or that does not fit, is left out.
        for item in items {
            let _ = crate::commands::content_queue::enqueue_work(
                &self.app,
                id,
                &item.project,
                crate::mods::queue::ContentWork::Mods {
                    version: item.version.clone(),
                    world: None,
                    replaces: None,
                    without_copy: false,
                },
            );
        }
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
/// The installations here whose recipe the account carries, by recipe key:
/// one first made here goes by its own ID, one made from another device's
/// recipe by that recipe's key.
fn carried_installs(dir: &Path, here: &[InstanceId]) -> BTreeMap<String, String> {
    let links = installs::Links::load(dir);
    let account = installs::in_mirror(&super::Mirror::load(dir));
    here.iter()
        .map(|id| {
            let local = id.to_string();
            (links.key_of(&local), local)
        })
        .filter(|(key, _)| account.contains_key(key))
        .collect()
}

struct HereShelf<R: Runtime> {
    root: DataRoot,
    app: AppHandle<R>,
    /// Recipe keys to installation IDs here.
    keys: BTreeMap<String, String>,
}

/// The launcher account's access token for the sync service, as it is now.
async fn account_token<R: Runtime>(app: &AppHandle<R>) -> Result<String, Problem> {
    let account = Arc::clone(&app.state::<Arc<LauncherAccount>>());
    match account.access_token(&app.state::<AppState>()).await {
        Ok(token) => Ok(token.expose().to_owned()),
        Err(AccountProblem::Network | AccountProblem::Server | AccountProblem::TooMany) => {
            Err(Problem::Later)
        }
        Err(_) => Err(Problem::SignedOut),
    }
}

impl<R: Runtime> Shelf for HereShelf<R> {
    fn token(&self) -> super::cloud::Boxed<'_, Result<String, Problem>> {
        Box::pin(account_token(&self.app))
    }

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
        CloudProblem::Later | CloudProblem::Junk | CloudProblem::Missing => "later",
    }
}

/// The cloud the account's worlds are in, when it has any: a cloud named but
/// empty may be left for another one.
fn account_cloud(mirror: &super::Mirror) -> Option<Provider> {
    if saves::in_mirror(mirror).is_empty() {
        return None;
    }
    let named = mirror.get(super::Kind::Cloud, saves::CLOUD_KEY)?;
    Provider::from_name(named.get("provider")?.as_str()?)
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
    onedrive: Arc<CloudSignIn>,
    /// The player's Google Drive for the worlds, when connected here. One
    /// cloud at a time: connecting one forgets the other's sign-in.
    google: Arc<CloudSignIn>,
    /// Reused blob client of the cloud connected here, made once it is used.
    cloud: Mutex<Option<Arc<Cloud>>>,
    /// Last `cloud.used()` result and timestamp so idle 5m ticks skip quota calls.
    last_quota: Mutex<Option<(std::time::Instant, Option<u64>)>>,
    app_version: String,
    view: Mutex<SyncView>,
    /// One round at a time, also against the commands.
    busy: tokio::sync::Mutex<()>,
    connecting: Mutex<Option<Connecting>>,
    /// The launcher account the cloud sign-ins work for, once asked.
    claimed: Mutex<Option<Option<String>>>,
    /// What the log said of the last round, so an unchanged one is not said again.
    said: Mutex<String>,
    /// The worlds' round runs now: a world that waits to go is going.
    worlds_running: std::sync::atomic::AtomicBool,
    /// Worlds currently open on another device: world key to device name.
    open_elsewhere: Mutex<BTreeMap<String, String>>,
}

pub fn code(problem: &Problem) -> &'static str {
    match problem {
        Problem::SignedOut => "signed_out",
        Problem::Forgotten => "forgotten",
        Problem::Full(_) => "full",
        Problem::TooMany | Problem::Stale(_) | Problem::Unknown | Problem::Later => "later",
        Problem::Refused(_) => "refused",
    }
}

impl AccountSync {
    pub fn new(app_version: &str) -> crate::error::LauncherResult<Self> {
        let microsoft = crate::auth::client_id::build_time_client_id()
            .ok()
            .flatten();
        Ok(Self {
            client: Client::new(Box::new(Http::new(app_version)?)),
            onedrive: Arc::new(CloudSignIn::new(
                Provider::OneDrive,
                crate::auth::http::AuthHttp::production(app_version)?,
                microsoft.as_ref().map(sign_in::App::onedrive),
                crate::auth::vault::system_store(),
            )),
            google: Arc::new(CloudSignIn::new(
                Provider::Google,
                crate::auth::http::AuthHttp::production(app_version)?,
                sign_in::google_app(),
                crate::auth::vault::system_store(),
            )),
            cloud: Mutex::new(None),
            last_quota: Mutex::new(None),
            said: Mutex::new(String::new()),
            worlds_running: std::sync::atomic::AtomicBool::new(false),
            open_elsewhere: Mutex::new(BTreeMap::new()),
            app_version: app_version.to_owned(),
            view: Mutex::new(SyncView::default()),
            busy: tokio::sync::Mutex::new(()),
            connecting: Mutex::new(None),
            claimed: Mutex::new(None),
        })
    }

    /// A sync whose cloud sign-ins are kept in `store`.
    #[cfg(test)]
    fn with_store(store: Arc<dyn crate::auth::vault::SecretStore>) -> Self {
        let mut sync = Self::new("test").unwrap();
        for (provider, slot) in [
            (Provider::OneDrive, &mut sync.onedrive),
            (Provider::Google, &mut sync.google),
        ] {
            *slot = Arc::new(CloudSignIn::new(
                provider,
                crate::auth::http::AuthHttp::production("test").unwrap(),
                None,
                Arc::clone(&store),
            ));
        }
        sync
    }

    fn sign_in(&self, provider: Provider) -> &Arc<CloudSignIn> {
        match provider {
            Provider::OneDrive => &self.onedrive,
            Provider::Google => &self.google,
        }
    }

    /// Points the cloud sign-ins at the launcher account they belong to here:
    /// the one that connected the cloud, else the one signed in now.
    fn claim<R: Runtime>(&self, app: &AppHandle<R>) {
        let Some(root) = app.state::<AppState>().data_root() else {
            return;
        };
        let connected_by = on_file(&dir_of(&root)).cloud_account;
        let owner = connected_by.clone().or_else(|| signed_in(app));
        {
            let mut claimed = lock(&self.claimed);
            if claimed.as_ref() == Some(&owner) {
                return;
            }
            *claimed = Some(owner.clone());
        }
        *self.cloud.lock().unwrap_or_else(|e| e.into_inner()) = None;
        for cloud in [&self.onedrive, &self.google] {
            cloud.belong_to(owner.as_deref());
            if connected_by.is_some() {
                cloud.adopt_old();
            }
        }
    }

    /// The cloud whose sign-in this device keeps.
    fn connected<R: Runtime>(&self, app: &AppHandle<R>) -> Option<&Arc<CloudSignIn>> {
        self.claim(app);
        [&self.onedrive, &self.google]
            .into_iter()
            .find(|c| c.connected())
    }

    /// Forgets every cloud's sign-in here.
    fn disconnect_all(&self) -> crate::error::LauncherResult<()> {
        *self.cloud.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.onedrive.disconnect()?;
        self.google.disconnect()
    }

    fn blobs(&self, sign_in: &Arc<CloudSignIn>) -> Result<Arc<Cloud>, Problem> {
        let provider = sign_in.provider();
        let mut slot = self.cloud.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cloud) = slot.as_ref().filter(|c| c.provider() == provider) {
            return Ok(Arc::clone(cloud));
        }
        let web =
            super::cloud::Http::new(provider, &self.app_version).map_err(|_| Problem::Later)?;
        let cloud = Arc::new(Cloud::new(
            provider,
            Box::new(web),
            Box::new(Arc::clone(sign_in)),
        ));
        *slot = Some(Arc::clone(&cloud));
        *self.last_quota.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(cloud)
    }

    /// A line in the launcher's log, unless the last round said the same.
    fn say<R: Runtime>(&self, app: &AppHandle<R>, line: String) {
        let mut said = lock(&self.said);
        if *said != line {
            app.state::<AppState>().console().info(&line);
            *said = line;
        }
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
        account_token(app).await
    }

    /// Everything the sync service keeps about the signed-in account (GDPR export);
    /// `None` when signed out or the service did not answer.
    pub async fn export<R: Runtime>(&self, app: &AppHandle<R>) -> Option<serde_json::Value> {
        let token = self.token(app).await.ok()?;
        self.client.export(&token).await.ok()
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
        app.state::<AppState>()
            .console()
            .info("Sync: forgotten on this device, with its cloud sign-in");
        self.cancel_cloud();
        let _one = self.busy.lock().await;
        // Whose cloud sign-in goes is read before the state that says so.
        self.claim(app);
        if let Some(root) = app.state::<AppState>().data_root() {
            let store = crate::backup::Store::new(root.path());
            forget_dir(&dir_of(&root), Some(&store));
        }
        let _ = self.disconnect_all();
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
    fn cloud_view<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        dir: &Path,
        used: Option<u64>,
    ) -> Option<CloudView> {
        let provider = self.connected(app)?.provider().name().to_owned();
        let mirror = super::Mirror::load(dir);
        let account = saves::in_mirror(&mirror);
        let kept = saves::Kept::load(dir);
        let state = app.state::<AppState>();
        let here = carried_installs(dir, &state.instance_ids());
        let recipes = installs::in_mirror(&mirror);
        let devices = self.view().devices;
        let list = account
            .iter()
            .map(|(key, world)| {
                let install = here
                    .get(&world.install)
                    .and_then(|local| local.parse::<InstanceId>().ok())
                    .and_then(|id| state.instance(id))
                    .map(|i| i.display_name)
                    .or_else(|| recipes.get(&world.install).map(|r| r.name.clone()))
                    .unwrap_or_default();
                CloudWorld {
                    key: key.clone(),
                    name: world.folder.clone(),
                    install,
                    bytes: world.bytes,
                    device: devices
                        .iter()
                        .find(|d| d.id == world.device)
                        .map(|d| d.name.clone()),
                    here: kept.links.contains_key(key)
                        || kept
                            .never
                            .contains(&saves::world_name(&world.install, &world.folder)),
                }
            })
            .collect();
        Some(CloudView {
            provider,
            used,
            worlds: account.len(),
            list,
        })
    }

    /// Where each world of `instance` stands with the cloud, by folder; none
    /// when its worlds do not sync now.
    pub fn world_marks<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        instance: InstanceId,
        folders: &[String],
    ) -> Option<BTreeMap<String, SaveSync>> {
        let root = app.state::<AppState>().data_root()?;
        let dir = dir_of(&root);
        let file = on_file(&dir);
        let view = self.view();
        if !file.on
            || !file.parts.worlds
            || !file.parts.installs
            || self.connected(app).is_none()
            || view
                .cloud_problem
                .as_deref()
                .is_some_and(|p| p.starts_with("in_"))
        {
            return None;
        }
        let (install, _) = carried_installs(&dir, &[instance]).into_iter().next()?;
        let kept = saves::Kept::load(&dir);
        let running = self
            .worlds_running
            .load(std::sync::atomic::Ordering::Relaxed);
        let to_go = if running { "sending" } else { "waiting" };
        let device_name = |id: &str| {
            view.devices
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.name.clone())
        };
        let open_elsewhere = lock(&self.open_elsewhere).clone();
        let marks = folders
            .iter()
            .map(|folder| {
                let name = saves::world_name(&install, folder);
                let linked = kept
                    .links
                    .iter()
                    .find(|(_, l)| l.install == install && &l.folder == folder);
                let mark = if kept.never.contains(&name) {
                    SaveSync {
                        state: "hereOnly",
                        device: None,
                    }
                } else if let Some(holder) = linked.and_then(|(key, _)| open_elsewhere.get(key)) {
                    SaveSync {
                        state: "openElsewhere",
                        device: (!holder.is_empty()).then(|| holder.clone()),
                    }
                } else if let Some(from) = kept.copies.get(&name) {
                    SaveSync {
                        state: "copy",
                        device: device_name(from),
                    }
                } else {
                    match linked {
                        Some((key, _)) if !kept.pending.contains_key(key) => SaveSync {
                            state: "cloud",
                            device: None,
                        },
                        _ => SaveSync {
                            state: to_go,
                            device: None,
                        },
                    }
                };
                (folder.clone(), mark)
            })
            .collect();
        Some(marks)
    }

    /// Keeps a world on this device only, or lets it sync again.
    pub async fn keep_here<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        instance: InstanceId,
        folder: &str,
        keep: bool,
    ) -> Result<(), Problem> {
        let root = app.state::<AppState>().data_root().ok_or(Problem::Later)?;
        let dir = dir_of(&root);
        let (install, _) = carried_installs(&dir, &[instance])
            .into_iter()
            .next()
            .ok_or(Problem::Later)?;
        let _one = self.busy.lock().await;
        let store = crate::backup::Store::new(root.path());
        saves::keep_here(
            &dir,
            &store,
            &super::Mirror::load(&dir),
            &install,
            folder,
            keep,
        )
        .map_err(|_| Problem::Later)?;
        drop(_one);
        let card = self.cloud_view(app, &dir, self.view().cloud.and_then(|c| c.used));
        self.set_view(app, |v| v.cloud = card);
        self.wake();
        Ok(())
    }

    /// Lets one of the account's worlds come here with a round that starts now.
    pub async fn bring_world<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        key: &str,
    ) -> Result<SyncView, Problem> {
        let root = app.state::<AppState>().data_root().ok_or(Problem::Later)?;
        let dir = dir_of(&root);
        let _one = self.busy.lock().await;
        saves::bring_here(&dir, key).map_err(|_| Problem::Later)?;
        drop(_one);
        self.wake();
        Ok(self.view())
    }

    /// Connects the player's cloud for the worlds in the browser `open`
    /// shows; waits until they sign in there, cancel, or the wait ends.
    pub async fn connect_cloud<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        provider: &str,
        open: &(dyn Fn(&str) -> crate::error::LauncherResult<()> + Send + Sync),
    ) -> Result<SyncView, ConnectProblem> {
        let provider = Provider::from_name(provider).ok_or(ConnectProblem::Unavailable)?;
        let sign_in = Arc::clone(self.sign_in(provider));
        let root = app
            .state::<AppState>()
            .data_root()
            .ok_or(ConnectProblem::Later)?;
        let owner = signed_in(app).ok_or(ConnectProblem::Later)?;
        self.check_account(app).await;
        self.claim(app);
        let cancelled = self.sign_in_browser(app, &sign_in, open).await?;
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
            let _ = sign_in.disconnect();
            return Err(if cancelled {
                ConnectProblem::Cancelled
            } else {
                ConnectProblem::Later
            });
        }
        // One cloud at a time: the other one's sign-in goes.
        for other in [&self.onedrive, &self.google] {
            if other.provider() != provider {
                let _ = other.disconnect();
            }
        }
        let card = self.cloud_view(app, &dir, None);
        self.set_view(app, |v| {
            v.cloud = card;
            v.cloud_problem = None;
        });
        self.wake();
        Ok(self.view())
    }

    /// True while waiting for an in-browser cloud OAuth callback on localhost.
    pub fn is_connecting(&self) -> bool {
        lock(&self.connecting).is_some()
    }

    /// Signs in to a cloud in the browser as the one attempt "Open the
    /// browser again" and "Cancel" reach: true when it ended cancelled or
    /// replaced by a newer attempt, though signed in.
    async fn sign_in_browser<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        sign_in: &CloudSignIn,
        open: &(dyn Fn(&str) -> crate::error::LauncherResult<()> + Send + Sync),
    ) -> Result<bool, ConnectProblem> {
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
        crate::tray::ensure_stay_now(app).await;
        let language = app.state::<AppState>().settings().language;
        let opened = |url: &str| {
            if let Some(c) = lock(&self.connecting).as_mut().filter(|c| c.id == id) {
                c.url = Some(url.to_owned());
            }
            open(url)
        };
        let result = sign_in
            .connect_with_language(&opened, wait, language.as_str())
            .await;
        // Cancel, or a newer attempt, takes this one away first.
        let cancelled = {
            let mut connecting = lock(&self.connecting);
            let mine = connecting.as_ref().is_some_and(|c| c.id == id);
            if mine {
                connecting.take();
            }
            !mine
        };
        crate::tray::nudge_stay();
        #[cfg(not(target_os = "android"))]
        if !cancelled
            && !matches!(&result, Err(e) if e.code == ErrorCode::AuthTimeout)
            && let Some(main) = app.get_webview_window("main")
        {
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
        match result {
            Ok(()) => Ok(cancelled),
            Err(error) => Err(match error.code {
                _ if cancelled => ConnectProblem::Cancelled,
                ErrorCode::AuthCancelled => ConnectProblem::Declined,
                ErrorCode::AuthTimeout => ConnectProblem::Cancelled,
                ErrorCode::AuthNotConfigured => ConnectProblem::Unavailable,
                _ => ConnectProblem::Later,
            }),
        }
    }

    /// Moves the account's worlds from the cloud they are in to the one
    /// connected here: the old cloud's sign-in in the browser, each world's
    /// files from there to here, then the account names the new cloud and
    /// the old sign-in is forgotten again. The copies there stay.
    pub async fn move_cloud<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        open: &(dyn Fn(&str) -> crate::error::LauncherResult<()> + Send + Sync),
    ) -> Result<SyncView, ConnectProblem> {
        let root = app
            .state::<AppState>()
            .data_root()
            .ok_or(ConnectProblem::Later)?;
        let dir = dir_of(&root);
        let owner = signed_in(app).ok_or(ConnectProblem::Later)?;
        let to = Arc::clone(self.connected(app).ok_or(ConnectProblem::Unavailable)?);
        let from_provider = account_cloud(&super::Mirror::load(&dir))
            .filter(|p| *p != to.provider())
            .ok_or(ConnectProblem::Unavailable)?;
        let from = Arc::clone(self.sign_in(from_provider));
        // No round while two clouds are signed in here.
        let _one = self.busy.lock().await;
        self.note_move(app, Some(MoveStep::SignIn));
        let result = match self.sign_in_browser(app, &from, open).await {
            Ok(true) => Err(ConnectProblem::Cancelled),
            Ok(false) if signed_in(app).as_deref() != Some(owner.as_str()) => {
                self.say(
                    app,
                    "Sync: moving the worlds stopped: account_changed".to_owned(),
                );
                Err(ConnectProblem::Later)
            }
            Ok(false) => self.carry_worlds(app, &dir, &root, &from, &to).await,
            Err(problem) => {
                if problem != ConnectProblem::Cancelled {
                    self.say(
                        app,
                        format!(
                            "Sync: moving the worlds stopped: sign_in_{}",
                            problem.code()
                        ),
                    );
                }
                Err(problem)
            }
        };
        // One cloud at a time: the old one's sign-in goes, moved or not.
        let _ = from.disconnect();
        self.note_move(app, None);
        self.note_transfer(app, None);
        // The screen hears a move that stopped, even one whose window was
        // left; one that ended well tells it with the new card below.
        if result.is_err() {
            self.set_view(app, |_| {});
        }
        drop(_one);
        result?;
        self.say(
            app,
            format!(
                "Sync: the account's worlds moved from {} to {}",
                from_provider.name(),
                to.provider().name()
            ),
        );
        let card = self.cloud_view(app, &dir, None);
        self.set_view(app, |v| {
            v.cloud = card;
            v.cloud_problem = None;
        });
        self.wake();
        Ok(self.view())
    }

    /// The files of every world from `from` to `to`, and the account's
    /// `cloud` item after them; the caller holds off the rounds.
    async fn carry_worlds<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        dir: &Path,
        root: &DataRoot,
        from: &Arc<CloudSignIn>,
        to: &Arc<CloudSignIn>,
    ) -> Result<(), ConnectProblem> {
        // Every stop says its fixed word in the log.
        let stopped = |word: &str| {
            self.say(app, format!("Sync: moving the worlds stopped: {word}"));
            ConnectProblem::Later
        };
        let me = DeviceId::load_or_make(dir).map_err(|_| stopped("device"))?;
        let web = super::cloud::Http::new(from.provider(), &self.app_version)
            .map_err(|_| stopped("cloud_client"))?;
        let old = Cloud::new(from.provider(), Box::new(web), Box::new(Arc::clone(from)));
        let new = self.blobs(to).map_err(|_| stopped("cloud_client"))?;
        let mut mirror = super::Mirror::load(dir);
        let worlds = saves::in_mirror(&mirror);
        let count = worlds.len();
        let total = worlds.values().map(|w| w.bytes).sum();
        let store = crate::backup::Store::new(root.path());
        // Where the move stands: the world, its number, the bytes counted
        // twice (each file as it comes and as it goes) after whole files, and
        // the clouds' streamed bytes then. Between files, the pieces that went
        // since move the bar on.
        let streamed = || old.streamed() + new.streamed();
        let live: Mutex<Option<(usize, String, u64, u64)>> = Mutex::new(None);
        let mut progress = |done: usize, name: &str, bytes: u64| {
            *lock(&live) = Some((done, name.to_owned(), bytes * 2, streamed()));
        };
        let finished = std::sync::atomic::AtomicBool::new(false);
        let work = async {
            let moved =
                saves::move_worlds(&store, &worlds, &old, new.as_ref(), &mut progress).await;
            finished.store(true, std::sync::atomic::Ordering::Relaxed);
            moved
        };
        // Told even when nothing moved, so the speed falls to what it is.
        let tell = async {
            while !finished.load(std::sync::atomic::Ordering::Relaxed) {
                tokio::time::sleep(MOVE_TELL_EVERY).await;
                let Some((done, name, halves, mark)) = lock(&live).clone() else {
                    continue;
                };
                let going = streamed().saturating_sub(mark);
                let bytes = (halves.saturating_add(going) / 2).min(total);
                self.note_move(
                    app,
                    Some(MoveStep::Moving {
                        done,
                        count,
                        name: name.clone(),
                        bytes,
                        total,
                    }),
                );
                self.note_transfer(
                    app,
                    Some(CloudTransfer {
                        way: "move",
                        cloud: to.provider().name().to_owned(),
                        name,
                        bytes,
                        total,
                    }),
                );
            }
        };
        let (moved, ()) = tokio::join!(work, tell);
        if let Err(problem) = moved {
            return Err(stopped(cloud_code(&problem)));
        }
        let change = super::Change {
            kind: super::Kind::Cloud,
            key: saves::CLOUD_KEY.to_owned(),
            value: Some(serde_json::json!({ "provider": to.provider().name() })),
        };
        // Taken now: the worlds may have taken longer to go than a token lives.
        let token = self.token(app).await.map_err(|p| stopped(code(&p)))?;
        self.client
            .push(&token, &me, std::slice::from_ref(&change), None)
            .await
            .map_err(|p| stopped(code(&p)))?;
        round::mirror_put(&mut mirror, change);
        mirror.save(dir).map_err(|_| stopped("mirror"))
    }

    /// Keeps where the move stands in the view, without a state event, and
    /// tells the window.
    fn note_move<R: Runtime>(&self, app: &AppHandle<R>, step: Option<MoveStep>) {
        if let Ok(mut view) = self.view.lock() {
            view.moving.clone_from(&step);
        }
        if let Some(step) = step {
            let _ = app.emit(MOVE_EVENT, step);
        }
    }

    /// Keeps the world on its way in the view and tells Downloads; `None`
    /// once none goes. Callers tell it a few times a second at most.
    fn note_transfer<R: Runtime>(&self, app: &AppHandle<R>, transfer: Option<CloudTransfer>) {
        if let Ok(mut view) = self.view.lock() {
            view.transfer.clone_from(&transfer);
        }
        let _ = app.emit(TRANSFER_EVENT, transfer);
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
        self.claim(app);
        self.disconnect_all().map_err(|_| ConnectProblem::Later)?;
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
        let _one = self.busy.lock().await;
        // Taken once the lock is held: a move may have held it for longer than
        // a token lives.
        let token = self.token(app).await?;
        // While this round waited, sync may have been erased, turned off or
        // forgotten here, or another account signed in: then it does not run.
        let file = on_file(&dir);
        if !still_bound(&file, signed_in(app).as_deref(), &owner) {
            return Ok(());
        }
        let cloud_was_connected = file.cloud_account.is_some();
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
        let round_report = round::round(&self.client, &token, &me, &dir, &mut here).await?;
        *lock(&self.open_elsewhere) = round_report.open;
        let connected = self
            .connected(app)
            .filter(|_| parts.worlds && parts.installs)
            .map(Arc::clone);
        if cloud_was_connected && self.connected(app).is_none() {
            // Connected here, and not by "No cloud": its sign-in left the vault.
            self.say(
                app,
                "Sync: a cloud was connected here, but its sign-in is no longer in this computer's vault".to_owned(),
            );
        }
        // The account's worlds are in another cloud than the one connected
        // here: none is sent or taken until the player connects that one.
        let elsewhere = connected.as_ref().and_then(|c| {
            let theirs = account_cloud(&super::Mirror::load(&dir))?;
            (theirs != c.provider()).then_some(theirs)
        });
        if let Some(theirs) = elsewhere {
            self.say(
                app,
                format!(
                    "Sync: the account's worlds are in {}, another cloud than this device's; none go now",
                    theirs.name()
                ),
            );
            let card = self.cloud_view(app, &dir, None);
            self.set_view(app, |v| {
                v.cloud = card;
                v.cloud_problem = Some(format!("in_{}", theirs.name()));
            });
        } else if let Some(sign_in) = connected {
            let cloud = self.blobs(&sign_in)?;
            let store = crate::backup::Store::new(here.root.path());
            let mut shelf = HereShelf {
                root: here.root.clone(),
                app: app.clone(),
                keys: carried_installs(&dir, &app.state::<AppState>().instance_ids()),
            };
            let carried = shelf.installs().len();
            self.worlds_running
                .store(true, std::sync::atomic::Ordering::Relaxed);
            // The world going now, its bytes after whole files and the
            // cloud's streamed bytes then; Downloads hears it a few times a
            // second, with the pieces that went since.
            let live: Mutex<Option<Going>> = Mutex::new(None);
            let record = |up: bool, name: &str, done: u64, total: u64| {
                *lock(&live) = Some(Going {
                    up,
                    name: name.to_owned(),
                    done,
                    total,
                    mark: cloud.streamed(),
                });
            };
            let finished = std::sync::atomic::AtomicBool::new(false);
            let work = async {
                let worlds = saves::round(
                    &self.client,
                    &token,
                    &me,
                    &dir,
                    sign_in.provider().name(),
                    &store,
                    cloud.as_ref(),
                    &mut shelf,
                    &record,
                )
                .await;
                finished.store(true, std::sync::atomic::Ordering::Relaxed);
                worlds
            };
            let tell = async {
                while !finished.load(std::sync::atomic::Ordering::Relaxed) {
                    tokio::time::sleep(MOVE_TELL_EVERY).await;
                    let Some(Going {
                        up,
                        name,
                        done,
                        total,
                        mark,
                    }) = lock(&live).clone()
                    else {
                        continue;
                    };
                    let going = cloud.streamed().saturating_sub(mark);
                    let bytes = done.saturating_add(going).min(total);
                    self.note_transfer(
                        app,
                        Some(CloudTransfer {
                            way: if up { "up" } else { "down" },
                            cloud: sign_in.provider().name().to_owned(),
                            name,
                            bytes,
                            total,
                        }),
                    );
                }
            };
            let (worlds, ()) = tokio::join!(work, tell);
            self.worlds_running
                .store(false, std::sync::atomic::Ordering::Relaxed);
            self.note_transfer(app, None);
            let failure = cloud.last_failure();
            let failure = failure.map(|f| format!("; the cloud's last refusal: {f}"));
            let failure = failure.as_deref().unwrap_or("");
            let provider = sign_in.provider().name();
            match &worlds {
                Ok(r) => self.say(
                    app,
                    format!(
                        "Sync: worlds in {provider}: {carried} installations, {} sent, {} taken, {} copies, {} left for later{}{failure}",
                        r.sent,
                        r.taken,
                        r.copies,
                        r.skipped,
                        r.why.map(|w| format!(" (first: {w})")).unwrap_or_default(),
                    ),
                ),
                Err(Stop::Sync(problem)) => self.say(
                    app,
                    format!("Sync: worlds in {provider} stopped: {}{failure}", code(problem)),
                ),
                Err(Stop::Cloud(problem)) => self.say(
                    app,
                    format!(
                        "Sync: worlds in {provider} stopped: {}{failure}",
                        cloud_code(problem)
                    ),
                ),
            }
            match worlds {
                Ok(report) => {
                    if !report.open_elsewhere.is_empty() {
                        lock(&self.open_elsewhere).extend(report.open_elsewhere);
                    }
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
                    let card = self.cloud_view(app, &dir, used);
                    let problem = (report.not_there > 0).then(|| "other_account".to_owned());
                    self.set_view(app, |v| {
                        v.cloud_problem = problem;
                        v.cloud = card;
                    });
                    // Versions nothing names any more; a cloud that does not
                    // answer now is asked again with a later round.
                    let now = chrono::Utc::now().timestamp();
                    let _ = saves::clean_cloud(&dir, &store, cloud.as_ref(), now).await;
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
                Err(Problem::Unknown) => {
                    // Another device erased the account's data: this one
                    // registers again with the next round and sends what it has.
                    self.say(&app, "Sync: this device registers again".to_owned());
                    self.set_view(&app, |v| v.device = None);
                    wait = if wait == AGAIN { EVERY } else { AGAIN };
                }
                Err(problem) => {
                    self.say(&app, format!("Sync: the round stopped: {}", code(&problem)));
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
                    // A lost connection may be why: its return is noticed only once the
                    // loss is, and wakes this loop.
                    if problem == Problem::Later
                        && let Some(monitor) = app.try_state::<Arc<crate::connectivity::Monitor>>()
                    {
                        monitor.check_soon();
                    }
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
    fn the_worlds_go_with_installations_first_made_here_too() {
        let dir = tempfile::tempdir().unwrap();
        let (mine, made, alone) = (
            InstanceId::generate(),
            InstanceId::generate(),
            InstanceId::generate(),
        );
        // `made` came from another device's recipe; `mine` was first made
        // here and goes by its own ID; `alone` is not carried by the account.
        let mut links = installs::Links::default();
        links.keys.insert("their-key".to_owned(), made.to_string());
        links.save(dir.path()).unwrap();
        let recipe = installs::value_of(&Recipe {
            name: "Island".to_owned(),
            version: "1.21.9".to_owned(),
            loader: None,
            items: Vec::new(),
        })
        .unwrap();
        let mut mirror = super::super::Mirror::default();
        for key in [mine.to_string(), "their-key".to_owned()] {
            mirror
                .items
                .insert(format!("install/{key}"), recipe.clone());
        }
        mirror.save(dir.path()).unwrap();

        let carried = carried_installs(dir.path(), &[mine, made, alone]);
        assert_eq!(carried.get(&mine.to_string()), Some(&mine.to_string()));
        assert_eq!(carried.get("their-key"), Some(&made.to_string()));
        assert_eq!(carried.len(), 2);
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
            &super::super::sign_in::vault_key(Provider::OneDrive, "a"),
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
        let key = super::super::sign_in::vault_key(Provider::OneDrive, "a");
        let token = crate::auth::vault::SecretStore::get(vault, &key);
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
