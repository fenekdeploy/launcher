//! The call the player is in, or the microphone check. friends.lapi.sh
//! says who sits in the call and with which key; this binds the call's own
//! endpoint, opens the devices, and runs the sound every 10 ms on a thread
//! of its own, so a busy interface never breaks it up.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::{EndpointAddr, EndpointId, RelayMode, SecretKey};
use serde::Serialize;
use serde_json::Value;

use super::capture::Shaping;
use super::codec::FRAME;
use super::device::{self, Audio, DeviceProblem, Queues};
use super::engine::{Engine, Sound};
use super::key::{self, PushKey};
use super::net::{AddrOf, Mesh, Sink};
use crate::sync::lock;
use crate::tunnel::endpoint::{Reach, bind_for};
use crate::worlds::joining::PathKind;

/// Sound queued for the speakers is kept between these (40 to 80 ms), so
/// the speakers never run dry and the delay does not grow.
const QUEUED_LEAST: usize = FRAME * 2;
/// How often the interface hears how the call sounds.
const TELL_EVERY: Duration = Duration::from_millis(100);
/// The microphone check plays the player back this much later (1 s).
const ECHO_FRAMES: usize = 50;
const ME: &str = "me";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceProblem {
    SignedOut,
    /// The account's email is not confirmed yet.
    EmailNotConfirmed,
    Network,
    NotFriends,
    Muted,
    /// Every seat in the call is taken.
    Full,
    TooMany,
    Invalid,
    Server,
    NoMicrophone,
    NoSpeakers,
    MicrophoneDenied,
    DeviceBusy,
    DeviceGone,
    DeviceFailed,
}

impl From<DeviceProblem> for VoiceProblem {
    fn from(problem: DeviceProblem) -> Self {
        match problem {
            DeviceProblem::NoMicrophone => Self::NoMicrophone,
            DeviceProblem::NoSpeakers => Self::NoSpeakers,
            DeviceProblem::MicrophoneDenied => Self::MicrophoneDenied,
            DeviceProblem::Busy => Self::DeviceBusy,
            DeviceProblem::Gone => Self::DeviceGone,
            DeviceProblem::Failed => Self::DeviceFailed,
        }
    }
}

impl From<crate::friends::FriendsProblem> for VoiceProblem {
    fn from(problem: crate::friends::FriendsProblem) -> Self {
        use crate::friends::FriendsProblem as F;
        match problem {
            F::SignedOut | F::Banned => Self::SignedOut,
            F::EmailNotConfirmed => Self::EmailNotConfirmed,
            F::Network => Self::Network,
            F::NotFriends | F::YouBlocked => Self::NotFriends,
            F::Muted => Self::Muted,
            F::Full => Self::Full,
            F::TooMany | F::Limit => Self::TooMany,
            F::Invalid
            | F::NoSuchNick
            | F::NoSuchInvite
            | F::Yourself
            | F::NotOwner
            | F::LinksPaused => Self::Invalid,
            F::Server => Self::Server,
        }
    }
}

impl VoiceProblem {
    /// As the anonymous statistics name it: `no_microphone`.
    pub fn word(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    fn device(self) -> bool {
        matches!(
            self,
            Self::NoMicrophone
                | Self::NoSpeakers
                | Self::MicrophoneDenied
                | Self::DeviceBusy
                | Self::DeviceGone
                | Self::DeviceFailed
        )
    }
}

/// Why the player's call ended, for the anonymous statistics (stage
/// 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallEnd {
    /// The player left.
    Left,
    /// The call ended, or the player is no longer seated in it.
    Ended,
    /// Another call or the microphone check took its place.
    Switched,
    /// The launcher account signed out.
    SignedOut,
}

impl CallEnd {
    fn word(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Ended => "ended",
            Self::Switched => "switched",
            Self::SignedOut => "signed_out",
        }
    }
}

