//! The windows' side of moving an installation to the phone: one code
//! shown on the computer at a time, one transfer taken on the phone at a time.
//!
//! - On the computer, "To the phone" sums the installation, opens an endpoint
//!   in the home network only (no relay) and answers with the QR code. The
//!   window hears `transfer://give`: waiting, the phone's name when the player
//!   is asked, the bar, and how it ended.
//! - On the phone, the link from the camera connects and waits for the
//!   player on the computer; the list comes back with what the window needs
//!   (worlds, sizes, free space, mods not checked on phones). "Take" brings
//!   the chosen files with `transfer://take` as the bar and makes the
//!   installation.
//! - Logs say fixed words and numbers only.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::{Endpoint, RelayMode, RelayUrl, SecretKey};
use serde::Serialize;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::give::{self, Given, Giving, Phase, Rules};
use super::link::{Link, fresh_secret, home_network};
use super::manifest::{self, Source};
use super::take::{self, Problem, Session, Taken};
use super::{ALPN, wire};
use crate::auth::qr::Qr;
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::state::dto::InstanceSummary;
use crate::storage::paths::InstanceId;
use crate::sync::lock;
use crate::tunnel::endpoint::{Reach, bind_for};
use crate::worlds::joining::PathKind;
use crate::worlds::service::WorldsClient;

/// The computer's window hears this.
pub const GIVE_EVENT: &str = "transfer://give";
/// The phone's window hears this.
pub const TAKE_EVENT: &str = "transfer://take";
/// Folders of installations being put together on the phone.
pub const STAGING_PREFIX: &str = ".taking-";

/// What the computer's window shows of its code.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GiveCode {
    pub qr: Qr,
    /// RFC 3339.
    pub expires_at: String,
    /// The code's link as text, for the phone lab only (a debug build on Android): the
    /// lab's giving phone hands it to the taking phone as a camera would. A release
    /// build never has it, and the window never shows or copies it.
    #[cfg(all(debug_assertions, target_os = "android"))]
    pub lab_link: String,
}

/// The computer's window: where the code is.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GiveEvent {
    /// `waiting`, `asking`, `sending`, then `done`, `declined`, `expired`,
    /// `wrong_secrets`, `dropped` or `stopped`.
    pub phase: &'static str,
    /// The phone's name while the player is asked.
    pub phone: Option<String>,
    pub bytes: u64,
    pub total_bytes: u64,
}

/// A world on the phone's screen.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeWorld {
    pub folder: String,
    pub bytes: u64,
}

/// What the phone's window shows before "Take".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeOffer {
    pub name: String,
    pub computer: Option<String>,
    pub game: String,
    pub loader: Option<crate::loader::LoaderChoice>,
    pub mods: u32,
    /// Bytes of everything but the worlds.
    pub bytes: u64,
    pub worlds: Vec<TakeWorld>,
    pub last_world: Option<String>,
    /// Bytes the phone already has from an earlier try.
    pub held_bytes: u64,
    pub free_bytes: Option<u64>,
    /// Mods with no mark of the phone lab for this game and loader; None
    /// offline or when the catalog did not answer.
    pub unchecked: Option<u32>,
    /// The catalog's mods whose native libraries are only for computers
    /// (stage 7), by title: they will not start on the phone.
    pub pc_only: Vec<String>,
    /// The files come through the relay: worlds past 1 GiB wait for the home
    /// network (stage 7).
    pub relay: bool,
    /// Worlds through the relay at most, in bytes, for the window's hints.
    pub relay_limit: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeEvent {
    pub bytes: u64,
    pub total_bytes: u64,
}

struct GiveRun {
    run: u64,
    cancel: CancelToken,
    answer: Option<oneshot::Sender<bool>>,
}

pub(super) struct TakeRun {
    /// Which run this is: one that ends clears the slot only while it is still its own.
    pub(super) run: u64,
    pub(super) cancel: CancelToken,
    pub(super) endpoint: Endpoint,
    pub(super) session: Option<Session>,
    /// Files the catalog serves, by sum (stage 5).
    pub(super) sources: BTreeMap<String, (url::Url, u64)>,
    /// The files come through the relay (stage 7).
    pub(super) relay: bool,
    /// How the computer is reached again after a lost connection.
    pub(super) way: Option<take::Way>,
    /// "Update from the computer": the installation, what changes, its pair.
    pub(super) update: Option<(InstanceId, super::home::Update, super::pair::FromComputer)>,
}

impl TakeRun {
    fn new(run: u64, cancel: &CancelToken, endpoint: &Endpoint) -> Self {
        Self {
            run,
            cancel: cancel.clone(),
            endpoint: endpoint.clone(),
            session: None,
            sources: BTreeMap::new(),
            relay: false,
            way: None,
            update: None,
        }
    }
}

