//! Running one world server (PLAN W3, ADAPTATION A1, A3).
//!
//! The server is Mojang's JAR on the pinned Java, with the world's server
//! directory as working directory, `server.properties` rewritten before every
//! start, loopback ports chosen at start and a fresh RCON password. It is
//! supervised like a game (`lifecycle::child`): output is classified, and its
//! last lines are kept in memory for the owner's console. Readiness is the
//! `Done (` line followed by a successful local status ping, `stop` goes
//! through stdin with a grace period that counts from the server's last write
//! while it saves, and only an explicit force stop kills it, which marks the
//! run unclean. The hosting
//! permit is held until the process has exited.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use chrono::Utc;
use serde::Serialize;

use super::console::{self, Console, ConsoleLines};
use super::failure::{self, Problem};
use super::health;
use super::identity::Nick;
use super::memory::{self, Budget};
use super::output::{self, Event};
use super::properties::RunBinding;
use super::rcon;
use super::receipt;
use super::solo::mark::{Key, PING};
use super::world::{self, LastRun, Mutation, MutationKind, WorldFile};
use super::{install, pack};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::lifecycle::child::{self, ChildOutcome, OutputLine, Supervised};
use crate::loader::LoaderKind;
use crate::runtime::probe;
use crate::secrets::SecretString;
use crate::state::activity::HostingPermit;
use crate::storage::paths::{DataRoot, WorldId};

/// A starting server that writes nothing for this long is stopped (spec 06's
/// startup deadline, counted from its last line instead of from spawn).
pub const STARTUP_SILENCE: Duration = Duration::from_secs(180);
/// A server still writing is stopped when it is not ready after this long: a
/// big pack on a slow computer gets time, a server that loops does not run on.
pub const STARTUP_LIMIT: Duration = Duration::from_secs(20 * 60);
/// Spec 06: time a server gets to save and exit after `stop`, counted from its
/// last write to the world or line while it still writes: saving a world takes
/// thousands of synchronous writes (`sync-chunk-writes`), each waiting for a
/// slow disk.
pub const STOP_GRACE: Duration = Duration::from_secs(60);
/// A server still saving is stopped when it has not exited after this long.
pub const STOP_LIMIT: Duration = Duration::from_secs(10 * 60);
/// How long a `save-all flush` before a backup while it plays may take. The
/// server plays on meanwhile; on a busy computer 1.18 took over two minutes
/// to flush (CI, nine servers side by side).
pub const SAVE_WAIT: Duration = Duration::from_secs(300);
/// The save's folder (`level-name`) and how far into it a stop looks for writes:
/// region files of a datapack's dimension are five folders down.
const LEVEL_DIR: &str = "world";
const LEVEL_DEPTH: usize = 6;
const LEVEL_ENTRIES: usize = 50_000;
/// Time for the status ping to succeed after the `Done (` line.
const PING_WINDOW: Duration = Duration::from_secs(15);
const PING_TIMEOUT: Duration = Duration::from_secs(3);
/// A status ping may name any protocol; the server answers with its own.
const ANY_PROTOCOL: i32 = -1;
/// The protocols of releases from 1.7.6 on and of snapshots (bit 30 set from
/// 1.16.4's).
const GAME_PROTOCOLS: std::ops::RangeInclusive<i64> = 5..=0x7FFF_FFFF;

/// Everything one start needs.
pub struct Launch<'a> {
    pub root: &'a DataRoot,
    pub world_id: WorldId,
    pub java: &'a install::ServerJava,
    pub server_heap_mib: u32,
    /// The host's own game heap when they play on this computer, else zero.
    pub game_heap_mib: u32,
    pub physical_memory_bytes: u64,
    pub members: &'a [Nick],
    /// The owner's nick, an operator when the world's commands are on;
    /// none for a run without players.
    pub owner: Option<&'a Nick>,
    pub operation_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Starting,
    Ready,
    Stopping,
    Exited,
    /// Only in the room's view: the server crashed or hung and another
    /// starts while the room waits.
    Restarting,
}

/// What the hosting panel and tests see. Player names stay in memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    pub world_id: WorldId,
    pub operation_id: String,
    pub phase: Phase,
    pub players: Vec<String>,
    /// Set once exited: whether the server saved and stopped on request.
    pub clean: Option<bool>,
    pub error: Option<ErrorCode>,
}

#[derive(Default)]
struct Shared {
    phase: Option<Phase>,
    done_line: bool,
    bind_failed: bool,
    eula_required: bool,
    stop_requested: bool,
    killed: bool,
    exited: Option<bool>,
    error: Option<ErrorCode>,
    /// Bridge-side local port to the player who logged in through it.
    players: BTreeMap<u16, Nick>,
    /// When the server last wrote a line, and how many it wrote.
    last_output: Option<Instant>,
    lines: u64,
    /// How many times it said it saved (`save-all`).
    saves: u64,
    /// `saves` when it last said `save-off` took effect.
    saves_off: Option<u64>,
    /// When it said it could not keep up.
    behind: health::Behind,
    /// What its loader said about mods while it started.
    problems: Vec<Problem>,
    /// Its last lines, for the owner's console.
    console: Console,
    /// Advancements players made since the room last took them.
    made: Vec<Made>,
}

/// An advancement a player made, as the server's own line told it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub nick: Nick,
    pub kind: output::AdvancementKind,
    /// As the server wrote it, in its language (`en_us`).
    pub title: String,
}

/// Advancements kept until the room takes them; more are dropped.
const MADE_KEPT: usize = 64;

type Signal = Arc<(Mutex<Shared>, Condvar)>;

fn lock(signal: &Signal) -> MutexGuard<'_, Shared> {
    signal.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A running (or just exited) world server.
pub struct HostedServer {
    world_id: WorldId,
    operation_id: String,
    port: u16,
    /// The key of the server's gate: every connection to `port` starts with a
    /// mark line made with it ([`Self::mark`]).
    key: Key,
    /// The server's game protocol, as its status ping gave it; 0 until ready.
    protocol: AtomicI32,
    supervised: Supervised,
    /// The server's Java: the child, or the first below the walls' stand-in.
    java_pid: u32,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    signal: Signal,
    spawned: Instant,
    spawned_at: SystemTime,
    server_dir: PathBuf,
    /// Its console over RCON for the owner's room (`tick query`), opened at
    /// the first look and kept.
    rcon_port: u16,
    rcon_password: SecretString,
    rcon: Mutex<Option<rcon::Rcon>>,
    heap_mib: u32,
    /// The choice of "Commands in the game" its `ops.json` was written for.
    commands: super::ops::Commands,
}

