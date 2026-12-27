//! The windows' side of a remembered phone and its computer (stage 7).
//!
//! - The computer listens for remembered phones while the launcher is open
//!   ([`ensure_home`]): at start when it remembers one, and whenever it shows
//!   a code. "Take the world from the phone?" comes as `transfer://back-ask`,
//!   the bars at home as `transfer://home`.
//! - The phone tries its computer for worlds that waited ([`homeward`]) every
//!   minute while it has any, takes an update ([`Transfers::update_open`],
//!   [`Transfers::update`]) and gives a world back ([`Transfers::give_back`]).
//! - Logs say fixed words and numbers only.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use iroh::RelayMode;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::sync::oneshot;

use super::app::{HomeAt, HomeRun, TakeEvent, Transfers, device_name};
use super::home::{self, Asked, Computer, HomePhase, Role, Told};
use super::link::home_network;
use super::manifest::{self, Source};
use super::pair::{FromComputer, Phones, Waiting};
use super::take::{self, Problem, Taken};
use super::{HOME_ALPN, give};
use crate::backup::{Reason, Scope};
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::state::dto::InstanceSummary;
use crate::storage::models::OperationKind;
use crate::storage::paths::InstanceId;
use crate::sync::lock;
use crate::tunnel::endpoint::{Reach, bind_for};

/// Both windows hear this: what moves at home.
pub const HOME_EVENT: &str = "transfer://home";
/// The computer's window hears this: "Take the world from the phone?".
pub const BACK_ASK_EVENT: &str = "transfer://back-ask";
/// The phone tries its computer for waiting worlds this often.
const HOMEWARD_EVERY: Duration = Duration::from_secs(60);
/// The store of a world the computer takes back.
const BACK_STORE: &str = "transfer-back";

/// What moves at home, for the line on the installation's page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeEvent {
    pub instance_id: InstanceId,
    /// `giving` (the computer gives changes or a world), `back` (the computer
    /// takes a world from the phone) or `taking` (the phone takes a world).
    pub role: &'static str,
    /// The other device's name.
    pub device: String,
    pub world: Option<String>,
    /// `running`, `done` or `failed`.
    pub phase: &'static str,
    pub bytes: u64,
    pub total_bytes: u64,
}

/// "Take the world from the phone?".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackAsk {
    pub instance_id: InstanceId,
    pub phone: String,
    pub world: String,
    /// The installation's name.
    pub name: String,
    pub bytes: u64,
}

/// What the phone's page shows of an installation from a computer.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeState {
    /// The computer's name; none when it did not come from one.
    pub computer: Option<String>,
    pub waiting: Vec<Waiting>,
    pub now: Option<HomeEvent>,
}

/// What "Update from the computer" would bring.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOffer {
    pub computer: String,
    pub mods: u32,
    pub configs: u32,
    pub others: u32,
    pub bytes: u64,
    pub nothing: bool,
}

/// A phone the computer remembers, for "Forget".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RememberedPhone {
    pub id: String,
    pub phone: String,
}

/// A world of the phone for "Give a world to the computer".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackWorld {
    pub folder: String,
    pub bytes: u64,
    /// Milliseconds since 1970 of its last change.
    pub changed: Option<i64>,
}

fn transfers<R: Runtime>(app: &AppHandle<R>) -> Arc<Transfers> {
    Arc::clone(&app.state::<Arc<Transfers>>())
}

fn phase_word(phase: HomePhase) -> &'static str {
    match phase {
        HomePhase::Running => "running",
        HomePhase::Done => "done",
        HomePhase::Failed => "failed",
    }
}

fn say<R: Runtime>(app: &AppHandle<R>, event: HomeEvent) {
    let me = transfers(app);
    *lock(&me.now) = (event.phase == "running").then(|| event.clone());
    let _ = app.emit(HOME_EVENT, event);
}

/// Starts listening for remembered phones, if this computer remembers one.
pub async fn start_if_paired<R: Runtime>(app: AppHandle<R>) {
    let Some(root) = app.state::<AppState>().data_root() else {
        return;
    };
    prune_store(root.path().join(BACK_STORE)).await;
    if Phones::path(root.path()).exists() && !Phones::load(root.path()).phones.is_empty() {
        let _ = ensure_home(&app).await;
    }
}