/// Stops a run taken out of the slot. Safe outside a Tokio runtime ([`Transfers::stop_taking`]).
fn close_taking(run: TakeRun) {
    run.cancel.cancel();
    let endpoint = run.endpoint;
    tauri::async_runtime::spawn(async move { endpoint.close().await });
}

/// Where this computer listens for remembered phones at home (stage 7).
#[derive(Debug, Clone)]
pub struct HomeAt {
    pub key: String,
    pub addrs: Vec<String>,
}

/// The listener for remembered phones, while the launcher is open.
pub(super) struct HomeRun {
    pub(super) at: HomeAt,
}

/// The one code on the computer and the one transfer on the phone.
#[derive(Default)]
pub struct Transfers {
    runs: std::sync::atomic::AtomicU64,
    give: Mutex<Option<GiveRun>>,
    pub(super) take: Mutex<Option<TakeRun>>,
    /// The computer's listener for remembered phones (stage 7).
    pub(super) home: tokio::sync::Mutex<Option<HomeRun>>,
    /// The player's answer to "Take the world from the phone?".
    pub(super) back: Mutex<Option<oneshot::Sender<bool>>>,
    /// What moves at home now, for a window opened half way.
    pub(super) now: Mutex<Option<super::home_app::HomeEvent>>,
}

fn no_home_network() -> LauncherError {
    LauncherError::new(
        ErrorCode::NetworkError,
        "This computer isn’t connected to a home network.",
    )
}

/// This device's name, for the other side's screen.
pub fn device_name() -> String {
    #[cfg(target_os = "android")]
    if let Some(model) = crate::launch::android::phone_model() {
        return model;
    }
    sysinfo::System::host_name()
        .and_then(|n| wire::clean_name(&n, wire::MAX_PHONE_NAME))
        .unwrap_or_else(|| std::env::consts::OS.to_owned())
}

/// An endpoint of `key`: on the home network only, or with our relay too
/// once the worlds service lets the key onto it (stage 6).
async fn endpoint(
    accept: bool,
    key: SecretKey,
    relay: Option<&RelayUrl>,
) -> LauncherResult<Endpoint> {
    let mode = match relay {
        Some(url) => RelayMode::custom([url.clone()]),
        None => RelayMode::Disabled,
    };
    bind_for(Reach::Network(mode), accept.then_some(ALPN), key).await
}

/// Worlds through the relay at most, for one transfer.
pub const MAX_WORLDS_OVER_RELAY: u64 = 1024 * 1024 * 1024;

/// The chosen worlds that wait for the home network on the relay: in the
/// list's order, a world goes now while the worlds before it and itself fit
/// in [`MAX_WORLDS_OVER_RELAY`]; the window counts the same way.
pub fn waiting_on_relay(worlds: &[manifest::World], chosen: &[String]) -> Vec<manifest::World> {
    let mut now = 0u64;
    let mut waiting = Vec::new();
    for world in worlds.iter().filter(|w| chosen.contains(&w.folder)) {
        if now + world.bytes > MAX_WORLDS_OVER_RELAY {
            waiting.push(world.clone());
        } else {
            now += world.bytes;
        }
    }
    waiting
}
/// A path through the relay waits this long for a straight one before taking.
const DIRECT_WAIT: Duration = Duration::from_secs(5);

/// Waits for the worlds service at most this long; without an answer the
/// transfer stays on the home network.
const SERVICE_DEADLINE: Duration = Duration::from_secs(8);
/// The computer keeps its transfer on the relay this often.
const RENEW_EVERY: Duration = Duration::from_secs(30);

/// Puts the computer's key on the relay's list; `None` when there is no
/// launcher account or the service did not answer.
async fn relay_for_giving(
    client: Option<&Arc<WorldsClient>>,
    key: &SecretKey,
) -> Option<(Arc<WorldsClient>, String, RelayUrl)> {
    let client = client?;
    let url = crate::worlds::joining::relay_url().ok()?;
    let lease = timeout(
        SERVICE_DEADLINE,
        client.transfer_start(&key.public().to_string()),
    )
    .await
    .ok()?
    .ok()?;
    Some((Arc::clone(client), lease.id, url))
}

/// Takes the computer's transfer off the relay's list.
async fn end_on_relay(relay: Option<(Arc<WorldsClient>, String, RelayUrl)>) {
    if let Some((client, transfer, _)) = relay {
        let _ = timeout(SERVICE_DEADLINE, client.transfer_end(&transfer)).await;
    }
}