/// World ports come from below the ephemeral ranges (Linux from 32768, Windows
/// and macOS from 49152), so no outgoing connection, of the launcher or of any
/// other program, can take one in the gap between choosing it and the server
/// binding it. The gap is long: a server before 1.13 binds RCON only once it is
/// ready, and a port taken by then leaves the world without its console.
const WORLD_PORTS: RangeInclusive<u16> = 20000..=32767;
/// The usual Minecraft server ports, left to a server of the player's own.
const USUAL_SERVER_PORTS: RangeInclusive<u16> = 25565..=25575;
/// Random ports tried before giving up.
const PORT_TRIES: usize = 256;

/// Two distinct free loopback ports from [`WORLD_PORTS`]. Each is bound and
/// released, so it was free a moment ago; a race lost to another program's
/// listener shows up as a bind failure.
pub fn pick_ports() -> LauncherResult<(u16, u16)> {
    let mut held: Vec<(u16, TcpListener)> = Vec::with_capacity(2);
    let mut last_error = std::io::Error::from(std::io::ErrorKind::AddrInUse);
    for _ in 0..PORT_TRIES {
        let mut random = [0u8; 2];
        getrandom::fill(&mut random).map_err(|_| {
            LauncherError::internal("The operating system didn’t provide random bytes.")
        })?;
        let span = WORLD_PORTS.end() - WORLD_PORTS.start() + 1;
        let port = WORLD_PORTS.start() + u16::from_le_bytes(random) % span;
        if USUAL_SERVER_PORTS.contains(&port) || held.iter().any(|(p, _)| *p == port) {
            continue;
        }
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            Ok(listener) => held.push((port, listener)),
            Err(error) => last_error = error,
        }
        if let [(first, _), (second, _)] = held.as_slice() {
            return Ok((*first, *second));
        }
    }
    Err(LauncherError::from_io(
        &last_error,
        "Choosing a port for the world",
    ))
}

/// What the JVM starts: Mojang's server JAR, or a mod loader's server class
/// with its libraries, which finds the JAR by a system property (W12), or a
/// Forge-style loader's own start arguments, which name the server its
/// processors built.
pub enum Main<'a> {
    Jar,
    Loader {
        kind: LoaderKind,
        main_class: &'a str,
        classpath: &'a [std::path::PathBuf],
    },
    Arguments(&'a [String]),
}

