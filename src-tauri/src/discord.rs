//! The game in the player's Discord status.
//!
//! While a game runs, the launcher tells the Discord app on this computer what
//! is played: «Minecraft 1.21.4 · Fabric», the time since the start, our icon
//! and a button "Download the launcher" that the player's friends see. The build's
//! name and the server are shown only when the player turns them on. Discord
//! is reached only through its local channel (`\\.\pipe\discord-ipc-N` on
//! Windows, a `discord-ipc-N` socket on Linux and macOS); nothing goes to our
//! servers. Without Discord nothing happens, and the status goes when the game
//! ends or the switch in Settings → Privacy is turned off.
//!
//! The Discord application ID is build configuration
//! (`LAUNCHER_DISCORD_APP_ID`); without one the status is never sent.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;

use crate::state::AppState;
use crate::state::dto::RunState;

/// The Discord application this build speaks as, digits only: signed `discord-config`
/// kill-switch or override when present and valid, else the build-time
/// `LAUNCHER_DISCORD_APP_ID`.
pub fn app_id() -> Option<String> {
    let built_in = option_env!("LAUNCHER_DISCORD_APP_ID").and_then(valid_app_id);
    crate::signed_data::discord_config::resolve(built_in)
}

/// A Discord snowflake: 17 to 20 digits.
fn valid_app_id(id: &str) -> Option<&str> {
    let id = id.trim();
    ((17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// The art key uploaded to the Discord application (Rich Presence → Art Assets).
const ICON: &str = "logo";
/// Discord's limit for each line of the status, in characters.
const MAX_LINE: usize = 128;
/// Discord's limit for a button's label.
const MAX_LABEL: usize = 32;
/// A frame from Discord larger than this ends the connection.
const MAX_FRAME: u32 = 64 * 1024;
/// Waits for Discord: connecting, and each answer.
const ANSWER: Duration = Duration::from_secs(5);
/// While a game runs and Discord is not there, look again this often.
const RETRY: Duration = Duration::from_secs(20);
/// While connected, the status is sent again this often, so a Discord that
/// restarted shows it again (Discord allows 5 in 20 seconds).
const RESEND: Duration = Duration::from_secs(60);
/// Channel numbers Discord may listen on.
const CHANNELS: u8 = 10;
/// How long the last advancement shows in the status.
pub const ADVANCEMENT_SHOWN: Duration = Duration::from_secs(10 * 60);

/// What the status shows. Every line is already bounded and clean.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub details: String,
    pub state: Option<String>,
    /// Unix seconds of the game's start.
    pub start: i64,
    pub button_label: String,
    pub button_url: String,
}

impl Activity {
    fn to_json(&self) -> Value {
        let mut activity = json!({
            "details": self.details,
            "timestamps": { "start": self.start },
            "assets": { "large_image": ICON, "large_text": "Minecraft: Java Edition" },
            "buttons": [{ "label": self.button_label, "url": self.button_url }],
            "instance": false,
        });
        if let Some(state) = &self.state {
            activity["state"] = json!(state);
        }
        activity
    }
}

/// What the player chose to show, from `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub on: bool,
    pub build_name: bool,
    pub server: bool,
}

/// The status for a running game, or `None` when nothing should show.
pub fn activity_for(state: &AppState) -> Option<Activity> {
    let settings = state.settings();
    let shown = Shown {
        on: settings.discord_presence,
        build_name: settings.discord_build_name,
        server: settings.discord_server,
    };
    let run = state.current_run()?;
    // A crash search's run is not shown.
    if run.state != RunState::Running || run.probe.is_some() {
        return None;
    }
    let instance = state.instance(run.instance_id?)?;
    build(
        shown,
        &Game {
            version: &instance.version_id,
            loader: instance.loader.as_ref().map(|l| l.kind.name()),
            build_name: &instance.display_name,
            // A world with friends runs through a local address: never shown.
            server: run
                .server
                .as_deref()
                .filter(|_| instance.world_room.is_none()),
            start: run.started_at.timestamp(),
        },
        settings.language.as_str(),
    )
}

/// The game as the status may tell it.
pub struct Game<'a> {
    pub version: &'a str,
    pub loader: Option<&'static str>,
    pub build_name: &'a str,
    pub server: Option<&'a str>,
    pub start: i64,
}

