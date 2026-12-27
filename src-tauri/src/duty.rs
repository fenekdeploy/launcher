//! A world kept open ("Keep the world open") on the host's computer:
//!
//! - the computer does not sleep while someone plays in it, unless it runs on
//!   battery ([`keep_awake`]); the screen still dims and locks as usual;
//! - a server that crashed or froze starts again, at most [`RESTARTS`] times an
//! hour, for every hosted world, with its room kept open;
//!   then the world stays closed and the owner is told why;
//! - every [`BACKUP_EVERY`] while friends play the world is backed up with the
//!   server's saves held (`save-off`, `save-all flush`, `save-on`), kept among
//!   their own kind (`safety::KEEP_WHILE_PLAYING`).
//!
//! - an empty world sleeps after [`SLEEP_AFTER`]: its server saves, backs up
//!   and stops, and this computer stands by for it at worlds.lapi.sh
//!   ([`STANDBY_EVERY`]); a member's "Join" wakes it, heard at once over the
//!   service's live connection, and the owner is told who woke it.
//!
//! A world kept open is never closed for being empty with the window closed
//! (`tray::watch_empty_world`): it sleeps instead.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::Notify;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::signed_data::tuning::Knob;
use crate::state::AppState;
use crate::stats::Duty;
use crate::sync::lock;
use crate::worlds::app::{DutyLook, RestartWhy, Worlds};
use crate::worlds::service::{Problem, Wake, Woken};

/// How often the hosted world is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// Restarts after a crash or hang allowed within [`RESTART_WINDOW`], for every
/// hosted world.
pub const RESTARTS: Knob = Knob {
    name: "worldRestartsPerHour",
    built_in: 3,
    min: 1,
    max: 5,
};
/// How long the room waits for its restarted server.
pub const RESTART_HOLD: Knob = Knob {
    name: "worldRestartHoldSeconds",
    built_in: 300,
    min: 60,
    max: 600,
};
/// A ready server silent this long that does not answer a ping is frozen.
pub const HANG_AFTER: Knob = Knob {
    name: "worldHangSeconds",
    built_in: 120,
    min: 60,
    max: 600,
};
const RESTART_WINDOW: Duration = Duration::from_secs(60 * 60);
/// A crashed world that cannot start because its backup still runs is tried
/// again this many times, this far apart.
const START_TRIES: usize = 6;
const START_APART: Duration = Duration::from_secs(5);
/// How often a world kept open is backed up while friends play.
pub const BACKUP_EVERY: Duration = Duration::from_secs(2 * 60 * 60);

/// An empty world kept open sleeps after this long.
pub const SLEEP_AFTER: Duration = Duration::from_secs(10 * 60);
/// How often this computer renews its standby (the service's lease is 150 s).
const STANDBY_EVERY: Duration = Duration::from_secs(60);
/// How often the owner's rooms are looked through for the world to stand by
/// for, besides when a world's switch changes.
const ROOMS_EVERY: Duration = Duration::from_secs(10 * 60);
/// After the server crashed too often, the world stands by again this much
/// later, so friends do not wake it into the same crash.
const REST_AFTER_CRASHES: Duration = RESTART_WINDOW;

/// What the system's list of sleep requests shows (Linux), in the player's language.
fn why_awake(language: &str) -> &'static str {
    crate::i18n::t(language, "tray.whyAwake")
}

/// The restarts of the last hour.
#[derive(Debug, Default)]
pub struct Restarts(VecDeque<Instant>);

impl Restarts {
    /// Whether one more of `most` restarts fits at `now`; counted when it does.
    pub fn allow(&mut self, now: Instant, most: usize) -> bool {
        self.forget(now);
        if self.0.len() >= most {
            return false;
        }
        self.0.push_back(now);
        true
    }