/// Removes what a transfer that never finished left in `store` ([`take::prune`]).
async fn prune_store(store: std::path::PathBuf) {
    let _ = tokio::task::spawn_blocking(move || take::prune(&store, take::STORE_KEEP)).await;
}

/// Listens for remembered phones at home, once; where it listens.
pub async fn ensure_home<R: Runtime>(app: &AppHandle<R>) -> Option<HomeAt> {
    let me = transfers(app);
    let mut home = me.home.lock().await;
    if let Some(run) = home.as_ref() {
        return Some(run.at.clone());
    }
    let state = app.state::<AppState>();
    let root = state.data_root()?;
    let mut phones = Phones::load(root.path());
    let key = phones.secret_key();
    let endpoint = match bind_for(Reach::HomePort(phones.port), Some(HOME_ALPN), key.clone()).await
    {
        Ok(endpoint) => endpoint,
        // Another program took the port: a new one, which phones learn at
        // the next code.
        Err(_) => bind_for(Reach::HomePort(0), Some(HOME_ALPN), key)
            .await
            .ok()?,
    };
    let addrs: Vec<std::net::SocketAddr> = endpoint
        .addr()
        .ip_addrs()
        .copied()
        .filter(|a| home_network(a.ip()))
        .collect();
    let port = endpoint
        .bound_sockets()
        .first()
        .map_or(0, std::net::SocketAddr::port);
    if port != 0 && port != phones.port {
        phones.port = port;
        let _ = phones.save(root.path());
    }
    let at = HomeAt {
        key: endpoint.id().to_string(),
        addrs: addrs.iter().map(ToString::to_string).collect(),
    };
    let computer = Arc::new(computer(app));
    // It listens as long as the launcher is open.
    let serving = CancelToken::new();
    tauri::async_runtime::spawn(async move {
        home::serve_home(&endpoint, computer, serving).await;
        endpoint.close().await;
    });
    state
        .console()
        .info("Listening at home for phones that took an installation");
    *home = Some(HomeRun { at: at.clone() });
    Some(at)
}