pub fn build(shown: Shown, game: &Game<'_>, language: &str) -> Option<Activity> {
    if !shown.on {
        return None;
    }
    let version = clean(game.version, 40);
    let details = match game.loader {
        Some(loader) => format!("Minecraft {version} · {loader}"),
        None => format!("Minecraft {version}"),
    };
    let mut parts = Vec::new();
    if shown.build_name {
        parts.push(clean(game.build_name, 64));
    }
    if shown.server
        && let Some(server) = game.server.and_then(public_server)
    {
        parts.push(server);
    }
    parts.retain(|part| part.chars().count() >= 2);
    let state = (!parts.is_empty()).then(|| clean(&parts.join(" · "), MAX_LINE));
    let (label, site) = button(language);
    Some(Activity {
        details: clean(&details, MAX_LINE),
        state,
        start: game.start.max(0),
        button_label: clean(label, MAX_LABEL),
        button_url: crate::external::site_page(&site, ""),
    })
}

/// The button in the player's language and the site's language for its link
/// (includes languages added through signed `help-pages`).
fn button(language: &str) -> (&'static str, String) {
    let label = crate::i18n::t(language, "discord.getLauncher");
    let langs = crate::external::site_languages();
    let refs: Vec<&str> = langs.iter().map(String::as_str).collect();
    let site = i18n_fmt::resolve_tag(language, &refs)
        .unwrap_or("en")
        .to_owned();
    (label, site)
}

/// One line: no control or formatting characters, spaces folded, at most
/// `max` characters.
fn clean(text: &str, max: usize) -> String {
    let folded: String = text
        .chars()
        .map(|c| {
            if c.is_control() || is_format(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words: Vec<&str> = folded.split_whitespace().collect();
    words.join(" ").chars().take(max).collect()
}

/// Bidirectional and invisible formatting characters, which could make the
/// status read other than it is.
fn is_format(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// A server address that is fine to show: not this computer or a home
/// network, which says nothing to friends and something about the player.
/// Only its host: a 26.4 code or parameters never reach Discord.
fn public_server(address: &str) -> Option<String> {
    let address = crate::launch::server::parse(address)?;
    let (host, port) = (address.host().to_owned(), address.port());
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        let private = match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_private()
                    || v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1])
            }
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        if private {
            return None;
        }
    } else if host == "localhost" || host.ends_with(".local") || host.ends_with(".lan") {
        return None;
    }
    Some(if port == 25565 {
        host
    } else {
        format!("{host}:{port}")
    })
}

/// What shows a quest the player finished, given its title.
pub type QuestShown = Box<dyn Fn(&str) + Send + Sync>;

/// What shows a quest the player finished: set once at start.
static QUEST_DONE: std::sync::OnceLock<QuestShown> = std::sync::OnceLock::new();

/// Sets what [`quest_done`] does; a second call changes nothing.
pub fn on_quest_done(show: QuestShown) {
    let _ = QUEST_DONE.set(show);
}

/// The player finished the quest `title` in a room this computer hosts: it
/// shows as an advancement does, when they chose so.
pub fn quest_done(title: &str) {
    if let Some(show) = QUEST_DONE.get() {
        show(title);
    }
}

/// The status keeper: one task that holds the connection to Discord.
pub struct Presence {
    wanted: watch::Sender<Option<Activity>>,
    /// The run, title and time of the player's last advancement.
    advancement: std::sync::Mutex<Option<(String, String, std::time::Instant)>>,
}

/// The status line with the last advancement added, when the player chose it.
pub fn with_advancement(mut activity: Activity, title: &str, language: &str) -> Activity {
    let label = crate::i18n::t(language, "discord.lastAdvancement");
    let line = format!("{label}: {}", clean(title, 64));
    let joined = match &activity.state {
        Some(state) => format!("{state} · {line}"),
        None => line,
    };
    activity.state = Some(clean(&joined, MAX_LINE));
    activity
}