    /// When the first restart within the hour before `now` was, on the
    /// wall clock; `now` itself with none.
    pub fn first_wall(&mut self, now: Instant) -> chrono::DateTime<chrono::Utc> {
        self.forget(now);
        let ago = self
            .0
            .front()
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(*at));
        chrono::Utc::now() - chrono::Duration::from_std(ago).unwrap_or_default()
    }

    /// The restarts within the hour before `now`.
    pub fn count(&mut self, now: Instant) -> usize {
        self.forget(now);
        self.0.len()
    }

    fn forget(&mut self, now: Instant) {
        while self
            .0
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RESTART_WINDOW)
        {
            self.0.pop_front();
        }
    }
}

/// When the next backup while it plays is due: [`BACKUP_EVERY`] after the
/// server's run started or the last such backup, once someone played since.
#[derive(Debug)]
pub struct BackupClock {
    run: String,
    since: Instant,
    played: bool,
}

impl BackupClock {
    pub fn new(run: &str, now: Instant) -> Self {
        Self {
            run: run.to_owned(),
            since: now,
            played: false,
        }
    }

    /// Whether a backup is due at `now` with `players` in the world of `run`.
    pub fn due(&mut self, run: &str, now: Instant, players: usize) -> bool {
        if self.run != run {
            *self = Self::new(run, now);
        }
        if players > 0 {
            self.played = true;
        }
        self.played && now.saturating_duration_since(self.since) >= BACKUP_EVERY
    }

    /// A backup was tried at `now`: the next one counts from here.
    pub fn tried(&mut self, now: Instant, players: usize) {
        self.since = now;
        self.played = players > 0;
    }
}

/// Whether the computer should stay awake for the world as `look` sees it.
pub fn wants_awake(look: &DutyLook, on_battery: Option<bool>) -> bool {
    look.keep_open && look.open && look.players > 0 && on_battery != Some(true)
}

/// What the tray and the commands see of the world kept open, and how they
/// reach the watch.
#[derive(Default)]
pub struct DutyState {
    standing: Mutex<Option<Standing>>,
    /// A world's switch changed: the owner's rooms are looked through now.
    nudge: Notify,
    /// The service asked to wake the world stood by for: renew now.
    woke: Notify,
    /// The launcher quits: the watch starts nothing more.
    quitting: std::sync::atomic::AtomicBool,
}

/// The sleeping world this computer stands by for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub room: String,
    pub name: String,
}

impl DutyState {
    pub fn standing(&self) -> Option<Standing> {
        lock(&self.standing).clone()
    }

    fn set_standing(&self, standing: Option<Standing>) {
        *lock(&self.standing) = standing;
    }
}

/// The launcher quits: the watch stops (no restart races the world's stop) and
/// the sleeping world stood by for is no longer shown as reachable here.
pub async fn quit<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<Arc<DutyState>>() else {
        return;
    };
    state
        .quitting
        .store(true, std::sync::atomic::Ordering::SeqCst);
    state.nudge.notify_one();
    let standing = lock(&state.standing).take();
    let (Some(standing), Some(worlds)) = (standing, app.try_state::<Arc<Worlds>>()) else {
        return;
    };
    let _ = tokio::time::timeout(
        Duration::from_secs(3),
        worlds.client.end_standby(&standing.room),
    )
    .await;
}

/// A world's "Keep the world open" changed: the watch looks at once.
pub fn nudge<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<Arc<DutyState>>() {
        state.nudge.notify_one();
    }
}

/// When an empty world kept open goes to sleep: [`SLEEP_AFTER`] after it was
/// first seen empty, counted again whenever someone is in it.
#[derive(Debug, Default)]
pub struct Emptiness {
    since: Option<(String, Instant)>,
}

impl Emptiness {
    /// Whether the world of `run` should sleep at `now` with `players`.
    pub fn sleep(&mut self, run: &str, now: Instant, players: usize) -> bool {
        if players > 0 {
            self.since = None;
            return false;
        }
        match &self.since {
            Some((seen, since)) if seen == run => {
                now.saturating_duration_since(*since) >= SLEEP_AFTER
            }
            _ => {
                self.since = Some((run.to_owned(), now));
                false
            }
        }
    }
}