/// Stops its token when dropped: a reading on a blocking thread outlives the
/// future that waits for it.
struct StopOnDrop(CancelToken);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// The computer's side of [`home::serve_home`].
fn computer<R: Runtime>(app: &AppHandle<R>) -> Computer {
    let phones = {
        let app = app.clone();
        Arc::new(move || {
            app.state::<AppState>()
                .data_root()
                .map(|root| Phones::load(root.path()))
                .unwrap_or_else(|| Phones::load(std::path::Path::new("/nonexistent")))
        })
    };
    let offer = {
        let app = app.clone();
        Arc::new(move |id: InstanceId| {
            let app = app.clone();
            Box::pin(async move {
                let state = app.state::<AppState>();
                let root = state.require_data_root()?;
                let instance = state
                    .instance(id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                // Not while its game runs: the files would change as they are summed.
                state.activity().ensure_instance_idle(id)?;
                let computer = device_name();
                // Stopped when this future is dropped: the phone went away.
                let stop = StopOnDrop(CancelToken::new());
                let cancel = stop.0.clone();
                tokio::task::spawn_blocking(move || {
                    manifest::offer(
                        &Source {
                            name: &instance.display_name,
                            computer: Some(&computer),
                            game: &instance.version_id,
                            loader: instance.loader.as_ref(),
                            dir: &root.instance_dir(id),
                        },
                        &cancel,
                    )
                })
                .await
                .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?
            }) as std::pin::Pin<Box<dyn std::future::Future<Output = _> + Send>>
        })
    };
    let ask = {
        let app = app.clone();
        Arc::new(move |asked: Asked| {
            let app = app.clone();
            Box::pin(async move {
                let me = transfers(&app);
                let name = app
                    .state::<AppState>()
                    .instance(asked.instance)
                    .map(|i| i.display_name)
                    .unwrap_or_default();
                let (sender, receiver) = oneshot::channel();
                *lock(&me.back) = Some(sender);
                let _ = app.emit(
                    BACK_ASK_EVENT,
                    BackAsk {
                        instance_id: asked.instance,
                        phone: asked.phone,
                        world: asked.world,
                        name,
                        bytes: asked.bytes,
                    },
                );
                receiver.await.unwrap_or(false)
            }) as std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>>
        })
    };
    let receive = {
        let app = app.clone();
        Arc::new(
            move |id: InstanceId,
                  world: String,
                  session: take::Session,
                  cancel: CancelToken,
                  tell: take::Tell| {
                let app = app.clone();
                Box::pin(async move {
                    let state = app.state::<AppState>();
                    let root = state.data_root().ok_or(Problem::Disk)?;
                    let instance = state.instance(id).ok_or(Problem::Disk)?;
                    let game = root.game_dir(id);
                    let console = state.console();
                    // One permit from the backup to the last rename: no game may
                    // start on the world while it is swapped.
                    let Ok(permit) = state.activity().try_acquire(
                        OperationKind::Restore,
                        Some(id),
                        uuid::Uuid::new_v4().to_string(),
                    ) else {
                        console
                            .info("Taking a world from a phone stopped: the installation is busy");
                        return Err(Problem::Disk);
                    };
                    state.announce_runs();
                    let taken = async {
                        // Its own world goes to the backups first.
                        if game.join("saves").join(&world).exists() {
                            let backed = {
                                let (app, world, root) = (app.clone(), world.clone(), root.clone());
                                tokio::task::spawn_blocking(move || {
                                    crate::backup::create_locked(
                                        &app.state::<AppState>(),
                                        &root,
                                        &instance,
                                        Scope::World { name: world },
                                        Reason::BeforePhoneWorld,
                                    )
                                })
                                .await
                            };
                            if !matches!(backed, Ok(Ok(_))) {
                                console.info("Taking a world from a phone stopped: no backup");
                                return Err(Problem::Disk);
                            }
                        }
                        let store = root.path().join(BACK_STORE);
                        prune_store(store.clone()).await;
                        home::receive_world(session, &game, &world, &store, &cancel, tell).await
                    }
                    .await;
                    drop(permit);
                    state.announce_runs();
                    console.info(if taken.is_ok() {
                        "Took a world from a phone"
                    } else {
                        "Taking a world from a phone stopped"
                    });
                    taken
                })
                    as std::pin::Pin<
                        Box<dyn std::future::Future<Output = Result<(), Problem>> + Send>,
                    >
            },
        )
    };
    let tell = {
        let app = app.clone();
        Arc::new(move |told: Told| {
            say(
                &app,
                HomeEvent {
                    instance_id: told.instance,
                    role: match told.role {
                        Role::Giving => "giving",
                        Role::Back => "back",
                    },
                    device: told.phone,
                    world: told.world,
                    phase: phase_word(told.phase),
                    bytes: told.bytes,
                    total_bytes: told.total_bytes,
                },
            );
        })
    };
    Computer {
        phones,
        offer,
        ask,
        receive,
        tell,
    }
}

impl Transfers {
    /// The player's answer to "Take the world from the phone?".
    pub fn answer_back(&self, yes: bool) {
        if let Some(answer) = lock(&self.back).take() {
            let _ = answer.send(yes);
        }
    }

    /// The phones the computer remembers for an installation.
    pub fn remembered(&self, state: &AppState, id: InstanceId) -> Vec<RememberedPhone> {
        let Some(root) = state.data_root() else {
            return Vec::new();
        };
        Phones::load(root.path())
            .of(id)
            .into_iter()
            .map(|p| RememberedPhone {
                id: p.id.clone(),
                phone: p.phone.clone(),
            })
            .collect()
    }

    /// "Forget": the phone needs a new code to take from this computer.
    pub fn forget(&self, state: &AppState, phone: &str) -> LauncherResult<()> {
        let root = state.require_data_root()?;
        let mut phones = Phones::load(root.path());
        if phones.forget(phone) {
            phones
                .save(root.path())
                .map_err(|e| LauncherError::from_io(&e, "Removing the phone from the list"))?;
            state.console().info("The computer forgot a phone");
        }
        Ok(())
    }

    /// What the phone's page shows of an installation from a computer.
    pub fn home_state(&self, state: &AppState, id: InstanceId) -> HomeState {
        let pair = state
            .data_root()
            .and_then(|root| FromComputer::load(&root.instance_dir(id)));
        let now = lock(&self.now).clone().filter(|e| e.instance_id == id);
        HomeState {
            computer: pair.as_ref().map(|p| p.computer.clone()),
            waiting: pair.map(|p| p.waiting).unwrap_or_default(),
            now,
        }
    }

    /// "Don't wait": the worlds stay on the computer.
    pub fn stop_waiting(&self, state: &AppState, id: InstanceId) -> LauncherResult<()> {
        let root = state.require_data_root()?;
        let dir = root.instance_dir(id);
        if let Some(mut pair) = FromComputer::load(&dir) {
            pair.waiting.clear();
            pair.save(&dir)
                .map_err(|e| LauncherError::from_io(&e, "Saving the installation"))?;
        }
        Ok(())
    }

    fn pair_of(state: &AppState, id: InstanceId) -> LauncherResult<FromComputer> {
        let root = state.require_data_root()?;
        state
            .instance(id)
            .ok_or_else(LauncherError::instance_not_found)?;
        FromComputer::load(&root.instance_dir(id)).ok_or_else(|| {
            LauncherError::invalid_input("This installation didn’t come from a computer.")
        })
    }

    /// Finds the computer at home and says what an update would bring.
    pub async fn update_open(
        &self,
        state: &AppState,
        id: InstanceId,
    ) -> LauncherResult<UpdateOffer> {
        state.activity().ensure_instance_idle(id)?;
        self.stop_taking();
        let pair = Self::pair_of(state, id)?;
        let root = state.require_data_root()?;
        let endpoint = bind_for(
            Reach::Network(RelayMode::Disabled),
            None,
            iroh::SecretKey::generate(),
        )
        .await?;
        let cancel = CancelToken::new();
        let run_id = self.begin_taking(&cancel, &endpoint);
        let console = state.console();
        let name = device_name();
        let session = tokio::select! {
            () = cancel.cancelled() => Err(Problem::Stopped),
            session = home::open_home(&endpoint, &pair, &name) => session,
        };
        let session = match session {
            Ok(session) => session,
            Err(problem) => {
                self.end_taking(run_id);
                console.info("Updating from a computer did not start");
                return Err(home_error(problem));
            }
        };
        let game = root.game_dir(id);
        let update = {
            let (last, manifest) = (pair.last.clone(), session.manifest.clone());
            tokio::task::spawn_blocking(move || home::changes(&last, &manifest, &game))
                .await
                .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?
        };
        let offer = UpdateOffer {
            computer: pair.computer.clone(),
            mods: update.mods,
            configs: update.configs,
            others: update.others,
            bytes: update.bytes,
            nothing: update.nothing(),
        };
        match lock(&self.take).as_mut() {
            Some(run) if run.run == run_id && !run.cancel.is_cancelled() => {
                run.session = Some(session);
                run.update = Some((id, update, pair));
            }
            _ => return Err(Problem::Stopped.error()),
        }
        Ok(offer)
    }

    /// Takes the update [`Transfers::update_open`] found and puts it in place.
    pub async fn update(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        emit: Arc<dyn Fn(TakeEvent) + Send + Sync>,
    ) -> LauncherResult<InstanceSummary> {
        let gone = || LauncherError::invalid_input("Search for the computer again.");
        let (run_id, session, cancel, (id, update, mut pair)) = {
            let mut run = lock(&self.take);
            let run = run.as_mut().ok_or_else(gone)?;
            (
                run.run,
                run.session.take().ok_or_else(gone)?,
                run.cancel.clone(),
                run.update.take().ok_or_else(gone)?,
            )
        };
        // The game may have started since the search.
        if let Err(running) = state.activity().ensure_instance_idle(id) {
            self.end_taking(run_id);
            return Err(running);
        }
        let root = state.require_data_root()?;
        let console = state.console();
        let store = root.path().join(take::STORE);
        crate::worlds::safety::ensure_space(&root.instances_dir(), update.bytes)?;
        let tell: take::Tell = Arc::new(move |taken: Taken| {
            emit(TakeEvent {
                bytes: taken.bytes,
                total_bytes: taken.total_bytes,
            });
        });
        let manifest =
            match take::fetch_wanted(session, update.wanted.clone(), &store, &cancel, tell, None)
                .await
            {
                Ok(manifest) => manifest,
                Err(problem) => {
                    self.end_taking(run_id);
                    console.info("Updating from a computer stopped");
                    return Err(home_error(problem));
                }
            };
        self.end_taking(run_id);
        let harmful = if crate::mods::online(state).is_ok() {
            mods.harmful()
                .await
                .map(|h| (*h).clone())
                .unwrap_or_default()
        } else {
            Default::default()
        };
        let dir = root.instance_dir(id);
        pair.last = manifest
            .files
            .iter()
            .filter(|f| !f.path.starts_with("saves/"))
            .cloned()
            .collect();
        // No game of this installation starts while its files are replaced; what came
        // stays in the store for the next try when one runs already.
        let permit = state.activity().hold_instance(OperationKind::Restore, id)?;
        state.announce_runs();
        let applied = tokio::task::spawn_blocking(move || {
            home::apply_update(&update, &manifest, &dir, &store, &harmful)?;
            pair.save(&dir).map_err(|_| Problem::Disk)
        })
        .await;
        drop(permit);
        state.announce_runs();
        applied
            .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?
            .map_err(home_error)?;
        console.info("Updated an installation from a computer");
        crate::stats::transfer(state, crate::stats::TransferStep::Updated);
        let instance = state
            .instance(id)
            .ok_or_else(LauncherError::instance_not_found)?;
        Ok(InstanceSummary::new(&instance, false))
    }

    /// The phone's worlds of an installation, for "Give a world to the computer".
    pub fn back_worlds(state: &AppState, id: InstanceId) -> LauncherResult<Vec<BackWorld>> {
        let root = state.require_data_root()?;
        state
            .instance(id)
            .ok_or_else(LauncherError::instance_not_found)?;
        let saves = root.game_dir(id).join("saves");
        let (summaries, _) = crate::worlds::saves::list(&root.game_dir(id));
        Ok(summaries
            .into_iter()
            .take(100)
            .map(|s| BackWorld {
                bytes: folder_bytes(&saves.join(&s.folder)),
                changed: s.last_played,
                folder: s.folder,
            })
            .collect())
    }

    /// Gives a world of the phone back to its computer at home.
    pub async fn give_back(
        &self,
        state: &AppState,
        id: InstanceId,
        world: String,
        emit: Arc<dyn Fn(TakeEvent) + Send + Sync>,
    ) -> LauncherResult<()> {
        // Held until the world is sent: a game started meanwhile would change the files
        // under their sums.
        let permit = state.activity().hold_instance(OperationKind::Backup, id)?;
        state.announce_runs();
        let given = self.give_back_held(state, id, world, emit).await;
        drop(permit);
        state.announce_runs();
        given
    }

    async fn give_back_held(
        &self,
        state: &AppState,
        id: InstanceId,
        world: String,
        emit: Arc<dyn Fn(TakeEvent) + Send + Sync>,
    ) -> LauncherResult<()> {
        self.stop_taking();
        let pair = Self::pair_of(state, id)?;
        let root = state.require_data_root()?;
        let instance = state
            .instance(id)
            .ok_or_else(LauncherError::instance_not_found)?;
        let endpoint = bind_for(
            Reach::Network(RelayMode::Disabled),
            None,
            iroh::SecretKey::generate(),
        )
        .await?;
        let cancel = CancelToken::new();
        let run_id = self.begin_taking(&cancel, &endpoint);
        let summing = cancel.clone();
        let offer = {
            let world = world.clone();
            tokio::task::spawn_blocking(move || {
                manifest::offer_world(
                    &Source {
                        name: &instance.display_name,
                        computer: None,
                        game: &instance.version_id,
                        loader: instance.loader.as_ref(),
                        dir: &root.instance_dir(id),
                    },
                    &world,
                    &summing,
                )
            })
            .await
            .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))??
        };
        if offer.manifest.worlds().len() != 1 {
            self.end_taking(run_id);
            return Err(LauncherError::invalid_input("This world isn’t here."));
        }
        let tell: give::Tell = Arc::new(move |giving: give::Giving| {
            if giving.total_bytes > 0 {
                emit(TakeEvent {
                    bytes: giving.bytes,
                    total_bytes: giving.total_bytes,
                });
            }
        });
        let console = state.console();
        console.info("Giving a world back to a computer");
        let given = home::give_back(
            &endpoint,
            &pair,
            &device_name(),
            Arc::new(offer),
            cancel,
            tell,
        )
        .await;
        self.end_taking(run_id);
        match given {
            Ok(()) => {
                console.info("Gave a world back to a computer");
                crate::stats::transfer(state, crate::stats::TransferStep::WorldBack);
                Ok(())
            }
            Err(Problem::Refused(super::wire::Refusal::Declined)) => Err(LauncherError::new(
                ErrorCode::InvalidInput,
                "The computer didn’t accept the world.",
            )),
            Err(problem) => {
                console.info("Giving a world back stopped");
                Err(home_error(problem))
            }
        }
    }
}