/// A call's words counted once: a friend reached, a straight path.
#[derive(Default)]
struct CallTally {
    connected: AtomicBool,
    direct: AtomicBool,
}

impl CallTally {
    fn saw(&self, paths: &HashMap<String, PathKind>) {
        if !paths.is_empty() && !self.connected.swap(true, Ordering::Relaxed) {
            count_voice(crate::stats::Area::Voice, "connected");
        }
        if paths.values().any(|p| *p == PathKind::Direct)
            && !self.direct.swap(true, Ordering::Relaxed)
        {
            count_voice(crate::stats::Area::Voice, "direct");
        }
    }
}

fn count_voice(area: crate::stats::Area, word: &str) {
    crate::stats::count(&crate::stats::Note::Event { area, word });
}

/// How the call stands, for the interface (`voice://state`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceState {
    /// The room whose call the player sits in.
    pub room: Option<String>,
    /// The microphone check runs.
    pub testing: bool,
    pub muted: bool,
    pub deafened: bool,
    /// The microphone's level, in whole dBFS.
    pub level_db: i32,
    /// The player's sound goes out now.
    pub speaking: bool,
    /// Friends heard now, by account.
    pub speakers: Vec<String>,
    /// Friends whose microphone is off.
    pub muted_peers: Vec<String>,
    /// How each connected friend is reached.
    pub paths: HashMap<String, PathKind>,
    pub problem: Option<VoiceProblem>,
    /// The push-to-talk key is heard only in the launcher's window: the
    /// system does not let it be read elsewhere.
    pub key_window_only: bool,
}

impl Default for VoiceState {
    fn default() -> Self {
        Self {
            room: None,
            testing: false,
            muted: false,
            deafened: false,
            level_db: super::capture::FLOOR_DB as i32,
            speaking: false,
            speakers: Vec::new(),
            muted_peers: Vec::new(),
            paths: HashMap::new(),
            problem: None,
            key_window_only: false,
        }
    }
}

/// What the call thread tells; the app sends it to the interface.
pub type Tell = Arc<dyn Fn(VoiceState) + Send + Sync>;

/// Settings the call uses (Settings → Voice).
#[derive(Debug, Clone, PartialEq)]
pub struct Setup {
    pub shaping: Shaping,
    pub input: Option<String>,
    pub output: Option<String>,
    /// 0 to 2.
    pub volume: f32,
    pub relay_only: bool,
    /// The key read for push-to-talk; none for the other activations.
    pub push_key: Option<PushKey>,
    /// Global hotkey to toggle microphone mute during a call.
    pub mute_key: Option<PushKey>,
    /// Global hotkey to toggle deafen during a call.
    pub deafen_key: Option<PushKey>,
}

impl Setup {
    pub fn of(voice: &crate::storage::models::VoiceSettings) -> Self {
        let activation = if cfg!(mobile) && voice.activation == super::capture::Activation::Push {
            super::capture::Activation::Voice
        } else {
            voice.activation
        };
        let (push_key, mute_key, deafen_key) = if cfg!(mobile) {
            (None, None, None)
        } else {
            (
                (activation == super::capture::Activation::Push)
                    .then(|| voice.push_key.as_deref().and_then(PushKey::parse))
                    .flatten(),
                voice.mute_key.as_deref().and_then(PushKey::parse),
                voice.deafen_key.as_deref().and_then(PushKey::parse),
            )
        };
        Self {
            shaping: Shaping {
                activation,
                threshold_db: voice.threshold_db as f32,
                noise_suppression: voice.noise_suppression,
                auto_gain: voice.auto_gain,
                gain: voice.input_volume as f32 / 100.0,
            },
            input: voice.input.clone(),
            output: voice.output.clone(),
            volume: voice.output_volume as f32 / 100.0,
            relay_only: voice.relay_only,
            push_key,
            mute_key,
            deafen_key,
        }
    }