/// What the standby part of the watch keeps between looks.
#[derive(Default)]
struct Standby {
    /// The room to stand by for and its world's name, as last chosen.
    target: Option<Standing>,
    /// When the owner's rooms were last looked through.
    chosen: Option<Instant>,
    /// When the standby was last renewed.
    renewed: Option<Instant>,
    /// The live connection that hears asks to wake, while standing by.
    listening: Option<tokio::sync::watch::Sender<()>>,
    /// A room whose world crashed too often, not stood by for until then.
    resting: Option<(String, Instant)>,
    /// A wake being answered: its room, and when the member asked (service
    /// time), until the world opens.
    waking: Option<(String, i64)>,
    /// When the last ask answered was made: the service shows an ask until
    /// the world opens, and one that could not be answered is not tried again.
    answered: Option<i64>,
    /// Consecutive failures reading the owner's rooms; drives exponential backoff.
    failures: u32,
    /// Earliest instant to retry reading rooms after an error.
    retry_after: Option<Instant>,
    /// Standbys the service refused in a row (not a network or server
    /// failure); drives the same backoff, and ends with one it takes.
    refused: u32,
}

/// Exponential backoff for standby room lookups after transient errors:
/// 30s → 60s → 120s → 240s → 480s → capped at 600s (10 min).
fn standby_backoff(failures: u32) -> Duration {
    const BASE_SECS: u64 = 30;
    const MAX_SECS: u64 = 600;
    let shift = failures.saturating_sub(1).min(5);
    Duration::from_secs((BASE_SECS.saturating_mul(1u64 << shift)).min(MAX_SECS))
}

/// Looks after a world kept open for as long as the launcher runs.
pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    let state = Arc::new(DutyState::default());
    app.manage(Arc::clone(&state));
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut awake: Option<keep_awake::Awake> = None;
        let mut restarts = Restarts::default();
        let mut clock: Option<BackupClock> = None;
        let mut empty = Emptiness::default();
        let mut handled: Option<String> = None;
        let mut standby = Standby::default();
        loop {
            tokio::select! {
                () = tokio::time::sleep(LOOK_EVERY) => {}
                () = state.nudge.notified() => {
                    standby.chosen = None;
                    standby.renewed = None;
                    standby.failures = 0;
                    standby.retry_after = None;
                }
                () = state.woke.notified() => standby.renewed = None,
            }
            if state.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let Some(worlds) = handle.try_state::<Arc<Worlds>>().map(|w| Arc::clone(&w)) else {
                continue;
            };
            let now = Instant::now();
            let Some(look) = worlds.duty_look() else {
                awake = None;
                clock = None;
                stand_by(&handle, &state, &worlds, &mut standby, now).await;
                continue;
            };
            // The owner's room shows how the server keeps up.
            worlds.look_at_health().await;
            // Hosting: the service no longer shows it asleep. Another room
            // hosted here leaves the one stood by for: the service is told.
            if standby.target.is_some() || standby.listening.is_some() {
                if let Some(old) = standby.target.take_if(|t| t.room != look.room) {
                    let _ = worlds.client.end_standby(&old.room).await;
                    standby.chosen = None;
                    standby.renewed = None;
                }
                stop_standing(&state, &mut standby);
            }
            // Every hosted world starts again after a crash or a freeze.
            let why = if look.crashed && handled.as_deref() != Some(look.run.as_str()) {
                Some(RestartWhy::Crashed)
            } else if look.open && worlds.hung(Duration::from_secs(HANG_AFTER.get())).await {
                Some(RestartWhy::Hung)
            } else {
                None
            };
            if let Some(why) = why {
                handled = Some(look.run.clone());
                awake = None;
                if look.room_open || look.keep_open {
                    restart(
                        &handle,
                        &worlds,
                        &mut restarts,
                        &mut standby,
                        &look,
                        why,
                        now,
                    )
                    .await;
                }
                continue;
            }
            // A world kept open whose server gave up, or did not start again, stands
            // by once its hour of rest is over, so a member can wake it.
            if look.keep_open
                && !look.open
                && handled.as_deref() == Some(look.run.as_str())
                && standby
                    .resting
                    .as_ref()
                    .is_none_or(|(room, until)| *room != look.room || now >= *until)
            {
                standby.resting = None;
                awake = None;
                clock = None;
                worlds.let_go_of_ended().await;
                continue;
            }
            if !look.keep_open {
                awake = None;
                clock = None;
                standby.waking = None;
                continue;
            }
            if look.open
                && let Some((_, asked)) = standby.waking.take_if(|(room, _)| *room == look.room)
            {
                let took = chrono::Utc::now().timestamp().saturating_sub(asked).max(0);
                crate::stats::duty_wake_time(
                    &handle.state::<AppState>(),
                    u64::try_from(took).unwrap_or(0),
                );
            }
            let battery = if look.open && look.players > 0 {
                tokio::task::spawn_blocking(keep_awake::on_battery)
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            if !wants_awake(&look, battery) {
                awake = None;
            } else if awake.is_none() {
                let why = why_awake(handle.state::<AppState>().settings().language.as_str());
                awake = tokio::task::spawn_blocking(move || {
                    keep_awake::Awake::hold(crate::tray::NAME, why)
                })
                .await
                .ok()
                .flatten();
            }
            let clock = clock.get_or_insert_with(|| BackupClock::new(&look.run, now));
            if look.open && clock.due(&look.run, now, look.players) {
                clock.tried(now, look.players);
                if worlds.back_up_while_hosting().await.unwrap_or(false) {
                    crate::stats::duty(&handle.state::<AppState>(), Duty::Backup);
                }
            }
            if look.open && empty.sleep(&look.run, now, look.players) {
                // Saved, backed up after play and stopped; it stands by next.
                empty = Emptiness::default();
                awake = None;
                worlds.stop_hosting().await;
                crate::stats::duty(&handle.state::<AppState>(), Duty::Slept);
                continue;
            }
        }
    });
}