/// The JVM and server arguments, in order. `trust` is the launcher's file of the
/// certificates Java trusts, so the server checks players' logins through an
/// antivirus that looks into HTTPS. `java_major` is the server's Java's, for
/// [`crate::launch::compile::base64_guard`].
pub fn arguments(
    jar: &Path,
    main: &Main<'_>,
    heap_mib: u32,
    trust: Option<&Path>,
    java_major: u16,
) -> Vec<String> {
    let mut arguments = vec![
        format!("-Xms{}M", heap_mib.min(1024)),
        format!("-Xmx{heap_mib}M"),
        "-Dfile.encoding=UTF-8".to_owned(),
        // Relative to the server directory, where prepare_run writes it. The
        // old name is the one every Log4j 2 reads, back to 1.7's 2.0-beta9.
        format!("-Dlog4j.configurationFile={}", world::LOG_CONFIG),
        // No lookups in messages (Log4Shell) where Log4j reads this (2.10 on);
        // the configuration's filter covers the older ones too.
        "-Dlog4j2.formatMsgNoLookups=true".to_owned(),
    ];
    if let Some(options) = trust.and_then(crate::launch::trust::jvm_args) {
        arguments.extend(options);
    }
    // CVE-2026-114938: players' clients send the server Base64 it decodes too.
    arguments.extend(crate::launch::compile::base64_guard(java_major).map(str::to_owned));
    match main {
        Main::Jar => {
            arguments.push("-jar".to_owned());
            arguments.push(jar.to_string_lossy().into_owned());
        }
        Main::Loader {
            kind,
            main_class,
            classpath,
        } => {
            let separator = if cfg!(windows) { ";" } else { ":" };
            // Quilt Loader renamed Fabric's properties.
            let property = match kind {
                LoaderKind::Quilt => "loader.gameJarPath",
                _ => "fabric.gameJarPath",
            };
            arguments.push(format!("-D{property}={}", jar.to_string_lossy()));
            arguments.push("-cp".to_owned());
            arguments.push(
                classpath
                    .iter()
                    .map(|p| p.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(separator),
            );
            arguments.push((*main_class).to_owned());
        }
        Main::Arguments(tokens) => {
            // FML puts its own logging configuration in place of the one
            // above: these keep its log files empty, so chat and nicks are
            // not stored (ADAPTATION A7). Its console still names the thread.
            arguments.push("-Dforge.logging.file.level=off".to_owned());
            arguments.push("-Dforge.logging.debugFile.level=off".to_owned());
            arguments.extend(tokens.iter().cloned());
        }
    }
    arguments.push("--nogui".to_owned());
    arguments
}

fn set_mutation(root: &DataRoot, world_id: WorldId, mutation: Option<Mutation>) {
    if let Ok(mut world) = world::load(root, world_id) {
        world.mutation = mutation;
        let _ = world::save(root, &world);
    }
}

fn finish_world(root: &DataRoot, world_id: WorldId, clean: bool) {
    if let Ok(mut world) = world::load(root, world_id) {
        world.mutation = None;
        world.last_run = Some(LastRun {
            ended_at: Utc::now(),
            clean,
        });
        let _ = world::save(root, &world);
    }
}

fn server_error(code: ErrorCode, message: &str) -> LauncherError {
    LauncherError::new(code, message)
}

/// Starts the server of a world whose JAR is pinned and present. Returns once
/// the process runs; [`HostedServer::wait_ready`] waits for it to accept
/// players. The permit is released when the process exits.
pub fn start(
    launch: &Launch<'_>,
    permit: HostingPermit,
    on_change: Arc<dyn Fn() + Send + Sync>,
) -> LauncherResult<HostedServer> {
    let root = launch.root;
    let world: WorldFile = world::load(root, launch.world_id)?;
    if world.version().is_none() {
        return Err(LauncherError::invalid_input(
            "Worlds aren’t available for this Minecraft version yet.",
        ));
    }
    let pin = world.server.clone().ok_or_else(|| {
        server_error(
            ErrorCode::RepairRequired,
            "The world’s server isn’t installed yet.",
        )
    })?;
    if !install::verify(root, &pin) {
        return Err(server_error(
            ErrorCode::RepairRequired,
            "The world's server file is missing or changed. Install it again.",
        ));
    }
    // The server may have put a link in place of its own folder: the launcher
    // never writes through it, as for a game's folder.
    if std::fs::symlink_metadata(root.world_server_dir(world.id)).is_ok_and(|m| !m.is_dir()) {
        return Err(server_error(
            ErrorCode::RepairRequired,
            "The world’s server folder isn’t actually a folder. Remove whatever is in its place.",
        ));
    }
    // A world with mods: its loader's server, and exactly its server mods.
    let loader = match &world.pack {
        Some(generation) => {
            let manifest = generation.server_manifest.as_ref().ok_or_else(|| {
                server_error(
                    ErrorCode::RepairRequired,
                    "The world’s server isn’t installed yet.",
                )
            })?;
            let launch = install::loader_launch(root, manifest, &root.server_jar(&pin.jar_sha1))?;
            pack::place_server(root, &world)?;
            Some((generation.loader.kind, launch))
        }
        None => None,
    };
    memory::validate_server_heap(launch.server_heap_mib)?;
    let budget: Budget = memory::budget(
        launch.physical_memory_bytes,
        launch.game_heap_mib,
        launch.server_heap_mib,
    );
    memory::check(&budget)?;

    let (port, rcon_port) = pick_ports()?;
    // The gate (finding 48): the server lets in only connections that start with a
    // mark line of this start's key, which only this launcher holds.
    let key = Key::new().ok_or_else(|| {
        LauncherError::internal("The operating system didn’t provide random bytes.")
    })?;
    let gate = crate::compat::world_gate_option(root, port).ok_or_else(|| {
        LauncherError::internal("Couldn’t set up protection for the world server.")
    })?;
    let rcon_password = rcon::generate_password().ok_or_else(|| {
        LauncherError::internal("The operating system didn’t provide random bytes.")
    })?;
    let binding = RunBinding {
        port,
        rcon_port,
        rcon_password,
        most_view_distance: memory::most_view_distance(
            launch.server_heap_mib,
            world.pack.is_some(),
        ),
    };
    world::prepare_run(root, &world, &binding, launch.members, launch.owner)?;
    set_mutation(
        root,
        world.id,
        Some(Mutation {
            kind: MutationKind::Host,
            operation_id: launch.operation_id.clone(),
            started_at: Utc::now(),
        }),
    );

    let jar = root.server_jar(&pin.jar_sha1);
    let main = match &loader {
        Some((
            kind,
            install::LoaderLaunch::Classpath {
                main_class,
                classpath,
            },
        )) => Main::Loader {
            kind: *kind,
            main_class,
            classpath,
        },
        Some((_, install::LoaderLaunch::Arguments(tokens))) => Main::Arguments(tokens),
        None => Main::Jar,
    };
    // Without the file the server starts with Java's own list, as before.
    let trust = match crate::launch::trust::prepare(root) {
        crate::launch::trust::Prepared::Ready { file, .. } => Some(file),
        crate::launch::trust::Prepared::Failed => None,
    };
    // The world's own switch, off until the owner turns it on.
    let record = crate::sandbox::Record {
        on: world.settings.sandbox,
        offline: false,
    };
    let mut command = probe::sanitized_command(&launch.java.path);
    command
        .arg(gate)
        // Java's write check in the Windows sandbox's Low server.
        .args(crate::compat::low_writes_option(root, record))
        .env(crate::compat::WORLD_GATE_KEY, key.hex())
        .args(arguments(
            &jar,
            &main,
            launch.server_heap_mib,
            trust.as_deref(),
            launch.java.major,
        ))
        .current_dir(root.world_server_dir(world.id));
    // The mod sandbox: plugins and server mods see the world's server folder,
    // Java and the server's own files only. The server keeps its network.
    let server_dir = root.world_server_dir(world.id);
    let args: Vec<String> = command
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mut folders = crate::sandbox::Folders::for_game(
        &server_dir,
        &server_dir,
        &launch.java.path,
        &args,
        &crate::sandbox::Roots::of(root),
    );
    // On Windows as the servers' own account: never one a game of the player runs as.
    folders.server = true;
    let (command, applied) = crate::sandbox::apply(command, record, &folders);
    if applied == crate::sandbox::Applied::Busy {
        set_mutation(root, world.id, None);
        // Another hosted world's server runs in the sandbox now: not beside it.
        return Err(server_error(
            ErrorCode::GameAlreadyRunning,
            "Another world's server is already running in the sandbox. Stop it first.",
        ));
    }
    if applied == crate::sandbox::Applied::Refused {
        set_mutation(root, world.id, None);
        // Never without the sandbox the owner chose.
        return Err(server_error(
            ErrorCode::RepairRequired,
            "The sandbox couldn’t prepare this world’s files, so the server can’t start.",
        ));
    }

    let signal: Signal = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
    lock(&signal).phase = Some(Phase::Starting);
    let stdin: Arc<Mutex<Option<ChildStdin>>> = Arc::new(Mutex::new(None));
    let sink_stdin = Arc::clone(&stdin);
    let sink_signal = Arc::clone(&signal);
    let sink_change = Arc::clone(&on_change);
    let sink: child::LineSink = Box::new(move |line: OutputLine| {
        let event = output::classify(&line.text);
        {
            let mut shared = lock(&sink_signal);
            shared.last_output = Some(Instant::now());
            shared.lines += 1;
            shared.console.push(&line.text);
            // Before anyone can join, so no player wrote the line.
            if shared.phase == Some(Phase::Starting) {
                failure::note(&mut shared.problems, &line.text);
            }
            let Some(event) = event else {
                return;
            };
            match event {
                Event::Ready => shared.done_line = true,
                Event::BindFailed => shared.bind_failed = true,
                Event::EulaRequired => shared.eula_required = true,
                Event::Joined { nick, local_port } => {
                    keep_out_strangers(Arc::clone(&sink_stdin), nick.clone(), local_port, port);
                    shared.players.insert(local_port, nick);
                }
                Event::Stranger { nick } => kick(&sink_stdin, &nick),
                Event::Left { nick } => shared.players.retain(|_, n| *n != nick),
                Event::Saved => shared.saves += 1,
                Event::SavesOff => shared.saves_off = Some(shared.saves),
                Event::Behind => shared.behind.add(Instant::now()),
                Event::Advancement { nick, kind, title } => {
                    if shared.made.len() < MADE_KEPT {
                        shared.made.push(Made { nick, kind, title });
                    }
                    return;
                }
            }
        }
        sink_signal.1.notify_all();
        sink_change();
    });

    let exit_signal = Arc::clone(&signal);
    let exit_root = root.clone();
    let (world_id, operation_id) = (world.id, launch.operation_id.clone());
    let exit_operation = operation_id.clone();
    let on_exit = move |outcome: ChildOutcome| {
        let clean = {
            let mut shared = lock(&exit_signal);
            let clean = shared.stop_requested
                && !shared.killed
                && outcome.status.as_ref().is_ok_and(|s| s.success());
            if !clean && shared.error.is_none() && !shared.stop_requested {
                shared.error = Some(ErrorCode::GameExitedWithError);
            }
            if !clean {
                console::keep_ended(world_id, &shared.console);
            }
            clean
        };
        receipt::clear(&exit_root, &exit_operation);
        // Written before the exit is told, so whoever waited for it (a
        // backup after play) finds world.json final.
        finish_world(&exit_root, world_id, clean);
        {
            let mut shared = lock(&exit_signal);
            shared.exited = Some(clean);
            shared.phase = Some(Phase::Exited);
            shared.players.clear();
        }
        drop(permit);
        exit_signal.1.notify_all();
        on_change();
    };

    let (spawned, spawned_at) = (Instant::now(), SystemTime::now());
    let (supervised, child_stdin) = child::spawn_with_stdin(command, sink, || {}, on_exit)
        .map_err(|e| {
            crate::sandbox::start_failed();
            set_mutation(root, world.id, None);
            LauncherError::from_io(&e, "Starting the world server")
        })?;
    *stdin.lock().unwrap_or_else(PoisonError::into_inner) = Some(child_stdin);
    // In the walls the child is not Java: on Linux their stand-in, on
    // Windows the launcher's own starter, which runs Java as the server's account
    // below it. The receipt names that Java, so a restarted launcher finds it.
    let java_pid = if applied.stands_in() || (cfg!(windows) && applied.closed()) {
        crate::launch::advanced::java_below(
            supervised.pid(),
            &launch.java.path,
            Duration::from_secs(5),
        )
        .unwrap_or_else(|| supervised.pid())
    } else {
        supervised.pid()
    };
    receipt::record(
        root,
        &receipt::Spawned {
            world_id: world.id,
            operation_id: &operation_id,
            pid: java_pid,
            executable: &launch.java.path,
            port,
            rcon_port,
            rcon_password: &binding.rcon_password,
        },
    );
    Ok(HostedServer {
        world_id,
        operation_id,
        port,
        key,
        protocol: AtomicI32::new(0),
        supervised,
        java_pid,
        stdin,
        signal,
        spawned,
        spawned_at,
        server_dir: root.world_server_dir(world_id),
        rcon_port,
        rcon_password: binding.rcon_password,
        rcon: Mutex::new(None),
        heap_mib: launch.server_heap_mib,
        commands: world.settings.commands.clone(),
    })
}

/// The server listens on loopback, which every user of the computer shares,
/// and knows players only by nick: a login from another user's program (not
/// this launcher's bridge, not the owner's game) is kicked at once.
fn keep_out_strangers(
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    nick: Nick,
    peer_port: u16,
    server_port: u16,
) {
    let _ = std::thread::Builder::new()
        .name("world-peer".to_owned())
        .spawn(move || {
            if crate::tunnel::peer::owner(peer_port, server_port)
                != crate::tunnel::peer::Owner::Other
            {
                return;
            }
            kick(&stdin, &nick);
        });
}

/// Kicks `nick` through the server's console.
fn kick(stdin: &Mutex<Option<ChildStdin>>, nick: &Nick) {
    let mut stdin = stdin.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(writer) = stdin.as_mut() {
        // A nick is letters, digits and underscores: a single safe word.
        let _ = writer
            .write_all(format!("kick {}\n", nick.as_str()).as_bytes())
            .and_then(|()| writer.flush());
    }
}

/// How waiting for a start ended.
#[derive(Debug, PartialEq, Eq)]
enum Waited {
    Done,
    BindFailed,
    EulaRequired,
    Exited,
    /// Nothing written for the whole silence.
    Silent,
    /// Still not ready at the limit.
    TooLong,
}

/// Waits for the `Done (` line or the start's end: a server is given time as
/// long as it writes, up to `limit` from `spawned`.
fn wait_start(signal: &Signal, spawned: Instant, silence: Duration, limit: Duration) -> Waited {
    let mut shared = lock(signal);
    loop {
        if shared.bind_failed {
            return Waited::BindFailed;
        }
        if shared.eula_required {
            return Waited::EulaRequired;
        }
        if shared.exited.is_some() {
            return Waited::Exited;
        }
        if shared.done_line {
            return Waited::Done;
        }
        let now = Instant::now();
        let quiet_until = shared.last_output.unwrap_or(spawned).max(spawned) + silence;
        let limit_at = spawned + limit;
        if now >= limit_at {
            return Waited::TooLong;
        }
        if now >= quiet_until {
            return Waited::Silent;
        }
        // Lines do not wake the wait: it looks again when the silence would end.
        shared = signal
            .1
            .wait_timeout(shared, quiet_until.min(limit_at) - now)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

/// Waits for a stopping server to exit: `grace` from the stop, or from its last
/// write to `level` or line while it saves, up to `limit` in all. None when it
/// did not exit.
fn wait_stop(signal: &Signal, level: &Path, grace: Duration, limit: Duration) -> Option<bool> {
    let asked = Instant::now();
    let mut until = asked + grace;
    loop {
        if let Some(clean) = wait_exited(signal, until.saturating_duration_since(Instant::now())) {
            return Some(clean);
        }
        let now = Instant::now();
        let left = (asked + limit).saturating_duration_since(now);
        let line = lock(signal)
            .last_output
            .map_or(Duration::MAX, |at| at.elapsed());
        let quiet = line.min(written_ago(level));
        if left.is_zero() || quiet >= grace {
            return None;
        }
        until = now + (grace - quiet).min(left);
    }
}

/// How long ago anything under `level` last changed, a few folders down; MAX
/// when nothing could be read. Metadata through the path, not the folder
/// listing: Windows lists the time of a file still open for writing late.
fn written_ago(level: &Path) -> Duration {
    let mut newest = None::<SystemTime>;
    let mut folders = vec![(level.to_path_buf(), 0)];
    let mut seen = 0;
    'walk: while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > LEVEL_ENTRIES {
                break 'walk;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() && depth + 1 < LEVEL_DEPTH {
                folders.push((path, depth + 1));
            } else if meta.is_file()
                && let Ok(modified) = meta.modified()
            {
                newest = newest.max(Some(modified));
            }
        }
    }
    // A time ahead of the clock counts as now.
    newest.map_or(Duration::MAX, |at| {
        SystemTime::now()
            .duration_since(at)
            .unwrap_or(Duration::ZERO)
    })
}