/// The phone's key joins the computer's transfer on the relay; an error, in fixed
/// words for the log, when there is no launcher account, the computer has no transfer
/// there or the service did not answer. A lost answer is asked for once more.
async fn relay_for_taking(
    client: Option<&Arc<WorldsClient>>,
    giver: &iroh::EndpointId,
    key: &SecretKey,
) -> Result<RelayUrl, String> {
    use crate::worlds::service::Problem as Service;
    let client = client.ok_or("no account")?;
    let url = crate::worlds::joining::relay_url().map_err(|_| "no relay")?;
    let (giver, key) = (giver.to_string(), key.public().to_string());
    let join = async {
        match client.transfer_join(&giver, &key).await {
            Err(Service::Network | Service::Server) => {
                tokio::time::sleep(Duration::from_secs(1)).await;
                client.transfer_join(&giver, &key).await
            }
            answer => answer,
        }
    };
    match timeout(SERVICE_DEADLINE, join).await {
        Ok(Ok(())) => Ok(url),
        Ok(Err(problem)) => Err(problem.name()),
        Err(_) => Err("no answer".into()),
    }
}

fn phase_word(phase: Phase) -> &'static str {
    match phase {
        Phase::Waiting => "waiting",
        Phase::Asking => "asking",
        Phase::Sending => "sending",
    }
}

fn given_word(given: Given) -> &'static str {
    match given {
        Given::Done => "done",
        Given::Declined => "declined",
        Given::Expired => "expired",
        Given::WrongSecrets => "wrong_secrets",
        Given::Dropped => "dropped",
        Given::Stopped => "stopped",
    }
}

impl Transfers {
    /// Ends the code shown, if any.
    pub fn stop_giving(&self) {
        if let Some(run) = lock(&self.give).take() {
            run.cancel.cancel();
        }
    }

    /// The player's answer to "Give to the phone …?".
    pub fn answer(&self, yes: bool) {
        if let Some(run) = lock(&self.give).as_mut()
            && let Some(answer) = run.answer.take()
        {
            let _ = answer.send(yes);
        }
    }