fn folder_bytes(dir: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    let mut walked = 0usize;
    while let Some((at, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            walked += 1;
            if walked > 200_000 {
                return total;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth < 14 {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                total += entry.metadata().map_or(0, |m| m.len());
            }
        }
    }
    total
}

/// The detail of a computer not found at home, which the window reads, never the words.
const NOT_FOUND_DETAIL: (&str, &str) = ("transferProblem", "not_found");

/// A problem at home, in the words the windows show.
fn home_error(problem: Problem) -> LauncherError {
    match problem {
        // `transferProblem: not_found`: the window says it with the computer's name.
        Problem::NoNetwork | Problem::Refused(super::wire::Refusal::Secret) => LauncherError::new(
            ErrorCode::NetworkError,
            "Couldn’t find the computer. Open the launcher on it while it’s on the same Wi-Fi.",
        )
        .with_detail(NOT_FOUND_DETAIL.0, NOT_FOUND_DETAIL.1.to_owned()),
        Problem::Refused(super::wire::Refusal::Busy) => LauncherError::new(
            ErrorCode::NetworkError,
            "The computer is busy with another phone. Try again in a minute.",
        ),
        other => other.error(),
    }
}

/// Whether the computer answered that it does not keep this phone's token.
fn forgotten(problem: &Problem) -> bool {
    matches!(problem, Problem::Refused(super::wire::Refusal::Secret))
}

/// The phone tries its computer for worlds that waited for the home network,
/// every minute while the launcher is open.
pub async fn homeward<R: Runtime>(app: AppHandle<R>) {
    // Before the first take, which reads the same store.
    if let Some(root) = app.state::<AppState>().data_root() {
        prune_store(root.path().join(take::STORE)).await;
    }
    let mut every = tokio::time::interval(HOMEWARD_EVERY);
    loop {
        every.tick().await;
        let state = app.state::<AppState>();
        let Some(root) = state.data_root() else {
            continue;
        };
        let waiting: Vec<(InstanceId, FromComputer)> = state
            .instance_ids()
            .into_iter()
            .filter_map(|id| Some((id, FromComputer::load(&root.instance_dir(id))?)))
            .filter(|(_, pair)| !pair.waiting.is_empty())
            .collect();
        for (id, pair) in waiting {
            if !take_waiting(&app, id, pair).await {
                break;
            }
        }
    }
}

/// Takes the waiting worlds of one installation from its computer, if it is
/// at home now. False when another transfer has the slot: the rest waits for the next try.
async fn take_waiting<R: Runtime>(app: &AppHandle<R>, id: InstanceId, pair: FromComputer) -> bool {
    let me = transfers(app);
    if lock(&me.take).is_some() {
        return false;
    }
    let state = app.state::<AppState>();
    let Some(root) = state.data_root() else {
        return true;
    };
    let Ok(endpoint) = bind_for(
        Reach::Network(RelayMode::Disabled),
        None,
        iroh::SecretKey::generate(),
    )
    .await
    else {
        return true;
    };
    let cancel = CancelToken::new();
    let Some(run_id) = me.begin_taking_if_free(&cancel, &endpoint) else {
        endpoint.close().await;
        return false;
    };
    let name = device_name();
    let session = tokio::select! {
        () = cancel.cancelled() => Err(Problem::Stopped),
        session = home::open_home(&endpoint, &pair, &name) => session,
    };
    let session = match session {
        Ok(session) => session,
        Err(problem) => {
            me.end_taking(run_id);
            if forgotten(&problem) {
                // The computer forgot this phone: only a new code helps, so nothing
                // waits any more and the minute's tries end.
                let _ = me.stop_waiting(&state, id);
                state
                    .console()
                    .info("A computer forgot this phone: its worlds wait no more");
                say(
                    app,
                    HomeEvent {
                        instance_id: id,
                        role: "taking",
                        device: pair.computer.clone(),
                        world: None,
                        phase: "failed",
                        bytes: 0,
                        total_bytes: 0,
                    },
                );
            }
            return true;
        }
    };
    let console = state.console();
    let saves = root.game_dir(id).join("saves");
    let worlds = session.manifest.worlds();
    // A world gone from the computer, or made on the phone meanwhile, does not come.
    let coming: Vec<String> = pair
        .waiting
        .iter()
        .filter(|w| worlds.iter().any(|x| x.folder == w.folder) && !saves.join(&w.folder).exists())
        .map(|w| w.folder.clone())
        .collect();
    let wanted = take::wanted(&session.manifest, &coming);
    let wanted: std::collections::BTreeMap<String, u64> = wanted
        .into_iter()
        .filter(|(sha, _)| {
            session
                .manifest
                .files
                .iter()
                .any(|f| &f.sha256 == sha && super::manifest::world_of(&f.path).is_some())
        })
        .collect();
    let first = coming.first().cloned();
    console.info(format!(
        "Taking waiting worlds from a computer: {}",
        coming.len()
    ));
    let tell: take::Tell = {
        let (app, device, world) = (app.clone(), pair.computer.clone(), first.clone());
        Arc::new(move |taken: Taken| {
            say(
                &app,
                HomeEvent {
                    instance_id: id,
                    role: "taking",
                    device: device.clone(),
                    world: world.clone(),
                    phase: "running",
                    bytes: taken.bytes,
                    total_bytes: taken.total_bytes,
                },
            );
        })
    };
    let store = root.path().join(take::STORE);
    let sums: Vec<String> = wanted.keys().cloned().collect();
    let result = take::fetch_wanted(session, wanted, &store, &cancel, tell, None).await;
    me.end_taking(run_id);
    // Much may have changed while the files came: the installation removed, its worlds no
    // longer waited for, the data being moved. Its own game may run: a new world folder
    // beside it changes nothing the game reads. If it closes meanwhile, the installation
    // is still held until the worlds are in.
    let hold = state
        .activity()
        .hold_beside_game(OperationKind::Restore, id)
        .ok();
    let dir = root.instance_dir(id);
    let now = FromComputer::load(&dir)
        .filter(|now| hold.is_some() && state.instance(id).is_some() && !now.waiting.is_empty());
    let placed = match (result, &now) {
        (Ok(manifest), Some(_)) => {
            let (store, saves, coming) = (store.clone(), saves.clone(), coming.clone());
            tokio::task::spawn_blocking(move || {
                let none = HashMap::new();
                coming
                    .iter()
                    .all(|w| home::place_world(&manifest, w, &none, &store, &saves.join(w)).is_ok())
            })
            .await
            .unwrap_or(false)
        }
        _ => false,
    };
    if let (true, Some(mut now)) = (placed, now) {
        now.waiting.clear();
        let _ = now.save(&dir);
        // Only these files: the store may hold a half-taken installation.
        for sha in &sums {
            let _ = std::fs::remove_file(store.join(sha));
        }
        console.info("Took waiting worlds from a computer");
        crate::stats::transfer(&state, crate::stats::TransferStep::HomeWorld);
    } else {
        console.info("Taking waiting worlds stopped");
    }
    drop(hold);
    say(
        app,
        HomeEvent {
            instance_id: id,
            role: "taking",
            device: pair.computer.clone(),
            world: first,
            phase: if placed { "done" } else { "failed" },
            bytes: 0,
            total_bytes: 0,
        },
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_not_found_is_marked_by_its_detail() {
        for problem in [
            Problem::NoNetwork,
            Problem::Refused(super::super::wire::Refusal::Secret),
        ] {
            let error = home_error(problem);
            let detail = error
                .safe_details
                .as_ref()
                .and_then(|d| d.get(NOT_FOUND_DETAIL.0))
                .map(ToString::to_string);
            assert_eq!(detail.as_deref(), Some(NOT_FOUND_DETAIL.1));
        }
        let busy = home_error(Problem::Refused(super::super::wire::Refusal::Busy));
        assert!(busy.safe_details.is_none());
    }
}