/// Waits for the process to exit and its exit to be recorded.
fn wait_exited(signal: &Signal, timeout: Duration) -> Option<bool> {
    let until = Instant::now() + timeout;
    let mut shared = lock(signal);
    loop {
        if let Some(clean) = shared.exited {
            return Some(clean);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        shared = signal
            .1
            .wait_timeout(shared, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

impl HostedServer {
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The line a connection of `who` (a nick, or `mark::PING` for the launcher's
    /// own status ping) starts with, made now; the gate closes any other.
    pub fn mark(&self, who: &str) -> Option<Vec<u8>> {
        self.key.line(who)
    }

    /// A status ping through the gate.
    fn ping(&self, protocol: i32) -> Option<super::ping::Status> {
        let mark = self.mark(PING)?;
        super::ping::status_after(self.port, protocol, PING_TIMEOUT, &mark)
    }

    /// The game protocol of the server's version, known once it is ready.
    pub fn protocol(&self) -> i32 {
        self.protocol.load(Ordering::Acquire)
    }

    pub fn world_id(&self) -> WorldId {
        self.world_id
    }

    /// The choice of "Commands in the game" this run started with.
    pub fn commands(&self) -> &super::ops::Commands {
        &self.commands
    }

    /// How the server keeps up, for the owner's room: a short RCON command on
    /// a version that has it, and the process's memory. Blocks briefly.
    pub fn health(&self) -> health::Health {
        let (ready, behind) = {
            let mut shared = lock(&self.signal);
            let ready = shared.phase == Some(Phase::Ready) && shared.exited.is_none();
            (ready, shared.behind.count(Instant::now()))
        };
        let tick = (ready && self.protocol() >= health::TICK_QUERY_PROTOCOL)
            .then(|| self.rcon_command("tick query"))
            .flatten()
            .and_then(|answer| health::tick_query(&answer));
        health::Health {
            tps: tick.map(|(rate, average)| health::tps(rate, average)),
            tick_us: tick.map(|(_, average)| health::tick_us(average)),
            memory_mib: ready.then(|| health::memory_mib(self.java_pid)).flatten(),
            heap_mib: self.heap_mib,
            behind,
        }
    }

    /// One command over the kept RCON connection; a failed one is closed and
    /// opened again at the next.
    fn rcon_command(&self, command: &str) -> Option<String> {
        let mut rcon = self.rcon.lock().unwrap_or_else(PoisonError::into_inner);
        if rcon.is_none() {
            *rcon = rcon::Rcon::connect(self.rcon_port, &self.rcon_password, PING_TIMEOUT).ok();
        }
        let answer = rcon.as_mut()?.command(command);
        if answer.is_err() {
            *rcon = None;
        }
        answer.ok()
    }

    pub fn status(&self) -> HostStatus {
        let shared = lock(&self.signal);
        HostStatus {
            world_id: self.world_id,
            operation_id: self.operation_id.clone(),
            phase: shared.phase.unwrap_or(Phase::Starting),
            players: shared
                .players
                .values()
                .map(|n| n.as_str().to_owned())
                .collect(),
            clean: shared.exited,
            error: shared.error,
        }
    }

    /// The advancements players made since this was last asked.
    pub fn take_advancements(&self) -> Vec<Made> {
        std::mem::take(&mut lock(&self.signal).made)
    }

    /// Waits until the server accepts players, or fails. A server that writes
    /// nothing for `silence`, or is not ready after [`STARTUP_LIMIT`], is
    /// stopped. A failed start says which mod it failed on where the loader or
    /// a crash report of this start names one.
    pub fn wait_ready(&self, silence: Duration) -> LauncherResult<()> {
        match wait_start(&self.signal, self.spawned, silence, STARTUP_LIMIT) {
            Waited::Done => {}
            Waited::BindFailed => {
                self.force_stop();
                return Err(server_error(
                    ErrorCode::AppBusy,
                    "Another program is using the world's port. Start the world again.",
                )
                .with_detail(super::app::BUSY_WITH, "port"));
            }
            Waited::EulaRequired => {
                return Err(server_error(
                    ErrorCode::InvalidInput,
                    "Accept the Minecraft EULA to host this world.",
                ));
            }
            Waited::Exited => {
                return Err(self.why_not_started(server_error(
                    ErrorCode::GameExitedWithError,
                    "The world server stopped while starting.",
                )));
            }
            Waited::Silent => {
                self.stop(STOP_GRACE);
                return Err(self.why_not_started(server_error(
                    ErrorCode::OperationInterrupted,
                    "The world server stopped responding while it was starting.",
                )));
            }
            Waited::TooLong => {
                self.stop(STOP_GRACE);
                return Err(self.why_not_started(server_error(
                    ErrorCode::OperationInterrupted,
                    "The world server didn’t start within 20 minutes.",
                )));
            }
        }
        let ping_until = Instant::now() + PING_WINDOW;
        while Instant::now() < ping_until && !self.supervised.has_exited() {
            // Only a server whose gate is on takes the mark line off and answers.
            if let Some(protocol) = self
                .ping(ANY_PROTOCOL)
                .filter(|s| GAME_PROTOCOLS.contains(&s.protocol))
                .and_then(|s| i32::try_from(s.protocol).ok())
            {
                self.protocol.store(protocol, Ordering::Release);
                let mut shared = lock(&self.signal);
                if shared.phase == Some(Phase::Starting) {
                    shared.phase = Some(Phase::Ready);
                }
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        self.stop(STOP_GRACE);
        Err(server_error(
            ErrorCode::GameExitedWithError,
            "The world server started but isn’t responding.",
        ))
    }

    /// What the loader and this start's crash reports say, in place of
    /// `otherwise` when they name a mod.
    fn why_not_started(&self, otherwise: LauncherError) -> LauncherError {
        let (mut problems, lines, quiet) = {
            let shared = lock(&self.signal);
            let quiet = shared.last_output.unwrap_or(self.spawned).elapsed();
            (shared.problems.clone(), shared.lines, quiet.as_secs())
        };
        // How far the server got: numbers only, for support.
        let otherwise = otherwise
            .with_detail("serverLines", lines)
            .with_detail("serverQuietSeconds", quiet);
        for problem in failure::crash_reports(&self.server_dir, self.spawned_at) {
            if !problems.contains(&problem) {
                problems.push(problem);
            }
        }
        failure::chief(&problems, &self.mod_files()).map_or(otherwise, failure::explain)
    }

    /// The names of the files in the server's `mods` folder.
    fn mod_files(&self) -> Vec<String> {
        std::fs::read_dir(self.server_dir.join("mods"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .take(4096)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The mod this run's crash reports blame, by its name or ID.
    pub fn crash_mod(&self) -> Option<String> {
        let problems = failure::crash_reports(&self.server_dir, self.spawned_at);
        let by = failure::chief(&problems, &self.mod_files())?.by()?;
        Some(by.name.clone().unwrap_or_else(|| by.id.clone()))
    }

    /// The console's lines numbered above `after`.
    pub fn console(&self, after: u64) -> ConsoleLines {
        lock(&self.signal).console.since(after)
    }

    /// A command the owner typed in the console ([`console::command`]).
    pub fn console_command(&self, text: &str) -> LauncherResult<()> {
        let command = console::command(text)?;
        self.write_line(&command)
    }

    /// Sends one console command through stdin.
    pub fn command(&self, command: &str) -> LauncherResult<()> {
        if !rcon::valid_command(command) {
            return Err(LauncherError::invalid_input(
                "That server command isn’t valid.",
            ));
        }
        self.write_line(command)
    }

    fn write_line(&self, command: &str) -> LauncherResult<()> {
        let mut stdin = self.stdin.lock().unwrap_or_else(PoisonError::into_inner);
        let writer = stdin.as_mut().ok_or_else(|| {
            server_error(
                ErrorCode::GameExitedWithError,
                "The world server is stopping.",
            )
        })?;
        writer
            .write_all(format!("{command}\n").as_bytes())
            .and_then(|()| writer.flush())
            .map_err(|_| {
                server_error(
                    ErrorCode::GameExitedWithError,
                    "The world server isn’t running.",
                )
            })
    }

    /// Asks the server to save and stop, waits up to `grace` from the stop or
    /// from its last write while it saves (at most [`STOP_LIMIT`]), then force
    /// stops. Returns whether it stopped cleanly.
    pub fn stop(&self, grace: Duration) -> bool {
        {
            let mut shared = lock(&self.signal);
            if shared.exited.is_none() {
                shared.stop_requested = true;
                shared.phase = Some(Phase::Stopping);
            }
        }
        let _ = self.command("stop");
        // Closing stdin is also a stop request for the server's console reader.
        self.stdin
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(clean) = wait_stop(
            &self.signal,
            &self.server_dir.join(LEVEL_DIR),
            grace,
            STOP_LIMIT,
        ) {
            return clean;
        }
        self.force_stop();
        self.wait_exit(Duration::from_secs(10)).unwrap_or(false)
    }

    /// Whether the ready server froze: it wrote nothing for `quiet`
    /// and does not answer a status ping. A server that saves for a backup
    /// writes its lines, so it is not taken for frozen.
    pub fn hung(&self, quiet: Duration) -> bool {
        {
            let shared = lock(&self.signal);
            if shared.phase != Some(Phase::Ready) || shared.exited.is_some() {
                return false;
            }
            if shared.last_output.unwrap_or(self.spawned).elapsed() < quiet {
                return false;
            }
        }
        let protocol = self.protocol.load(Ordering::Acquire);
        self.ping(protocol).is_none()
    }

    /// Asks the frozen server for a snapshot of its threads, into its
    /// own output as a hung game's (launch/hang.rs). True when one was asked for.
    pub fn thread_dump(&self, root: &DataRoot) -> bool {
        let Some(own) = receipt::read(root).filter(|r| r.operation_id == self.operation_id) else {
            return false;
        };
        let record = crate::launch::orphan::ActiveRunRecord {
            schema_version: 1,
            run_id: own.operation_id.clone(),
            instance_id: crate::storage::paths::InstanceId::generate(),
            pid: own.pid,
            process_start: own.process_start,
            boot_id: own.boot_id.clone(),
            executable: own.executable.clone(),
            started_at: own.started_at,
        };
        crate::launch::hang::snapshot(&record, &self.server_dir)
    }

    /// Whether the server exited by itself: neither asked to stop nor killed.
    pub fn crashed(&self) -> bool {
        let shared = lock(&self.signal);
        shared.exited == Some(false) && !shared.stop_requested && !shared.killed
    }

    /// Has the server write the world to disk and hold further writes while
    /// `work` runs, for a backup while it plays (`save-off`, `save-all flush`,
    /// then `save-on` whatever happened). Fails without running `work` when the
    /// server does not say it saved within `wait`.
    pub fn with_saves_held<T>(
        &self,
        wait: Duration,
        work: impl FnOnce() -> T,
    ) -> LauncherResult<T> {
        let before = {
            let mut shared = lock(&self.signal);
            shared.saves_off = None;
            shared.saves
        };
        self.command("save-off")?;
        let saved = self.command("save-all flush").and_then(|()| {
            let deadline = Instant::now() + wait;
            let mut shared = lock(&self.signal);
            // The save that counts comes after `save-off` took effect: one the
            // owner asked for just before can end first, while the world is
            // still being written. A server that does not say `save-off` took
            // effect is believed a moment after any save.
            let mut unconfirmed: Option<Instant> = None;
            loop {
                match shared.saves_off {
                    Some(off) if shared.saves > off => break,
                    None if shared.saves > before => {
                        let since = *unconfirmed.get_or_insert_with(Instant::now);
                        if since.elapsed() >= SAVES_OFF_WAIT {
                            break;
                        }
                    }
                    _ => {}
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if shared.exited.is_some() || left.is_zero() {
                    return Err(server_error(
                        ErrorCode::OperationInterrupted,
                        "The world server didn’t save the world in time.",
                    ));
                }
                shared = self
                    .signal
                    .1
                    .wait_timeout(shared, left.min(Duration::from_millis(200)))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            Ok(())
        });
        let result = saved.map(|()| work());
        let _ = self.command("save-on");
        result
    }

    /// Kills the process; the run is recorded as unclean.
    pub fn force_stop(&self) {
        {
            let mut shared = lock(&self.signal);
            if shared.exited.is_some() {
                return;
            }
            shared.killed = true;
            shared.phase = Some(Phase::Stopping);
        }
        self.supervised.kill();
    }

    /// Waits for the process to exit and its exit to be recorded.
    pub fn wait_exit(&self, timeout: Duration) -> Option<bool> {
        wait_exited(&self.signal, timeout)
    }
}

/// Stops a server that outlived a core restart through its recorded RCON
/// port and password, after re-checking the process identity. Never kills.
/// A server before 1.16 can lose its RCON listener at start (a race in the
/// server); such a survivor is only watched until it exits.
pub fn stop_survivor(survivor: &receipt::ServerReceipt) -> bool {
    if !survivor.is_alive() {
        return false;
    }
    let password: SecretString = survivor.rcon_password();
    rcon::Rcon::connect(survivor.rcon_port, &password, PING_TIMEOUT)
        .and_then(|mut r| r.command("stop"))
        .is_ok()
}

/// Poll interval while waiting for a surviving server to exit.
pub const SURVIVOR_POLL: Duration = Duration::from_secs(2);

/// At startup: a server that outlived the previous core keeps the hosting
/// permit until it exits, so nothing replaces files its Java reads. Returns its
/// receipt, for a later stop through [`stop_survivor`].
pub fn watch_survivor(
    root: &DataRoot,
    activity: &crate::state::activity::ActivityRegistry,
) -> Option<receipt::ServerReceipt> {
    let survivor = receipt::survivor(root)?;
    let permit = activity
        .try_acquire_hosting(survivor.world_id.uuid(), survivor.operation_id.clone())
        .ok()?;
    let (root, watched) = (root.clone(), survivor.clone());
    *crate::sync::lock(&SURVIVING) = Some(survivor.world_id);
    let watching = std::thread::Builder::new()
        .name("world-survivor".into())
        .spawn(move || {
            while watched.is_alive() {
                std::thread::sleep(SURVIVOR_POLL);
            }
            receipt::clear(&root, &watched.operation_id);
            // Its exit code is not known; the save is checked as after a crash.
            finish_world(&root, watched.world_id, false);
            *crate::sync::lock(&SURVIVING) = None;
            drop(permit);
        });
    if watching.is_err() {
        *crate::sync::lock(&SURVIVING) = None;
        return None;
    }
    Some(survivor)
}

/// How long a save is waited on for word that `save-off` took effect.
const SAVES_OFF_WAIT: Duration = Duration::from_secs(2);

/// The world whose server outlived the previous launcher and still runs.
static SURVIVING: std::sync::Mutex<Option<WorldId>> = std::sync::Mutex::new(None);

/// Whether `world`'s server outlived the previous launcher and still writes
/// it: no restore, copy or other change of the world runs beside it.
pub fn survivor_writes(world: WorldId) -> bool {
    *crate::sync::lock(&SURVIVING) == Some(world)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_free_distinct_and_below_the_ephemeral_ranges() {
        // A port is free when picked, not held: on our runners (several on one
        // machine, their world servers binding from the same range) one can be
        // taken a moment later. Only a few of the 64 may refuse, and only so.
        let mut refused = 0;
        for _ in 0..32 {
            let (a, b) = pick_ports().unwrap();
            assert_ne!(a, b);
            for port in [a, b] {
                assert!(WORLD_PORTS.contains(&port) && !USUAL_SERVER_PORTS.contains(&port));
                assert!(port < 32768, "below every ephemeral range");
                match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => refused += 1,
                    Err(error) => panic!("{error}"),
                }
            }
        }
        assert!(refused <= 2, "{refused} of 64 picked ports were taken");
    }

    #[test]
    fn an_occupied_port_is_never_chosen() {
        // Every 16th port of the range, held by another listener.
        let held: Vec<TcpListener> = WORLD_PORTS
            .step_by(16)
            .filter_map(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok())
            .collect();
        let taken: Vec<u16> = held
            .iter()
            .map(|l| l.local_addr().unwrap().port())
            .collect();
        assert!(taken.len() > 100);
        for _ in 0..64 {
            let (a, b) = pick_ports().unwrap();
            assert!(!taken.contains(&a) && !taken.contains(&b));
        }
    }

    fn signal() -> Signal {
        Arc::new((Mutex::new(Shared::default()), Condvar::new()))
    }

    #[test]
    fn a_start_has_time_while_the_server_writes() {
        let silence = Duration::from_millis(300);
        // Writing for a second, then quiet: stopped one silence after the
        // last line, well past a fixed deadline of one silence.
        let writing = signal();
        let spawned = Instant::now();
        let writer = {
            let writing = Arc::clone(&writing);
            std::thread::spawn(move || {
                while spawned.elapsed() < Duration::from_secs(1) {
                    lock(&writing).last_output = Some(Instant::now());
                    std::thread::sleep(Duration::from_millis(50));
                }
            })
        };
        assert_eq!(
            wait_start(&writing, spawned, silence, Duration::from_secs(10)),
            Waited::Silent
        );
        let waited = spawned.elapsed();
        assert!(waited >= Duration::from_secs(1) + silence / 2, "{waited:?}");
        assert!(waited < Duration::from_secs(5), "{waited:?}");
        writer.join().unwrap();

        // Writing without end: stopped at the limit.
        let busy = signal();
        let spawned = Instant::now();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer = {
            let (busy, stop) = (Arc::clone(&busy), Arc::clone(&stop));
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    lock(&busy).last_output = Some(Instant::now());
                    std::thread::sleep(Duration::from_millis(20));
                }
            })
        };
        assert_eq!(
            wait_start(&busy, spawned, silence, Duration::from_millis(900)),
            Waited::TooLong
        );
        assert!(spawned.elapsed() >= Duration::from_millis(900));
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();

        // Never a line: one silence from spawn.
        let quiet = signal();
        let spawned = Instant::now();
        assert_eq!(
            wait_start(&quiet, spawned, silence, Duration::from_secs(10)),
            Waited::Silent
        );
        assert!(spawned.elapsed() >= silence);
    }

    /// Rewrites `file` every 20 ms until `until` passes or `stop` is set; the
    /// thread answers its longest pause between two writes.
    fn saving(
        file: PathBuf,
        until: Duration,
        stop: Arc<std::sync::atomic::AtomicBool>,
    ) -> std::thread::JoinHandle<Duration> {
        let started = Instant::now();
        std::thread::spawn(move || {
            // From before the spawn: a thread started late was held back too.
            let mut last = started;
            let mut longest = Duration::ZERO;
            while started.elapsed() < until && !stop.load(Ordering::Relaxed) {
                std::fs::write(&file, started.elapsed().as_nanos().to_string()).unwrap();
                longest = longest.max(last.elapsed());
                last = Instant::now();
                std::thread::sleep(Duration::from_millis(20));
            }
            longest
        })
    }

    /// How far the machine fell out of step while a wait went on: the writer's
    /// longest pause, or how far the wall clock (file times) moved apart from the
    /// monotonic one. A busy CI machine can hold the writer back past a grace, or
    /// set its clock: then the files really were quiet, and a stop forced early is
    /// what the code should do.
    fn out_of_step(pause: Duration, wall: SystemTime, asked: Instant) -> Duration {
        let walled = wall.elapsed().unwrap_or(Duration::ZERO);
        pause.max(walled.abs_diff(asked.elapsed()))
    }

    #[test]
    fn a_stop_has_time_while_the_server_saves() {
        // A grace well above how long a busy CI machine holds a thread back:
        // with 300 ms a writer paused that long already read as a finished save.
        let grace = Duration::from_secs(1);
        let dir = tempfile::tempdir().unwrap();
        let level = dir.path().join("world");
        // Region files of a datapack's dimension, five folders down.
        let region = level.join("dimensions/pack/sky/region");
        std::fs::create_dir_all(&region).unwrap();
        let file = region.join("r.0.0.mca");
        std::fs::write(&file, b"").unwrap();
        let never = Arc::new(std::sync::atomic::AtomicBool::new(false));

        // Nothing written since: forced one grace after the stop.
        std::thread::sleep(grace);
        let asked = Instant::now();
        assert_eq!(wait_stop(&signal(), &level, grace, STOP_LIMIT), None);
        let waited = asked.elapsed();
        assert!(
            waited >= grace && waited < grace + Duration::from_secs(4),
            "{waited:?}"
        );

        // Saving for three seconds: forced one grace after the last write, well
        // past a fixed deadline of one grace.
        let (wall, asked) = (SystemTime::now(), Instant::now());
        let writer = saving(file.clone(), Duration::from_secs(3), Arc::clone(&never));
        assert_eq!(wait_stop(&signal(), &level, grace, STOP_LIMIT), None);
        let waited = asked.elapsed();
        let stepped = out_of_step(writer.join().unwrap(), wall, asked);
        assert!(
            waited >= Duration::from_secs(3) + grace / 2 || stepped >= grace / 2,
            "{waited:?}, out of step {stepped:?}"
        );
        assert!(waited < Duration::from_secs(10), "{waited:?}");

        // Saving, then exiting: the exit ends the wait, past a fixed deadline of
        // one grace and while the save still goes on.
        let shared = signal();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = Instant::now();
        let writer = saving(file.clone(), Duration::MAX, Arc::clone(&stop));
        let exits = {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                lock(&shared).exited = Some(true);
                shared.1.notify_all();
            })
        };
        assert_eq!(wait_stop(&shared, &level, grace, STOP_LIMIT), Some(true));
        assert!(asked.elapsed() < Duration::from_secs(6));
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        exits.join().unwrap();

        // Saving without end: forced at the limit.
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (wall, asked) = (SystemTime::now(), Instant::now());
        let writer = saving(file, Duration::MAX, Arc::clone(&stop));
        let limit = Duration::from_millis(2500);
        assert_eq!(wait_stop(&signal(), &level, grace, limit), None);
        let waited = asked.elapsed();
        stop.store(true, Ordering::Relaxed);
        let stepped = out_of_step(writer.join().unwrap(), wall, asked);
        assert!(
            (waited >= limit || stepped >= grace / 2) && waited < limit + Duration::from_secs(4),
            "{waited:?}, out of step {stepped:?}"
        );

        // Lines count as much as writes; a missing save is never written.
        let talking = signal();
        lock(&talking).last_output = Some(Instant::now());
        let missing = dir.path().join("missing");
        assert_eq!(written_ago(&missing), Duration::MAX);
        let asked = Instant::now();
        assert_eq!(wait_stop(&talking, &missing, grace, STOP_LIMIT), None);
        assert!(asked.elapsed() < grace + Duration::from_secs(4));
    }

    #[test]
    fn a_start_ends_on_what_the_server_said() {
        for (set, expected) in [
            (
                (|s: &mut Shared| s.done_line = true) as fn(&mut Shared),
                Waited::Done,
            ),
            (|s| s.bind_failed = true, Waited::BindFailed),
            (|s| s.eula_required = true, Waited::EulaRequired),
            (|s| s.exited = Some(false), Waited::Exited),
        ] {
            let shared = signal();
            let spawned = Instant::now();
            let later = {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(100));
                    set(&mut lock(&shared));
                    shared.1.notify_all();
                })
            };
            assert_eq!(
                wait_start(&shared, spawned, Duration::from_secs(30), STARTUP_LIMIT),
                expected
            );
            assert!(spawned.elapsed() < Duration::from_secs(10));
            later.join().unwrap();
        }
    }

    #[test]
    fn arguments_bound_the_heap_and_take_no_input_from_the_world() {
        let args = arguments(
            Path::new("/data/shared/servers/x/server.jar"),
            &Main::Jar,
            2048,
            None,
            8,
        );
        assert_eq!(
            args,
            [
                "-Xms1024M",
                "-Xmx2048M",
                "-Dfile.encoding=UTF-8",
                "-Dlog4j.configurationFile=launcher-log4j2.xml",
                "-Dlog4j2.formatMsgNoLookups=true",
                "-jar",
                "/data/shared/servers/x/server.jar",
                "--nogui"
            ]
        );
        // The certificates Java trusts, before the server's class.
        let trusted = arguments(
            Path::new("/data/shared/servers/x/server.jar"),
            &Main::Jar,
            2048,
            Some(Path::new("/data/java-trust.jks")),
            8,
        );
        assert_eq!(
            trusted[5..8],
            [
                "-Djavax.net.ssl.trustStore=/data/java-trust.jks",
                "-Djavax.net.ssl.trustStoreType=JKS",
                "-jar",
            ]
        );
    }

    #[test]
    fn a_server_on_java_17_or_later_has_the_base64_switch_before_its_class() {
        let jar = Path::new("/data/shared/servers/x/server.jar");
        let modern = arguments(jar, &Main::Jar, 2048, None, 21);
        let switch = modern.iter().position(|a| a == "-XX:-UseBASE64Intrinsics");
        let class = modern.iter().position(|a| a == "-jar");
        if cfg!(target_arch = "x86_64") {
            assert!(switch.unwrap() < class.unwrap());
        } else {
            assert_eq!(switch, None);
        }
        let legacy = arguments(jar, &Main::Jar, 2048, None, 8);
        assert!(!legacy.iter().any(|a| a == "-XX:-UseBASE64Intrinsics"));
    }

    #[test]
    fn a_loader_server_starts_its_class_with_its_libraries() {
        let classpath = [
            std::path::PathBuf::from("/data/shared/maven/a.jar"),
            std::path::PathBuf::from("/data/shared/maven/b.jar"),
        ];
        let args = arguments(
            Path::new("/data/shared/servers/x/server.jar"),
            &Main::Loader {
                kind: LoaderKind::Fabric,
                main_class: "net.fabricmc.loader.impl.launch.knot.KnotServer",
                classpath: &classpath,
            },
            3072,
            None,
            8,
        );
        let separator = if cfg!(windows) { ";" } else { ":" };
        assert_eq!(
            args[5..],
            [
                "-Dfabric.gameJarPath=/data/shared/servers/x/server.jar".to_owned(),
                "-cp".to_owned(),
                format!("/data/shared/maven/a.jar{separator}/data/shared/maven/b.jar"),
                "net.fabricmc.loader.impl.launch.knot.KnotServer".to_owned(),
                "--nogui".to_owned(),
            ]
        );
        assert!(!args.iter().any(|a| a == "-jar"));

        let quilt = arguments(
            Path::new("/data/shared/servers/x/server.jar"),
            &Main::Loader {
                kind: LoaderKind::Quilt,
                main_class: "org.quiltmc.loader.impl.launch.knot.KnotServer",
                classpath: &classpath,
            },
            3072,
            None,
            8,
        );
        assert_eq!(
            quilt[5],
            "-Dloader.gameJarPath=/data/shared/servers/x/server.jar"
        );
        assert_eq!(quilt[8], "org.quiltmc.loader.impl.launch.knot.KnotServer");

        // NeoForge: its own start arguments after the launcher's, its log
        // files kept empty, no game JAR property.
        let tokens = [
            "-p".to_owned(),
            "/data/shared/maven/a.jar".to_owned(),
            "cpw.mods.bootstraplauncher.BootstrapLauncher".to_owned(),
        ];
        let neoforge = arguments(
            Path::new("/data/shared/servers/x/server.jar"),
            &Main::Arguments(&tokens),
            3072,
            None,
            8,
        );
        assert_eq!(&neoforge[..2], ["-Xms1024M", "-Xmx3072M"]);
        assert_eq!(
            &neoforge[5..],
            [
                "-Dforge.logging.file.level=off",
                "-Dforge.logging.debugFile.level=off",
                "-p",
                "/data/shared/maven/a.jar",
                "cpw.mods.bootstraplauncher.BootstrapLauncher",
                "--nogui",
            ]
        );
    }
}