    /// Sums the installation and shows a code for it; `emit` hears the rest.
    /// With `client` (a launcher account) the code reaches a phone in
    /// another network too, through our relay.
    pub async fn start_giving(
        self: &Arc<Self>,
        state: &AppState,
        id: InstanceId,
        client: Option<Arc<WorldsClient>>,
        home: Option<HomeAt>,
        emit: Arc<dyn Fn(GiveEvent) + Send + Sync>,
    ) -> LauncherResult<GiveCode> {
        self.stop_giving();
        let cancel = CancelToken::new();
        let run_id = self.runs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        *lock(&self.give) = Some(GiveRun {
            run: run_id,
            cancel: cancel.clone(),
            answer: None,
        });
        let root = state.require_data_root()?;
        let instance = state.require_instance(id)?;
        // Not while its game runs: the files would change as they are summed.
        state.activity().ensure_instance_idle(id)?;
        let console = state.console();
        let computer = device_name();
        let summing = cancel.clone();
        let home_root = root.path().to_path_buf();
        let offer = tokio::task::spawn_blocking(move || {
            manifest::offer(
                &Source {
                    name: &instance.display_name,
                    computer: Some(&computer),
                    game: &instance.version_id,
                    loader: instance.loader.as_ref(),
                    dir: &root.instance_dir(id),
                },
                &summing,
            )
        })
        .await
        .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))??;
        let key = SecretKey::generate();
        let relay = relay_for_giving(client.as_ref(), &key).await;
        let endpoint = match endpoint(true, key, relay.as_ref().map(|(_, _, url)| url)).await {
            Ok(endpoint) => endpoint,
            Err(e) => {
                end_on_relay(relay).await;
                return Err(e);
            }
        };
        let secret = fresh_secret();
        let link = Link {
            key: endpoint.id(),
            addrs: endpoint
                .addr()
                .ip_addrs()
                .copied()
                .filter(|a| home_network(a.ip()))
                .collect(),
            secret,
        };
        if link.addrs.is_empty() {
            endpoint.close().await;
            end_on_relay(relay).await;
            return Err(no_home_network());
        }
        let qr = crate::auth::qr::encode(&link.text())
            .ok_or_else(|| LauncherError::internal("Couldn’t show the code."))?;
        let rules = Rules::default();
        let expires_at = (chrono::Utc::now()
            + chrono::Duration::from_std(rules.wait).unwrap_or_default())
        .to_rfc3339();
        console.info(format!(
            "Showing a code to move an installation to a phone: {} files",
            offer.manifest.files.len()
        ));
        let me = Arc::clone(self);
        let ask: give::Ask = {
            let (me, emit) = (Arc::clone(&me), Arc::clone(&emit));
            Arc::new(move |phone| {
                let (sender, receiver) = oneshot::channel();
                if let Some(run) = lock(&me.give).as_mut() {
                    run.answer = Some(sender);
                }
                emit(GiveEvent {
                    phase: "asking",
                    phone: Some(phone),
                    bytes: 0,
                    total_bytes: 0,
                });
                Box::pin(async move { receiver.await.unwrap_or(false) })
            })
        };
        let tell: give::Tell = {
            let emit = Arc::clone(&emit);
            Arc::new(move |giving: Giving| {
                // The phone's name went with "asking" already.
                if giving.phase != Phase::Asking {
                    emit(GiveEvent {
                        phase: phase_word(giving.phase),
                        phone: None,
                        bytes: giving.bytes,
                        total_bytes: giving.total_bytes,
                    });
                }
            })
        };
        let offer = Arc::new(offer);
        // The phone that takes it remembers this computer by a token (stage 7).
        let token = super::pair::fresh_token();
        let pair = home
            .filter(|h| !h.addrs.is_empty())
            .map(|h| super::pair::PairOffer {
                key: h.key,
                addrs: h.addrs,
                token: token.clone(),
                source: id,
            });
        console.info(if relay.is_some() {
            "The code reaches other networks through the relay"
        } else {
            "The code reaches this home network only"
        });
        tokio::spawn(async move {
            let serving = give::serve_paired(
                &endpoint,
                secret,
                offer,
                pair,
                ask,
                tell,
                cancel.clone(),
                rules,
            );
            let given = match &relay {
                Some((client, transfer, _)) => {
                    tokio::pin!(serving);
                    let mut renew = tokio::time::interval(RENEW_EVERY);
                    renew.tick().await;
                    loop {
                        tokio::select! {
                            given = &mut serving => break given,
                            _ = renew.tick() => {
                                let _ = timeout(SERVICE_DEADLINE, client.transfer_renew(transfer)).await;
                            }
                        }
                    }
                }
                None => serving.await,
            };
            endpoint.close().await;
            end_on_relay(relay).await;
            let (given, paired) = given;
            if let (Given::Done, Some(phone), Some(token)) =
                (given, paired, super::pair::token_of(&token))
            {
                let mut phones = super::pair::Phones::load(&home_root);
                phones.remember(id, &phone, &token);
                let _ = phones.save(&home_root);
            }
            // A run a newer code replaced ends quietly: its end would read as the new one's.
            let mut run = lock(&me.give);
            if run.as_ref().is_some_and(|r| r.run == run_id) {
                *run = None;
                drop(run);
                emit(GiveEvent {
                    phase: given_word(given),
                    phone: None,
                    bytes: 0,
                    total_bytes: 0,
                });
            }
        });
        Ok(GiveCode {
            qr,
            expires_at,
            #[cfg(all(debug_assertions, target_os = "android"))]
            lab_link: link.text(),
        })
    }

    /// Ends what the phone was taking; what came stays in the store.
    ///
    /// Safe from any thread: the sync command `transfer_take_stop` runs on
    /// Android's IPC thread, outside any Tokio runtime, where `tokio::spawn`
    /// panics and the panic aborts the app across JNI.
    pub fn stop_taking(&self) {
        let run = lock(&self.take).take();
        if let Some(run) = run {
            close_taking(run);
        }
    }

    /// Puts a new run in the taking slot, in place of any other, and says its number.
    pub(super) fn begin_taking(&self, cancel: &CancelToken, endpoint: &Endpoint) -> u64 {
        let run = self.runs.fetch_add(1, Ordering::Relaxed);
        *lock(&self.take) = Some(TakeRun::new(run, cancel, endpoint));
        run
    }

    /// [`Transfers::begin_taking`] only while no other run is in the slot: the phone's own
    /// tries in the background never stop what the player started.
    pub(super) fn begin_taking_if_free(
        &self,
        cancel: &CancelToken,
        endpoint: &Endpoint,
    ) -> Option<u64> {
        let mut slot = lock(&self.take);
        if slot.is_some() {
            return None;
        }
        let run = self.runs.fetch_add(1, Ordering::Relaxed);
        *slot = Some(TakeRun::new(run, cancel, endpoint));
        Some(run)
    }

    /// Ends run `run` while it is still the one in the slot; a newer run stays.
    pub(super) fn end_taking(&self, run: u64) {
        let ended = {
            let mut slot = lock(&self.take);
            if slot.as_ref().is_some_and(|r| r.run == run) {
                slot.take()
            } else {
                None
            }
        };
        if let Some(ended) = ended {
            close_taking(ended);
        }
    }

    /// Connects to the computer of `text` (the link, or what follows its `#`)
    /// and waits until its player says "Give".
    pub async fn open_link(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        client: Option<Arc<WorldsClient>>,
        text: &str,
    ) -> LauncherResult<TakeOffer> {
        self.stop_taking();
        let link = Link::parse(text)
            .or_else(|| Link::parse_fragment(text))
            .ok_or_else(|| {
                LauncherError::invalid_input(
                    "This code has expired. Show a new one on the computer.",
                )
            })?;
        let root = state.require_data_root()?;
        let key = SecretKey::generate();
        let relay = if crate::mods::online(state).is_ok() {
            relay_for_taking(client.as_ref(), &link.key, &key).await
        } else {
            Err("offline mode".into())
        };
        let endpoint = endpoint(false, key, relay.as_ref().ok()).await?;
        let cancel = CancelToken::new();
        let run_id = self.begin_taking(&cancel, &endpoint);
        let console = state.console();
        console.info(match &relay {
            Ok(_) => "Asking a computer for an installation, through the relay too".to_owned(),
            Err(why) => {
                format!("Asking a computer for an installation, on this network only: {why}")
            }
        });
        let relay = relay.ok();
        let name = device_name();
        let session = tokio::select! {
            () = cancel.cancelled() => Err(Problem::Stopped),
            session = take::connect(&endpoint, &link, relay.as_ref(), &name) => session,
        };
        let session = match session {
            Ok(session) => session,
            Err(problem) => {
                self.end_taking(run_id);
                endpoint.close().await;
                console.info(format!(
                    "Taking from a computer did not start: {}",
                    word(problem)
                ));
                return Err(problem.error());
            }
        };
        // Through the relay the worlds' bytes go too, so big ones wait for
        // the same Wi-Fi; a straight path often comes a moment later.
        let relay_path = match relay {
            Some(_) => {
                let waited = tokio::time::Instant::now() + DIRECT_WAIT;
                let mut path = session.path();
                while path != Some(PathKind::Direct) && tokio::time::Instant::now() < waited {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    path = session.path();
                }
                path == Some(PathKind::Relay)
            }
            None => false,
        };
        let manifest = &session.manifest;
        let store = root.path().join(take::STORE);
        take::prune(&store, take::STORE_KEEP);
        let worlds = manifest.worlds();
        let world_bytes: u64 = worlds.iter().map(|w| w.bytes).sum();
        let total: u64 = manifest.files.iter().map(|f| f.size).sum();
        let held = take::held(
            &store,
            &take::wanted(
                manifest,
                &worlds.iter().map(|w| w.folder.clone()).collect::<Vec<_>>(),
            ),
        );
        let phone_marks = if crate::mods::online(state).is_ok() {
            tokio::time::timeout(Duration::from_secs(10), phone_marks(mods, manifest))
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        let offer = TakeOffer {
            name: manifest.name.clone(),
            computer: manifest.computer.clone(),
            game: manifest.game.clone(),
            loader: manifest.loader.clone(),
            mods: manifest.mods(),
            bytes: total.saturating_sub(world_bytes),
            worlds: worlds
                .iter()
                .map(|w| TakeWorld {
                    folder: w.folder.clone(),
                    bytes: w.bytes,
                })
                .collect(),
            last_world: manifest.last_world.clone(),
            held_bytes: held,
            free_bytes: crate::download::available_space(&root.instances_dir())
                .or_else(|| crate::download::available_space(root.path())),
            unchecked: phone_marks.as_ref().and_then(|m| m.unchecked),
            pc_only: phone_marks
                .as_ref()
                .map(|m| m.pc_only.clone())
                .unwrap_or_default(),
            relay: relay_path,
            relay_limit: MAX_WORLDS_OVER_RELAY,
        };
        match lock(&self.take).as_mut() {
            Some(run) if run.run == run_id && !run.cancel.is_cancelled() => {
                run.session = Some(session);
                run.sources = phone_marks.map(|m| m.sources).unwrap_or_default();
                run.relay = relay_path;
                run.way = Some(take::Way {
                    endpoint,
                    link,
                    relay,
                    phone: name,
                });
            }
            _ => return Err(Problem::Stopped.error()),
        }
        Ok(offer)
    }

    /// Takes the installation with the chosen worlds and makes it.
    pub async fn take(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        worlds: Vec<String>,
        emit: Arc<dyn Fn(TakeEvent) + Send + Sync>,
    ) -> LauncherResult<InstanceSummary> {
        let (run_id, session, cancel, sources, relay, way) = {
            let mut run = lock(&self.take);
            let run = run.as_mut().ok_or_else(gone)?;
            (
                run.run,
                run.session.take().ok_or_else(gone)?,
                run.cancel.clone(),
                std::mem::take(&mut run.sources),
                run.relay,
                run.way.take().ok_or_else(gone)?,
            )
        };
        let root = state.require_data_root()?;
        let console = state.console();
        let store = root.path().join(take::STORE);
        // Worlds past the relay's share wait for the home network, when the
        // computer gave a pair to find it there; otherwise they do not move.
        let waiting = if relay {
            waiting_on_relay(&session.manifest.worlds(), &worlds)
        } else {
            Vec::new()
        };
        if !waiting.is_empty() && session.pair.is_none() {
            console.info("Taking from a computer waits: worlds too big for the relay");
            self.end_taking(run_id);
            return Err(LauncherError::new(
                ErrorCode::NetworkError,
                "Worlds bigger than 1 GB can only be moved if your phone and computer are on the same Wi-Fi. Untick the world, or connect to the same Wi-Fi and scan the code again.",
            ));
        }
        let worlds: Vec<String> = worlds
            .into_iter()
            .filter(|w| !waiting.iter().any(|x| &x.folder == w))
            .collect();
        let path = if relay {
            Some(PathKind::Relay)
        } else {
            session.path()
        };
        let straight = path == Some(PathKind::Direct);
        console.info(if straight {
            "Taking from a computer straight"
        } else {
            "Taking from a computer through the relay"
        });
        crate::stats::transfer(
            state,
            if straight {
                crate::stats::TransferStep::Direct
            } else {
                crate::stats::TransferStep::Relay
            },
        );
        let wanted: u64 = take::wanted(&session.manifest, &worlds).values().sum();
        crate::worlds::safety::ensure_space(&root.instances_dir(), wanted)?;
        let tell: take::Tell = Arc::new(move |taken: Taken| {
            emit(TakeEvent {
                bytes: taken.bytes,
                total_bytes: taken.total_bytes,
            });
        });
        console.info(format!(
            "Taking an installation from a computer: {}",
            crate::state::mib(wanted)
        ));
        let pair = session.pair.clone();
        // Worlds too big for the relay never go on through it after a lost connection.
        let way = if relay || waiting_on_relay(&session.manifest.worlds(), &worlds).is_empty() {
            way
        } else {
            take::Way { relay: None, ..way }
        };
        let list = session.manifest.clone();
        let mut connections = 0;
        let catalog = || {
            connections += 1;
            if connections > 1 {
                console.info("Taking from a computer goes on over a new connection");
            }
            crate::mods::online(state).ok()?;
            elsewhere(mods, &root, &list, &worlds, sources.clone(), &cancel)
        };
        let taken = take::fetch_lasting(
            session,
            &way,
            &worlds,
            &store,
            &cancel,
            tell,
            catalog,
            give::COMEBACK,
        )
        .await;
        let manifest = match taken {
            Ok(manifest) => manifest,
            Err(problem) => {
                console.info(format!("Taking from a computer stopped: {}", word(problem)));
                self.end_taking(run_id);
                return Err(problem.error());
            }
        };
        self.end_taking(run_id);
        let harmful = if crate::mods::online(state).is_ok() {
            mods.harmful()
                .await
                .map(|h| (*h).clone())
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        let staging = root
            .instances_dir()
            .join(format!("{STAGING_PREFIX}{}", uuid::Uuid::new_v4()));
        let made = {
            let (staging, store, manifest) = (staging.clone(), store.clone(), manifest.clone());
            let pair = pair.and_then(|offer| {
                super::pair::FromComputer::new(
                    &offer,
                    manifest.computer.as_deref(),
                    manifest
                        .files
                        .iter()
                        .filter(|f| !f.path.starts_with("saves/"))
                        .cloned()
                        .collect(),
                    waiting
                        .iter()
                        .map(|w| super::pair::Waiting {
                            folder: w.folder.clone(),
                            bytes: w.bytes,
                        })
                        .collect(),
                )
            });
            tokio::task::spawn_blocking(move || {
                take::assemble(&manifest, &worlds, &store, &staging, &harmful)?;
                // The phone remembers its computer with the installation.
                if let Some(pair) = pair {
                    let _ = pair.save(&staging);
                }
                Ok(())
            })
            .await
            .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?
        }
        .and_then(|()| {
            state.add_taken(
                &manifest.name,
                &manifest.game,
                manifest.loader.clone(),
                manifest.mods(),
                &staging,
            )
        });
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&staging);
        } else {
            // What is left in the store came for this installation only.
            let _ = std::fs::remove_dir_all(&store);
            console.info("Took an installation from a computer");
        }
        made
    }
}