impl Presence {
    /// Starts the task when this build has a Discord application.
    pub fn start() -> Arc<Self> {
        let (wanted, receiver) = watch::channel(None);
        if let Some(id) = app_id() {
            tauri::async_runtime::spawn(keep(
                id,
                receiver,
                connect_local,
                Waits {
                    retry: RETRY,
                    resend: RESEND,
                },
            ));
        }
        Arc::new(Self {
            wanted,
            advancement: std::sync::Mutex::new(None),
        })
    }

    /// Shows what the launcher's state says now: the running game, or nothing.
    pub fn refresh(&self, state: &AppState) {
        let activity = activity_for(state).map(|activity| {
            let settings = state.settings();
            let run = state.current_run().map(|r| r.run_id);
            let last = self
                .advancement
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            match last {
                Some((of, title, at))
                    if settings.discord_advancement
                        && run.as_deref() == Some(of.as_str())
                        && at.elapsed() < ADVANCEMENT_SHOWN =>
                {
                    with_advancement(activity, &title, settings.language.as_str())
                }
                _ => activity,
            }
        });
        self.set(activity);
    }

    /// The player made an advancement in `run`: it shows for
    /// [`ADVANCEMENT_SHOWN`] when the player chose so. The caller refreshes
    /// now and again once that time is over.
    pub fn advancement_made(&self, run: &str, title: &str) {
        *self
            .advancement
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some((run.to_owned(), title.to_owned(), std::time::Instant::now()));
    }

    fn set(&self, activity: Option<Activity>) {
        self.wanted.send_if_modified(|current| {
            let changed = *current != activity;
            *current = activity;
            changed
        });
    }
}

trait Channel: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Channel for T {}
type Boxed = Box<dyn Channel>;

/// Keeps Discord showing what `wanted` says, for as long as the launcher runs.
/// How long [`keep`] waits before looking for Discord again, and before
/// sending the status again.
struct Waits {
    retry: Duration,
    resend: Duration,
}