/// The hosted world's server crashed or froze: it starts again with
/// its room kept open, unless it did so [`RESTARTS`] times within the hour.
/// A world kept open whose room already ended starts a new one.
async fn restart<R: Runtime>(
    app: &AppHandle<R>,
    worlds: &Arc<Worlds>,
    restarts: &mut Restarts,
    standby: &mut Standby,
    look: &DutyLook,
    why: RestartWhy,
    now: Instant,
) {
    let state = app.state::<AppState>();
    let most = usize::try_from(RESTARTS.get()).unwrap_or(3);
    if why == RestartWhy::Hung {
        crate::stats::duty(&state, Duty::Hung);
    }
    if !restarts.allow(now, most) {
        let first = restarts.first_wall(now);
        worlds
            .give_up(u32::try_from(most).unwrap_or(3), first)
            .await;
        if look.keep_open {
            standby.resting = Some((look.room.clone(), now + REST_AFTER_CRASHES));
        }
        crate::stats::duty(&state, Duty::GaveUp);
        let cause = worlds.crash_mod();
        tell(app, &look.room, &look.name, Told::GaveUp(cause.as_deref()));
        return;
    }
    let count = u32::try_from(restarts.count(now)).unwrap_or(u32::MAX);
    let started = if look.room_open {
        let hold = Duration::from_secs(RESTART_HOLD.get());
        let limit = u32::try_from(most).unwrap_or(3);
        worlds
            .restart_hosted(&state, why, count, limit, hold)
            .await
            .is_ok()
    } else {
        start_again(app, worlds, &look.room).await
    };
    if started {
        crate::stats::duty(&state, Duty::Restarted);
    } else {
        if look.keep_open {
            standby.resting = Some((look.room.clone(), now + REST_AFTER_CRASHES));
        }
        tell(app, &look.room, &look.name, Told::NotStarted);
    }
}