/// The download from the catalog's storage of the files it serves of
/// `worlds`' choice, into the store by sum (stage 5).
fn elsewhere(
    mods: &crate::mods::Mods,
    root: &crate::storage::paths::DataRoot,
    manifest: &manifest::Manifest,
    worlds: &[String],
    sources: BTreeMap<String, (url::Url, u64)>,
    cancel: &CancelToken,
) -> Option<take::Elsewhere> {
    use crate::download::{Digest, DownloadRequest};
    let wanted = take::wanted(manifest, worlds);
    let requests: Vec<DownloadRequest> = sources
        .into_iter()
        .filter(|(sha, (_, size))| wanted.get(sha) == Some(size))
        // What an earlier connection's download brought is there already.
        .filter(|(sha, _)| !root.path().join(take::STORE).join(sha).is_file())
        .filter_map(|(sha, (url, size))| {
            Some(DownloadRequest {
                source: crate::net::SourcePolicy::ModsCatalog,
                url,
                path: format!("{}/{sha}", take::STORE),
                size,
                digest: Digest::Sha256(crate::storage::paths::Sha256::parse(&sha).ok()?),
                label: None,
            })
        })
        .collect();
    if requests.is_empty() {
        return None;
    }
    let sums = requests
        .iter()
        .filter_map(|r| Some((r.path.rsplit('/').next()?.to_owned(), r.size)))
        .collect();
    let executor = mods.content.executor(root);
    let cancel = cancel.clone();
    Some(take::Elsewhere {
        sums,
        run: Box::new(move |have| {
            Box::pin(async move {
                let sink = Counted {
                    have,
                    seen: AtomicU64::new(0),
                };
                // What does not come stays missing and is taken from the computer.
                let _ = executor
                    .run(uuid::Uuid::new_v4(), requests, &cancel, &sink)
                    .await;
            })
        }),
    })
}