async fn keep<C, F>(
    app_id: String,
    mut wanted: watch::Receiver<Option<Activity>>,
    connect: C,
    waits: Waits,
) where
    C: Fn() -> F + Send,
    F: std::future::Future<Output = Option<Boxed>> + Send,
{
    let mut connection: Option<Boxed> = None;
    loop {
        let activity = wanted.borrow_and_update().clone();
        match &activity {
            None => {
                if let Some(mut open) = connection.take() {
                    // Closing the channel clears the status too; saying so is quicker.
                    let _ = tokio::time::timeout(ANSWER, set_activity(&mut open, None)).await;
                }
            }
            Some(activity) => {
                if connection.is_none() {
                    connection = match tokio::time::timeout(ANSWER, connect()).await {
                        Ok(Some(mut open)) => {
                            match tokio::time::timeout(ANSWER, handshake(&mut open, &app_id)).await
                            {
                                Ok(Ok(())) => Some(open),
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                }
                if let Some(open) = connection.as_mut() {
                    let sent =
                        tokio::time::timeout(ANSWER, set_activity(open, Some(activity))).await;
                    if !matches!(sent, Ok(Ok(()))) {
                        connection = None;
                    }
                }
            }
        }
        let wait = match (&activity, &connection) {
            (None, _) => None,
            (Some(_), None) => Some(waits.retry),
            (Some(_), Some(_)) => Some(waits.resend),
        };
        match wait {
            None => {
                if wanted.changed().await.is_err() {
                    return;
                }
            }
            Some(wait) => {
                tokio::select! {
                    changed = wanted.changed() => if changed.is_err() { return },
                    () = tokio::time::sleep(wait) => {}
                }
            }
        }
    }
}

/// The first Discord channel that answers on this computer.
async fn connect_local() -> Option<Boxed> {
    for number in 0..CHANNELS {
        if let Some(channel) = open_channel(number).await {
            return Some(channel);
        }
    }
    None
}

#[cfg(windows)]
async fn open_channel(number: u8) -> Option<Boxed> {
    let name = format!(r"\\.\pipe\discord-ipc-{number}");
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(name)
        .ok()
        .map(|pipe| Box::new(pipe) as Boxed)
}

#[cfg(unix)]
async fn open_channel(number: u8) -> Option<Boxed> {
    for folder in socket_folders() {
        let path = folder.join(format!("discord-ipc-{number}"));
        if let Ok(stream) = tokio::net::UnixStream::connect(&path).await {
            return Some(Box::new(stream));
        }
    }
    None
}

#[cfg(not(any(windows, unix)))]
async fn open_channel(_number: u8) -> Option<Boxed> {
    None
}

/// Where Discord puts its socket: the runtime or temporary folder, and the
/// folders of its Flatpak and Snap packages inside it.
#[cfg(unix)]
fn socket_folders() -> Vec<std::path::PathBuf> {
    let mut bases: Vec<std::path::PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(std::env::var_os)
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect();
    bases.push("/tmp".into());
    bases.dedup();
    bases
        .iter()
        .flat_map(|base| {
            [
                base.clone(),
                base.join("app/com.discordapp.Discord"),
                base.join("snap.discord"),
            ]
        })
        .collect()
}

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

#[derive(Debug)]
struct Refused;

impl From<std::io::Error> for Refused {
    fn from(_: std::io::Error) -> Self {
        Self
    }
}

async fn write_frame<W: AsyncWrite + Unpin>(
    out: &mut W,
    op: u32,
    body: &Value,
) -> Result<(), Refused> {
    let body = serde_json::to_vec(body).map_err(|_| Refused)?;
    let len = u32::try_from(body.len()).map_err(|_| Refused)?;
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&body);
    out.write_all(&frame).await?;
    out.flush().await?;
    Ok(())
}

/// One frame from Discord; an oversized or broken one ends the connection.
async fn read_frame<R: AsyncRead + Unpin>(input: &mut R) -> Result<(u32, Value), Refused> {
    let mut head = [0u8; 8];
    input.read_exact(&mut head).await?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if len > MAX_FRAME {
        return Err(Refused);
    }
    let mut body = vec![0u8; len as usize];
    input.read_exact(&mut body).await?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

/// The next frame that is not a ping; pings are answered.
async fn read_answer<C: AsyncRead + AsyncWrite + Unpin>(channel: &mut C) -> Result<Value, Refused> {
    for _ in 0..4 {
        match read_frame(channel).await? {
            (OP_FRAME, body) => return Ok(body),
            (OP_PING, body) => write_frame(channel, OP_PONG, &body).await?,
            (OP_PONG, _) => {}
            // A close, or anything Discord does not send.
            _ => return Err(Refused),
        }
    }
    Err(Refused)
}

async fn handshake<C: AsyncRead + AsyncWrite + Unpin>(
    channel: &mut C,
    app_id: &str,
) -> Result<(), Refused> {
    write_frame(
        channel,
        OP_HANDSHAKE,
        &json!({ "v": 1, "client_id": app_id }),
    )
    .await?;
    let ready = read_answer(channel).await?;
    (ready["evt"] == "READY").then_some(()).ok_or(Refused)
}

async fn set_activity<C: AsyncRead + AsyncWrite + Unpin>(
    channel: &mut C,
    activity: Option<&Activity>,
) -> Result<(), Refused> {
    let nonce = uuid::Uuid::new_v4().to_string();
    write_frame(
        channel,
        OP_FRAME,
        &json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": activity.map(Activity::to_json),
            },
            "nonce": nonce,
        }),
    )
    .await?;
    // Discord's answer, read so its side never fills; an error in it (say,
    // art not uploaded yet) keeps the connection.
    read_answer(channel).await.map(|_| ())
}

#[cfg(test)]
mod tests;