/// With no world hosted here: stands by for the owner's world kept open, and
/// opens it when a member asks.
async fn stand_by<R: Runtime>(
    app: &AppHandle<R>,
    state: &Arc<DutyState>,
    worlds: &Arc<Worlds>,
    standby: &mut Standby,
    now: Instant,
) {
    if worlds.busy() {
        // Playing in a friend's world or changing one: nothing to wake here, and
        // the service stops showing the world asleep.
        if let Some(old) = standby.target.take() {
            let _ = worlds.client.end_standby(&old.room).await;
            standby.chosen = None;
            standby.renewed = None;
        }
        stop_standing(state, standby);
        standby.waking = None;
        return;
    }
    let app_state = app.state::<AppState>();
    if app_state.accounts_file().launcher_account.is_none() || !worlds.has_kept_open() {
        // Signed out or no keep-open world on this computer: never poll rooms or keyring.
        standby.target = None;
        standby.chosen = None;
        standby.failures = 0;
        standby.retry_after = None;
        stop_standing(state, standby);
        return;
    }
    if app_state.network() == crate::state::dto::NetworkStatus::Offline {
        return;
    }
    if standby
        .resting
        .as_ref()
        .is_some_and(|(_, until)| now >= *until)
    {
        standby.resting = None;
    }
    let backing_off = standby.retry_after.is_some_and(|until| now < until);
    let choose = !backing_off
        && standby
            .chosen
            .is_none_or(|at| now.saturating_duration_since(at) >= ROOMS_EVERY);
    if choose {
        let target = match worlds.client.rooms().await {
            Ok(rooms) => {
                standby.chosen = Some(now);
                standby.failures = 0;
                standby.retry_after = None;
                rooms
                    .iter()
                    .filter(|r| {
                        r.role == "owner" && r.kind == crate::worlds::service::RoomKind::World
                    })
                    .filter(|r| {
                        standby
                            .resting
                            .as_ref()
                            .is_none_or(|(room, _)| *room != r.id)
                    })
                    .find_map(|r| {
                        let name = worlds.kept_open(r.world.as_deref()?)?;
                        Some(Standing {
                            room: r.id.clone(),
                            name,
                        })
                    })
            }
            // Out of reach: keep the last choice and back off exponentially instead of spinning every 10s.
            Err(_) => {
                standby.failures = standby.failures.saturating_add(1);
                standby.retry_after = Some(now + standby_backoff(standby.failures));
                standby.target.clone()
            }
        };
        if target.as_ref().map(|t| &t.room) != standby.target.as_ref().map(|t| &t.room) {
            if let Some(old) = standby.target.take() {
                let _ = worlds.client.end_standby(&old.room).await;
            }
            stop_standing(state, standby);
            standby.renewed = None;
        }
        standby.target = target;
    }
    let Some(target) = standby.target.clone() else {
        stop_standing(state, standby);
        return;
    };
    let due = standby
        .renewed
        .is_none_or(|at| now.saturating_duration_since(at) >= STANDBY_EVERY);
    if !due {
        return;
    }
    let answer = match worlds.client.stand_by(&target.room).await {
        Ok(answer) => answer,
        Err(Problem::Network | Problem::Server) => {
            return;
        }
        Err(_) => {
            // Not the owner any more, the room gone, a handoff, too many asks:
            // choose again, after a pause that grows while it goes on.
            standby.target = None;
            standby.chosen = None;
            standby.refused = standby.refused.saturating_add(1);
            standby.retry_after = Some(now + standby_backoff(standby.refused));
            stop_standing(state, standby);
            return;
        }
    };
    standby.refused = 0;
    standby.renewed = Some(now);
    state.set_standing(Some(target.clone()));
    crate::stats::duty_standing(&app.state::<AppState>());
    if standby.listening.is_none() {
        standby.listening = Some(listen(worlds, state, &target.room));
    }
    if let Some(wake) = answer.wake.filter(|w| standby.answered != Some(w.at)) {
        standby.answered = Some(wake.at);
        wake_up(app, state, standby, &target, &wake).await;
    }
}