    fn bindings(&self, in_call: bool) -> key::Bindings {
        if in_call {
            key::Bindings {
                push: self.push_key,
                mute: self.mute_key,
                deafen: self.deafen_key,
            }
        } else {
            key::Bindings {
                push: self.push_key,
                mute: None,
                deafen: None,
            }
        }
    }
}

/// Where the sound goes: friends' connections, or back to the player.
enum Route {
    Call { room: String, mesh: Mesh },
    Test,
}

struct Active {
    route: Route,
    since: Instant,
    engine: Arc<Mutex<Engine>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    key_thread: Option<std::thread::JoinHandle<()>>,
    _audio: Option<Audio>,
    tell: Tell,
}

impl Active {
    fn room(&self) -> Option<&str> {
        match &self.route {
            Route::Call { room, .. } => Some(room),
            Route::Test => None,
        }
    }

    async fn end(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in [self.thread.take(), self.key_thread.take()]
            .into_iter()
            .flatten()
        {
            let _ = tokio::task::spawn_blocking(move || thread.join()).await;
        }
        if let Some(audio) = self._audio.take() {
            let _ = tokio::task::spawn_blocking(move || drop(audio)).await;
        }
        if let Route::Call { mesh, .. } = self.route {
            mesh.close().await;
        }
    }
}

#[derive(Default)]
pub struct Voice {
    active: tokio::sync::Mutex<Option<Active>>,
    /// Held from the end of one call or check to the start of the next, so
    /// two starts, or a start and a stop, never overlap.
    lifecycle: tokio::sync::Mutex<()>,
    /// The call's state, kept for a reload of the interface.
    state: Arc<Mutex<VoiceState>>,
    /// The player's own choices, kept across calls and updated by global hotkeys.
    muted: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    /// Global voice keys, read over any window.
    key: Arc<key::Shared>,
    /// The key held while the launcher's window has the focus (the
    /// interface tells; under Wayland the only way to hear it).
    window_held: Arc<AtomicBool>,
    /// Each friend's volume the player chose this run, for the next calls.
    volumes: Mutex<HashMap<String, f32>>,
}

/// A key as friends.lapi.sh writes it.
pub fn key_text(key: EndpointId) -> String {
    hex::encode(key.as_bytes())
}

fn key_of(text: &str) -> Option<EndpointId> {
    if !super::key_shape(text) {
        return None;
    }
    let bytes: [u8; 32] = hex::decode(text).ok()?.try_into().ok()?;
    EndpointId::from_bytes(&bytes).ok()
}