/// Adds what the download brings to the take's count.
struct Counted {
    have: Arc<AtomicU64>,
    seen: AtomicU64,
}

impl crate::download::ProgressSink for Counted {
    fn progress(&self, progress: &crate::download::DownloadProgress) {
        let before = self
            .seen
            .fetch_max(progress.downloaded_bytes, Ordering::Relaxed);
        if progress.downloaded_bytes > before {
            self.have
                .fetch_add(progress.downloaded_bytes - before, Ordering::Relaxed);
        }
    }
}

fn gone() -> LauncherError {
    LauncherError::invalid_input("This code has expired. Show a new one on the computer.")
}

/// A fixed word for the log.
fn word(problem: Problem) -> &'static str {
    match problem {
        Problem::NoNetwork => "not reached",
        Problem::Refused(_) => "refused",
        Problem::BadList => "list refused",
        Problem::BadFile => "file refused",
        Problem::Dropped => "the computer hung up",
        Problem::Lost => "connection lost",
        Problem::Disk => "disk",
        Problem::Stopped => "stopped",
    }
}

#[derive(Default)]
struct PhoneMarks {
    /// Mods without a mark of the phone lab for its game and loader; none
    /// without a loader.
    unchecked: Option<u32>,
    /// Those whose native libraries are only for computers, by title.
    pc_only: Vec<String>,
    /// Files the catalog serves, by sum: where, and their size (stage 5).
    sources: BTreeMap<String, (url::Url, u64)>,
}