/// Opens the sleeping world a member asked for and tells the owner who.
async fn wake_up<R: Runtime>(
    app: &AppHandle<R>,
    state: &Arc<DutyState>,
    standby: &mut Standby,
    target: &Standing,
    wake: &Wake,
) {
    stop_standing(state, standby);
    standby.renewed = None;
    if crate::commands::host_room(app, &target.room).await.is_ok() {
        standby.waking = Some((target.room.clone(), wake.at));
        crate::stats::duty(&app.state::<AppState>(), Duty::Woken);
        if app.state::<AppState>().settings().wake_notifications {
            tell(app, &target.room, &target.name, Told::Woken(&wake.by));
        }
    } else {
        tell(app, &target.room, &target.name, Told::NotWoken(&wake.by));
    }
}

/// Hears the service's asks to wake `room` while standing by, until the
/// returned sender is dropped.
fn listen(
    worlds: &Arc<Worlds>,
    state: &Arc<DutyState>,
    room: &str,
) -> tokio::sync::watch::Sender<()> {
    let (stop, mut stopped) = tokio::sync::watch::channel(());
    let (client, state, room) = (
        Arc::clone(&worlds.client),
        Arc::clone(state),
        room.to_owned(),
    );
    tauri::async_runtime::spawn(async move {
        let heard = |asked: String| {
            if asked == room {
                state.woke.notify_one();
            }
        };
        let mut failures = 0u32;
        loop {
            // Dropping the connection's future closes it.
            let result = tokio::select! {
                result = client.listen_for_wakes(&heard) => result,
                _ = stopped.changed() => return,
            };
            failures = if result.is_ok() {
                0
            } else {
                failures.saturating_add(1)
            };
            let wait = Duration::from_secs((5u64 << failures.min(4)).min(60));
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                _ = stopped.changed() => return,
            }
        }
    });
    stop
}

fn stop_standing(state: &DutyState, standby: &mut Standby) {
    // Dropping the sender ends the listener.
    standby.listening = None;
    state.set_standing(None);
}

/// How long a member waits for a sleeping world to open: a large pack takes
/// its server a while.
const WAKE_LIMIT: Duration = Duration::from_secs(180);
/// How often the member's launcher looks whether the woken world opened.
const WAKE_LOOK: Duration = Duration::from_secs(3);

/// Wakes waited for, by number: a cancel ends every wait started before it.
static WAKES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A member's "Join" on a sleeping world: asks its host to wake it and waits
/// until it opens. Errors with `wake_failed` when it does not open in time or
/// stops standing by, and `cancelled` when [`cancel_wake`] came first.
pub async fn wake_and_wait<R: Runtime>(app: &AppHandle<R>, room: &str) -> LauncherResult<()> {
    use std::sync::atomic::Ordering;
    let worlds = Arc::clone(&app.state::<Arc<Worlds>>());
    let ours = WAKES.load(Ordering::SeqCst);
    let state = app.state::<AppState>();
    let woken = worlds.client.wake(room).await?;
    if woken == Woken::Open {
        return Ok(());
    }
    crate::stats::duty(&state, Duty::WakeAsked);
    let started = Instant::now();
    loop {
        tokio::time::sleep(WAKE_LOOK).await;
        if WAKES.load(Ordering::SeqCst) != ours {
            crate::stats::duty(&state, Duty::WakeCancelled);
            return Err(LauncherError::new(
                ErrorCode::OperationCancelled,
                "Waiting for the world was cancelled.",
            ));
        }
        let failed = match worlds.client.room(room).await {
            Ok(found) if found.hosting => return Ok(()),
            // The host stopped standing by: its computer went off or busy.
            Ok(found) => !found.sleeping,
            Err(Problem::Network | Problem::Server) => false,
            Err(problem) => return Err(problem.into()),
        };
        if failed || started.elapsed() >= WAKE_LIMIT {
            crate::stats::duty(&state, Duty::WakeFailed);
            return Err(LauncherError::new(
                ErrorCode::OperationInterrupted,
                "Couldn’t wake up the world.",
            )
            .with_detail("worldsProblem", "wake_failed".to_owned()));
        }
    }
}