/// The friends to connect to in a call's view: everyone seated with a key
/// shown, but the player.
pub fn peers_of(call: &Value, me: &str) -> HashMap<EndpointId, String> {
    call["seats"]
        .as_array()
        .map(|seats| {
            seats
                .iter()
                .take(super::SEATS)
                .filter_map(|seat| {
                    let id = seat["id"].as_str()?;
                    if id == me || id.len() > 64 {
                        return None;
                    }
                    Some((key_of(seat["endpoint"].as_str()?)?, id.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the player sits in the call this view shows.
pub fn seated(call: &Value, me: &str) -> bool {
    call["seats"]
        .as_array()
        .is_some_and(|seats| seats.iter().any(|s| s["id"].as_str() == Some(me)))
}

/// Whether the player sits in the call with this endpoint: a view that
/// shows it was made after the player's own join, since every join opens a
/// new endpoint.
pub fn seated_with(call: &Value, me: &str, endpoint: &str) -> bool {
    call["seats"].as_array().is_some_and(|seats| {
        seats
            .iter()
            .any(|s| s["id"].as_str() == Some(me) && s["endpoint"].as_str() == Some(endpoint))
    })
}

impl Voice {
    pub fn state(&self) -> VoiceState {
        lock(&self.state).clone()
    }

    pub async fn room(&self) -> Option<String> {
        self.active
            .lock()
            .await
            .as_ref()
            .and_then(|a| a.room().map(str::to_owned))
    }

    /// Binds the call's endpoint; its key goes to friends.lapi.sh.
    pub async fn endpoint(relay_only: bool) -> Result<iroh::Endpoint, VoiceProblem> {
        let relays = RelayMode::custom(
            crate::worlds::relays::default_list()
                .into_iter()
                .map(|r| r.url),
        );
        let reach = if relay_only {
            Reach::RelayOnly(relays)
        } else {
            Reach::Network(relays)
        };
        bind_for(reach, Some(super::frame::ALPN), SecretKey::generate())
            .await
            .map_err(|_| VoiceProblem::Network)
    }

    /// Friends reach the key through our relay, then find a straight path.
    pub fn relay_addr() -> AddrOf {
        let relay = crate::worlds::joining::relay_url().ok();
        Arc::new(move |key| match &relay {
            Some(url) => EndpointAddr::new(key).with_relay_url(url.clone()),
            None => EndpointAddr::new(key),
        })
    }

    /// Starts the sound of a call the player now sits in.
    pub async fn start_call(
        &self,
        room: String,
        endpoint: iroh::Endpoint,
        addr_of: AddrOf,
        setup: Setup,
        devices: bool,
        tell: Tell,
    ) -> Result<(), VoiceProblem> {
        let _lifecycle = self.lifecycle.lock().await;
        self.end_for(CallEnd::Switched).await;
        let engine = Arc::new(Mutex::new(self.engine(&setup)));
        let sink_engine = Arc::clone(&engine);
        let sink: Sink = Arc::new(move |id, wire| lock(&sink_engine).receive(id, wire));
        let mesh = Mesh::start(endpoint, addr_of, sink);
        let route = Route::Call {
            room: room.clone(),
            mesh,
        };
        self.run(route, engine, &setup, devices, tell).await
    }

    /// The microphone check: the player hears themselves a second later,
    /// through the same chain a call uses.
    pub async fn start_test(&self, setup: Setup, tell: Tell) -> Result<(), VoiceProblem> {
        let _lifecycle = self.lifecycle.lock().await;
        self.end_for(CallEnd::Switched).await;
        let mut engine = self.engine(&setup);
        engine.muted = false;
        engine.deafened = false;
        engine.set_peers(&[ME.into()]);
        self.run(
            Route::Test,
            Arc::new(Mutex::new(engine)),
            &setup,
            true,
            tell,
        )
        .await
    }

    fn engine(&self, setup: &Setup) -> Engine {
        let mut engine = Engine::new(setup.shaping);
        engine.volume = setup.volume;
        engine.muted = self.muted.load(Ordering::Relaxed);
        engine.deafened = self.deafened.load(Ordering::Relaxed);
        for (id, volume) in lock(&self.volumes).iter() {
            engine.set_peer_volume(id, *volume);
        }
        engine
    }

    async fn run(
        &self,
        route: Route,
        engine: Arc<Mutex<Engine>>,
        setup: &Setup,
        devices: bool,
        tell: Tell,
    ) -> Result<(), VoiceProblem> {
        let queues = Queues::default();
        let audio = if devices {
            let (input, output, opened) =
                (setup.input.clone(), setup.output.clone(), queues.clone());
            let audio = tokio::task::spawn_blocking(move || device::open(input, output, opened))
                .await
                .map_err(|_| VoiceProblem::DeviceFailed)?;
            match audio {
                Ok(audio) => Some(audio),
                Err(problem) => {
                    if let Route::Call { mesh, .. } = route {
                        mesh.close().await;
                    }
                    return Err(problem.into());
                }
            }
        } else {
            None
        };
        let stop = Arc::new(AtomicBool::new(false));
        let room = match &route {
            Route::Call { room, .. } => Some(room.clone()),
            Route::Test => None,
        };
        let mesh = match &route {
            Route::Call { mesh, .. } => Some(mesh.sender()),
            Route::Test => None,
        };
        *lock(&self.key.bindings) = setup.bindings(room.is_some());
        self.key.clear_toggles();
        self.window_held.store(false, Ordering::Relaxed);
        let pump = Pump {
            engine: Arc::clone(&engine),
            queues,
            stop: Arc::clone(&stop),
            mesh,
            state: Arc::clone(&self.state),
            muted: Arc::clone(&self.muted),
            deafened: Arc::clone(&self.deafened),
            room,
            tell: Arc::clone(&tell),
            key: Arc::clone(&self.key),
            window_held: Arc::clone(&self.window_held),
            tally: CallTally::default(),
        };
        let thread = match std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || pump.run())
        {
            Ok(thread) => thread,
            Err(_) => {
                if let Route::Call { mesh, .. } = route {
                    mesh.close().await;
                }
                return Err(VoiceProblem::DeviceFailed);
            }
        };
        let key_thread = key::spawn(Arc::clone(&self.key), Arc::clone(&stop));
        let replaced = self.active.lock().await.replace(Active {
            route,
            since: Instant::now(),
            engine,
            stop,
            thread: Some(thread),
            key_thread,
            _audio: audio,
            tell,
        });
        // The lifecycle lock keeps this empty; were it not, the call it
        // held would still be ended rather than left running.
        if let Some(replaced) = replaced {
            replaced.end().await;
        }
        Ok(())
    }

    /// Ends the sound of the call or the check (the server is told
    /// elsewhere): the player left.
    pub async fn stop(&self) {
        self.stop_for(CallEnd::Left).await;
    }

    /// Ends the sound for `why`; a call is counted by why it ended (a
    /// device that failed, else `why`) and how long it lasted, as a range.
    pub async fn stop_for(&self, why: CallEnd) {
        let _lifecycle = self.lifecycle.lock().await;
        self.end_for(why).await;
    }

    async fn end_for(&self, why: CallEnd) {
        let active = self.active.lock().await.take();
        let tell = if let Some(active) = active {
            if active.room().is_some() {
                let device = lock(&self.state).problem.is_some_and(VoiceProblem::device);
                let word = if device { "device" } else { why.word() };
                count_voice(crate::stats::Area::Voice, word);
                let minutes =
                    u32::try_from(active.since.elapsed().as_secs() / 60).unwrap_or(u32::MAX);
                count_voice(
                    crate::stats::Area::VoiceLength,
                    crate::stats::usage::length(minutes),
                );
            }
            let tell = Arc::clone(&active.tell);
            active.end().await;
            Some(tell)
        } else {
            None
        };
        let idle = VoiceState::default();
        *lock(&self.state) = idle.clone();
        if let Some(tell) = tell {
            (tell)(idle);
        }
    }

    /// A call's view changed: the friends to hear now, or the end of it
    /// for the player.
    pub async fn on_call(&self, room: &str, call: Option<&Value>, me: &str) {
        let ended = {
            let active = self.active.lock().await;
            let Some(active) = active.as_ref() else {
                return;
            };
            if active.room() != Some(room) {
                return;
            }
            match call.filter(|c| seated(c, me)) {
                Some(call) => {
                    let peers = peers_of(call, me);
                    let ids: Vec<String> = peers.values().cloned().collect();
                    lock(&active.engine).set_peers(&ids);
                    if let Route::Call { mesh, .. } = &active.route {
                        mesh.set_peers(peers);
                    }
                    false
                }
                None => true,
            }
        };
        if ended {
            self.stop_for(CallEnd::Ended).await;
        }
    }

    pub async fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
        if let Some(active) = self.active.lock().await.as_ref()
            && !matches!(active.route, Route::Test)
        {
            lock(&active.engine).muted = muted;
        }
    }

    pub async fn set_deafened(&self, deafened: bool) {
        self.deafened.store(deafened, Ordering::Relaxed);
        if let Some(active) = self.active.lock().await.as_ref()
            && !matches!(active.route, Route::Test)
        {
            lock(&active.engine).deafened = deafened;
        }
    }

    /// The push-to-talk key, as the launcher's window hears it.
    pub fn hold(&self, held: bool) {
        self.window_held.store(held, Ordering::Relaxed);
    }

    pub async fn set_peer_volume(&self, id: &str, volume: f32) {
        {
            let mut volumes = lock(&self.volumes);
            if volumes.len() < super::engine::MAX_VOLUMES || volumes.contains_key(id) {
                volumes.insert(id.to_owned(), volume);
            }
        }
        if let Some(active) = self.active.lock().await.as_ref() {
            lock(&active.engine).set_peer_volume(id, volume);
        }
    }

    /// New settings reach the running call (devices only on the next one).
    pub async fn apply(&self, setup: &Setup) {
        if let Some(active) = self.active.lock().await.as_ref() {
            let mut engine = lock(&active.engine);
            engine.set_shaping(setup.shaping);
            engine.volume = setup.volume;
            *lock(&self.key.bindings) = setup.bindings(active.room().is_some());
        }
    }
}

/// The call thread: microphone to frames to friends, friends to speakers.
struct Pump {
    engine: Arc<Mutex<Engine>>,
    queues: Queues,
    stop: Arc<AtomicBool>,
    /// Sends to friends; none in the microphone check.
    mesh: Option<super::net::Sender>,
    state: Arc<Mutex<VoiceState>>,
    muted: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    room: Option<String>,
    tell: Tell,
    key: Arc<key::Shared>,
    window_held: Arc<AtomicBool>,
    tally: CallTally,
}

impl Pump {
    fn run(self) {
        let mut echo: std::collections::VecDeque<Vec<u8>> = std::collections::VecDeque::new();
        let mut chime: std::collections::VecDeque<f32> = std::collections::VecDeque::new();
        let mut told: Option<Instant> = None;
        let mut next = Instant::now();
        while !self.stop.load(Ordering::Relaxed) {
            let input = self.queues.take_input();
            let mut toggled = false;
            {
                let mut engine = lock(&self.engine);
                if self.room.is_some() {
                    if self.key.take_mute_toggles() % 2 == 1 {
                        engine.muted = !engine.muted;
                        self.muted.store(engine.muted, Ordering::Relaxed);
                        chime.clear();
                        chime.extend(super::mix::chime(if engine.muted {
                            super::mix::Tone::Off
                        } else {
                            super::mix::Tone::On
                        }));
                        toggled = true;
                    }
                    if self.key.take_deafen_toggles() % 2 == 1 {
                        engine.deafened = !engine.deafened;
                        self.deafened.store(engine.deafened, Ordering::Relaxed);
                        chime.clear();
                        chime.extend(super::mix::chime(if engine.deafened {
                            super::mix::Tone::Off
                        } else {
                            super::mix::Tone::On
                        }));
                        toggled = true;
                    }
                }
                engine.hold(
                    self.key.held.load(Ordering::Relaxed)
                        || self.window_held.load(Ordering::Relaxed),
                );
                for frame in engine.capture(&input) {
                    let wire = frame.encode();
                    match &self.mesh {
                        Some(mesh) => mesh.send(wire),
                        None => {
                            echo.push_back(wire);
                            while echo.len() > ECHO_FRAMES {
                                if let Some(late) = echo.pop_front() {
                                    engine.receive(ME, &late);
                                }
                            }
                        }
                    }
                }
                let chime_volume = engine.volume.clamp(0.25, 2.0);
                while self.queues.queued_output() < QUEUED_LEAST {
                    let mut pcm = engine.play();
                    if !chime.is_empty() {
                        for sample in &mut pcm {
                            let Some(tone) = chime.pop_front() else {
                                break;
                            };
                            *sample += tone * chime_volume;
                        }
                        super::mix::limit(&mut pcm);
                    }
                    self.queues.play(&pcm);
                }
            }
            if toggled || told.is_none_or(|at| at.elapsed() >= TELL_EVERY) {
                told = Some(Instant::now());
                self.tell_state();
            }
            next += Duration::from_millis(10);
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            } else {
                next = now;
            }
        }
    }

    fn tell_state(&self) {
        let (sound, muted, deafened): (Sound, bool, bool) = {
            let engine = lock(&self.engine);
            (engine.sound(), engine.muted, engine.deafened)
        };
        let state = VoiceState {
            room: self.room.clone(),
            testing: self.room.is_none(),
            muted,
            deafened,
            level_db: sound.level_db.round() as i32,
            speaking: sound.speaking,
            speakers: sound.speakers.into_iter().filter(|s| s != ME).collect(),
            muted_peers: sound.muted.into_iter().filter(|s| s != ME).collect(),
            paths: self.mesh.as_ref().map(|m| m.paths()).unwrap_or_default(),
            problem: lock(&self.queues.problem).map(VoiceProblem::from),
            key_window_only: lock(&self.key.bindings).any()
                && self.key.unreadable.load(Ordering::Relaxed),
        };
        if self.room.is_some() {
            self.tally.saw(&state.paths);
        }
        let changed = {
            let mut kept = lock(&self.state);
            let changed = *kept != state;
            *kept = state.clone();
            changed
        };
        if changed {
            (self.tell)(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_setup() -> Setup {
        Setup {
            shaping: Shaping::default(),
            input: None,
            output: None,
            volume: 1.0,
            relay_only: false,
            push_key: None,
            mute_key: None,
            deafen_key: None,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_a_microphone_check_tells_the_idle_state() {
        let voice = Voice::default();
        let heard: Arc<Mutex<Vec<VoiceState>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&heard);
        let tell: Tell = Arc::new(move |state| lock(&seen).push(state));
        let setup = test_setup();
        let engine = Arc::new(Mutex::new(voice.engine(&setup)));
        voice
            .run(Route::Test, engine, &setup, false, tell)
            .await
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(1);
        while lock(&heard).is_empty() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let started = lock(&heard).last().cloned();
        assert!(
            started.as_ref().is_some_and(|s| s.testing),
            "expected testing state on start: {started:?}"
        );

        voice.stop().await;
        let count_after_stop = lock(&heard).len();
        assert_eq!(lock(&heard).last(), Some(&VoiceState::default()));
        assert_eq!(voice.state(), VoiceState::default());

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            lock(&heard).len(),
            count_after_stop,
            "no stale state emitted after stop"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn global_hotkeys_toggle_mute_and_deafen_and_emit_state_immediately() {
        let voice = Voice::default();
        let heard: Arc<Mutex<Vec<VoiceState>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&heard);
        let tell: Tell = Arc::new(move |state| lock(&seen).push(state));
        let setup = test_setup();
        let endpoint = bind_for(
            Reach::Loopback,
            Some(super::super::frame::ALPN),
            SecretKey::generate(),
        )
        .await
        .unwrap();
        let addr_of: AddrOf = Arc::new(EndpointAddr::new);
        voice
            .start_call("room-1".into(), endpoint, addr_of, setup, false, tell)
            .await
            .unwrap();

        voice.key.mute_toggles.fetch_add(1, Ordering::AcqRel);
        let deadline = Instant::now() + Duration::from_secs(1);
        while !voice.state().muted && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(voice.state().muted);
        assert!(voice.muted.load(Ordering::Relaxed));

        voice.key.deafen_toggles.fetch_add(1, Ordering::AcqRel);
        let deadline = Instant::now() + Duration::from_secs(1);
        while !voice.state().deafened && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(voice.state().deafened);
        assert!(voice.deafened.load(Ordering::Relaxed));

        voice.stop().await;
    }
}