/// Files named in the offer as for computers only, at most.
const MAX_PC_ONLY: usize = 20;
/// Files and versions asked of the catalog at most.
const MAX_LOOKED_UP: usize = 1000;
const MAX_VERSIONS: usize = 300;

/// Whether the catalog may serve a file of this path: mods, resource packs
/// and shaders, never a world's or the player's own folders.
fn catalog_kind(path: &str) -> bool {
    path.starts_with("mods/")
        || path.starts_with("resourcepacks/")
        || path.starts_with("shaderpacks/")
}

/// What the catalog says of the list's files: the mods without a mark of the
/// phone lab for its game and loader, those for computers only (stage
/// 7), and where it serves the files it keeps (stage 5).
async fn phone_marks(
    mods: &crate::mods::Mods,
    manifest: &manifest::Manifest,
) -> Option<PhoneMarks> {
    use crate::mods::Catalog as _;
    use crate::mods::content::{Target, phone_checked};
    let files: Vec<&manifest::FileEntry> = manifest
        .files
        .iter()
        .filter(|f| catalog_kind(&f.path))
        .take(MAX_LOOKED_UP)
        .collect();
    let jar = |f: &manifest::FileEntry| f.path.starts_with("mods/") && f.path.ends_with(".jar");
    let target = manifest.loader.as_ref().map(|loader| Target {
        game: manifest.game.clone(),
        loader: Some(loader.kind),
        loader_version: Some(loader.version.clone()),
    });
    // Each version: what to call it (the project's title, else its file's
    // name) and whether a jar of the list is of it.
    let mut versions: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for chunk in files.chunks(200) {
        let shas: Vec<String> = chunk.iter().map(|f| f.sha256.clone()).collect();
        for found in mods.client.lookup(&shas).await.ok()? {
            let Some(file) = chunk.iter().find(|f| f.sha256 == found.hash) else {
                continue;
            };
            let name = found.title.unwrap_or_else(|| {
                file.path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&file.path)
                    .to_owned()
            });
            let entry = versions.entry(found.version_id).or_insert((name, false));
            entry.1 |= jar(file);
        }
    }
    let sizes: HashMap<&str, u64> = files.iter().map(|f| (f.sha256.as_str(), f.size)).collect();
    let mut marks = PhoneMarks::default();
    let mut checked = 0u32;
    for (id, (name, of_jar)) in versions.iter().take(MAX_VERSIONS) {
        let version = mods.client.version(id).await.ok()?;
        for file in &version.files {
            let (Some(sha), Some(url)) = (file.sha256.as_deref(), file.url.as_deref()) else {
                continue;
            };
            if file.held || sizes.get(sha) != Some(&file.size) {
                continue;
            }
            if let Some(url) = crate::mods::our_file(url, sha) {
                marks.sources.insert(sha.to_owned(), (url, file.size));
            }
        }
        let Some(target) = target.as_ref().filter(|_| *of_jar) else {
            continue;
        };
        if phone_checked(std::slice::from_ref(&version), target).is_some() {
            checked += 1;
        } else if !version.pc_only.is_empty()
            && marks.pc_only.len() < MAX_PC_ONLY
            && !name.is_empty()
        {
            marks.pc_only.push(name.clone());
        }
    }
    if target.is_some() {
        let total = u32::try_from(files.iter().filter(|f| jar(f)).count()).unwrap_or(u32::MAX);
        marks.unchecked = Some(total.saturating_sub(checked));
    }
    Some(marks)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Stop press reaches `stop_taking` on a thread without a Tokio
    /// runtime (Android's IPC thread); it must not panic there.
    #[test]
    fn stop_taking_works_outside_a_runtime() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let endpoint = runtime
            .block_on(bind_for(Reach::Loopback, None, SecretKey::generate()))
            .unwrap();
        let transfers = Transfers::default();
        let cancel = CancelToken::new();
        transfers.begin_taking(&cancel, &endpoint);
        assert!(tokio::runtime::Handle::try_current().is_err());
        transfers.stop_taking();
        assert!(cancel.is_cancelled());
        assert!(lock(&transfers.take).is_none());
        // A second press finds nothing to stop.
        transfers.stop_taking();
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(10), async {
                while !endpoint.is_closed() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("the endpoint closes");
        });
    }

    /// A transfer that ends leaves a newer one running, and the phone's own tries in the
    /// background never take the slot from one the player started.
    #[test]
    fn an_ended_run_leaves_a_newer_one() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let bind = || {
            runtime
                .block_on(bind_for(Reach::Loopback, None, SecretKey::generate()))
                .unwrap()
        };
        let (first, second) = (bind(), bind());
        let transfers = Transfers::default();
        let (older, newer) = (CancelToken::new(), CancelToken::new());
        let older_run = transfers.begin_taking(&older, &first);
        let newer_run = transfers.begin_taking(&newer, &second);
        transfers.end_taking(older_run);
        assert!(!newer.is_cancelled());
        assert_eq!(
            lock(&transfers.take).as_ref().map(|r| r.run),
            Some(newer_run)
        );

        let background = CancelToken::new();
        assert_eq!(transfers.begin_taking_if_free(&background, &first), None);
        assert_eq!(
            lock(&transfers.take).as_ref().map(|r| r.run),
            Some(newer_run)
        );

        transfers.end_taking(newer_run);
        assert!(newer.is_cancelled());
        assert!(lock(&transfers.take).is_none());
        let run = transfers.begin_taking_if_free(&background, &first);
        assert!(run.is_some());
        transfers.end_taking(run.unwrap());
        assert!(background.is_cancelled());
    }
}