/// Stops waiting for a sleeping world to open.
pub fn cancel_wake() {
    WAKES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// Hosts the crashed world's room again; a backup of the crashed run that
/// still runs is waited for.
async fn start_again<R: Runtime>(app: &AppHandle<R>, worlds: &Worlds, room: &str) -> bool {
    // Clears the ended hosting the room still shows.
    worlds.stop_hosting().await;
    for _ in 0..START_TRIES {
        match crate::commands::host_room(app, room).await {
            Ok(()) => return true,
            Err(e) if e.code == crate::error::ErrorCode::AppBusy => {
                tokio::time::sleep(START_APART).await;
            }
            Err(_) => return false,
        }
    }
    false
}

enum Told<'a> {
    /// It crashed [`RESTARTS`] times within the hour; the mod its crash
    /// reports blame, when they name one.
    GaveUp(Option<&'a str>),
    /// It crashed and did not start again.
    NotStarted,
    /// A member (their nick) woke the sleeping world.
    Woken(&'a str),
    /// A member asked to wake it, and it did not open.
    NotWoken(&'a str),
}

fn tell<R: Runtime>(app: &AppHandle<R>, room: &str, name: &str, told: Told<'_>) {
    let language = app.state::<AppState>().settings().language;
    let body = words(language.as_str(), &crate::tray::short(name), &told);
    crate::tray::tell_world(app, room, body);
}

fn words(language: &str, name: &str, told: &Told<'_>) -> String {
    use crate::i18n::Arg;
    match told {
        Told::GaveUp(Some(cause)) => {
            let cause = crate::tray::short(cause);
            crate::i18n::fmt(
                language,
                "worlds.dutyGaveUpMod",
                &[("name", Arg::Text(name)), ("cause", Arg::Text(&cause))],
            )
        }
        Told::GaveUp(None) => {
            crate::i18n::fmt(language, "worlds.dutyGaveUp", &[("name", Arg::Text(name))])
        }
        Told::NotStarted => crate::i18n::fmt(
            language,
            "worlds.dutyNotStarted",
            &[("name", Arg::Text(name))],
        ),
        Told::Woken(by) => {
            let by = crate::tray::short(by);
            crate::i18n::fmt(
                language,
                "worlds.dutyWoken",
                &[("by", Arg::Text(&by)), ("name", Arg::Text(name))],
            )
        }
        Told::NotWoken(by) => {
            let by = crate::tray::short(by);
            crate::i18n::fmt(
                language,
                "worlds.dutyNotWoken",
                &[("by", Arg::Text(&by)), ("name", Arg::Text(name))],
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(keep_open: bool, open: bool, players: usize) -> DutyLook {
        DutyLook {
            room: "r".to_owned(),
            name: "World".to_owned(),
            keep_open,
            run: "run-1".to_owned(),
            open,
            players,
            crashed: false,
            room_open: open,
        }
    }

    #[test]
    fn the_computer_stays_awake_only_while_someone_plays_on_mains() {
        assert!(wants_awake(&look(true, true, 1), Some(false)));
        assert!(wants_awake(&look(true, true, 2), None));
        assert!(!wants_awake(&look(true, true, 1), Some(true)));
        assert!(!wants_awake(&look(true, true, 0), Some(false)));
        assert!(!wants_awake(&look(true, false, 1), Some(false)));
        assert!(!wants_awake(&look(false, true, 1), Some(false)));
    }

    /// Windows answers with the thread's state before, none on a new thread:
    /// the hold must not take that for a failure.
    #[cfg(windows)]
    #[test]
    fn windows_keeps_the_computer_awake() {
        let held = keep_awake::Awake::hold(crate::tray::NAME, why_awake("en"));
        assert!(held.is_some());
        drop(held);
        assert!(keep_awake::on_battery().is_some());
    }

    #[test]
    fn a_crashing_world_starts_again_three_times_an_hour() {
        let start = Instant::now();
        let mut restarts = Restarts::default();
        assert!(restarts.allow(start, 3));
        assert!(restarts.allow(start + Duration::from_secs(60), 3));
        assert!(restarts.allow(start + Duration::from_secs(120), 3));
        assert!(!restarts.allow(start + Duration::from_secs(180), 3));
        assert!(!restarts.allow(start + Duration::from_secs(59 * 60), 3));
        // An hour after the first, one more fits.
        assert!(restarts.allow(start + Duration::from_secs(60 * 60), 3));
        assert!(!restarts.allow(start + Duration::from_secs(60 * 60 + 1), 3));
    }

    #[test]
    fn a_backup_is_due_two_hours_after_the_last_once_someone_played() {
        let start = Instant::now();
        let mut clock = BackupClock::new("run-1", start);
        let later = start + BACKUP_EVERY;
        // Nobody played: nothing changed to back up.
        assert!(!clock.due("run-1", later, 0));
        assert!(!clock.due("run-1", start + Duration::from_secs(60), 1));
        assert!(clock.due("run-1", later, 0));
        clock.tried(later, 0);
        assert!(!clock.due("run-1", later + BACKUP_EVERY, 0));
        // A new run of the server counts from its start.
        assert!(!clock.due("run-2", later + BACKUP_EVERY, 3));
        assert!(clock.due("run-2", later + BACKUP_EVERY * 2, 3));
    }

    #[test]
    fn an_empty_world_sleeps_after_ten_minutes_without_anyone() {
        let start = Instant::now();
        let mut empty = Emptiness::default();
        assert!(!empty.sleep("run-1", start, 0));
        assert!(!empty.sleep("run-1", start + SLEEP_AFTER - Duration::from_secs(1), 0));
        // Someone came in: the count starts over.
        assert!(!empty.sleep("run-1", start + SLEEP_AFTER, 1));
        assert!(!empty.sleep("run-1", start + SLEEP_AFTER, 0));
        assert!(empty.sleep("run-1", start + SLEEP_AFTER * 2, 0));
        // A new run of the server counts from when it is first seen empty.
        assert!(!empty.sleep("run-2", start + SLEEP_AFTER * 3, 0));
    }

    #[test]
    fn the_owner_hears_who_woke_the_world() {
        let ru = words("ru", "Остров", &Told::Woken("Bob"));
        assert_eq!(ru, "Bob будит мир «Остров»: он открывается.");
        let en = words("en", "Island", &Told::NotWoken("Bob\u{202e}"));
        assert!(en.starts_with("Bob wanted") && !en.contains('\u{202e}'));
    }

    #[test]
    fn the_sleep_request_says_why_in_the_players_language() {
        assert!(why_awake("en").starts_with("Friends"));
        assert!(why_awake("ru").starts_with("Друзья"));
        assert_eq!(why_awake("zz"), why_awake("en"));
    }

    #[test]
    fn the_owner_is_told_why_in_their_language() {
        let ru = words("ru-RU", "Остров", &Told::GaveUp(Some("Create")));
        assert!(ru.contains("Остров") && ru.contains("слишком часто") && ru.contains("Create"));
        let en = words("en", "Island", &Told::GaveUp(None));
        assert!(en.contains("too often") && !en.contains("mod"));
        let ar = words("ar", "جزيرة", &Told::NotStarted);
        assert!(ar.contains("جزيرة"));
        assert!(words("zz", "Insel", &Told::NotStarted).starts_with("\u{201c}Insel\u{201d}"));
    }

    #[test]
    fn standby_backoff_scales_and_caps() {
        assert_eq!(standby_backoff(1), Duration::from_secs(30));
        assert_eq!(standby_backoff(2), Duration::from_secs(60));
        assert_eq!(standby_backoff(3), Duration::from_secs(120));
        assert_eq!(standby_backoff(4), Duration::from_secs(240));
        assert_eq!(standby_backoff(5), Duration::from_secs(480));
        assert_eq!(standby_backoff(6), Duration::from_secs(600));
        assert_eq!(standby_backoff(20), Duration::from_secs(600));
    }
}
