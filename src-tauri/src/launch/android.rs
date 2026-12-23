//! Starting the game on a phone.
//!
//! The launch ([`super::phone::PhoneLaunch`]) goes to the app's own Kotlin side
//! (`GamePlugin.kt`), which keeps it in a private file and opens the game screen. The game
//! process writes its pid, its output and its exit code into the run's folder; the core
//! follows those, and ends the game with a signal of its own (the same app, the same
//! user), as it ends a game it started on a computer.

use crate::stay::PhoneSide as _;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use tauri::plugin::mobile::PluginInvokeError;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Runtime, Wry};

use super::phone::{self, PhoneLaunch};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::lifecycle::child::{self, ChildOutcome, LineSink, Remote, Supervised};

static GAME: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// How long the game screen has to say which process it is.
const PID_WAIT: Duration = Duration::from_secs(20);
/// How long, at most, while its process is already there: a busy phone took longer than
/// [`PID_WAIT`] to open the screen of a process it had started.
const PID_WAIT_STARTED: Duration = Duration::from_secs(60);
/// The game's launch and its arguments, at most.
const MAX_LAUNCH: usize = 1024 * 1024;
/// Entries of `/proc` read at most when looking for one of the app's processes.
const MAX_PROCESSES: usize = 4096;

/// The app's game screen (`to.fenek.launcher.game.GamePlugin`). It has no commands for the
/// interface: no capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("game")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.game", "GamePlugin")?;
            let _ = GAME.set(handle);
            Ok(())
        })
        .build()
}

/// The licences of the game's libraries the APK carries (`GamePlugin.licenses`), as the
/// Kotlin side answered; `crate::game_licenses` checks them before the page gets them.
pub fn licenses() -> Option<serde_json::Value> {
    GAME.get()?
        .ask::<serde_json::Value>("licenses", serde_json::json!({}))
        .ok()
}

/// The phone's WebView, its name and version (`GamePlugin.webView`); None when it does not
/// answer.
pub fn web_view() -> Option<(String, String)> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("webView", serde_json::json!({}))
        .ok()?;
    let name = answer.get("name")?.as_str()?.to_owned();
    let version = answer.get("version")?.as_str()?.to_owned();
    Some((name, version))
}

/// Puts the "update your phone's browser" screen over the page (`GamePlugin.oldWebView`),
/// with `words` from `crate::phone_webview::words`.
pub fn old_web_view(words: serde_json::Value) {
    if let Some(game) = GAME.get() {
        let _ = game.ask::<serde_json::Value>("oldWebView", words);
    }
}

/// The phone's graphics chip and Android version (stage 10, `GamePlugin.device`),
/// asked once and kept; None when the phone does not answer.
pub fn device() -> Option<phone::Device> {
    static DEVICE: OnceLock<Option<phone::Device>> = OnceLock::new();
    DEVICE
        .get_or_init(|| {
            let answer = GAME
                .get()?
                .ask::<serde_json::Value>("device", serde_json::json!({}))
                .ok()?;
            let gpu = answer.get("gpu")?.as_str()?;
            let android = answer.get("android")?.as_u64()?;
            Some(phone::Device::new(gpu, u32::try_from(android).unwrap_or(0)))
        })
        .clone()
}

/// The phone's maker and model (`GamePlugin.device`), for the computer's "Give to the
/// phone …?"; None when the phone does not answer.
pub fn phone_model() -> Option<String> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("device", serde_json::json!({}))
        .ok()?;
    let model = answer.get("model")?.as_str()?;
    crate::transfer::wire::clean_name(model, crate::transfer::wire::MAX_PHONE_NAME)
}

/// Why Android ended the process `pid` (`GamePlugin.exitReason`), checked; None when
/// Android has no record of it (yet).
fn exit_reason(pid: u32) -> Option<phone::PhoneExit> {
    let answer = GAME
        .get()?
        .ask::<phone::PhoneExit>("exitReason", serde_json::json!({ "pid": pid }))
        .ok()?
        .checked()?;
    (answer.reason != "unknown").then_some(answer)
}

/// Why Android ended the launcher's own process `pid` last time
/// (`GamePlugin.launcherExit`), checked; None without a record.
pub fn launcher_exit(pid: u32) -> Option<phone::LauncherExit> {
    let answer = GAME
        .get()?
        .ask::<phone::LauncherExit>("launcherExit", serde_json::json!({ "pid": pid }))
        .ok()?
        .checked()?;
    (answer.exit.reason != "unknown").then_some(answer)
}

/// How long Android may take to record a process's end.
const EXIT_REASON_WAIT: Duration = Duration::from_secs(2);

/// How long a game's end waits for the launcher's screen to come back before it asks
/// Android why the game ended: the screen closed for the game opens again a moment after
/// the game's own goes.
const SCREEN_BACK_WAIT: Duration = Duration::from_secs(20);

/// The launcher's screen the game screen asked for (`GamePlugin.wantedScreen`), taken
/// once: a word of [`phone::SCREENS`], anything else is dropped.
pub fn wanted_screen() -> Option<&'static str> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("wantedScreen", serde_json::json!({}))
        .ok()?;
    screen_word(answer.get("screen")?.as_str()?)
}

/// Brings the game screen's task to the front (`GamePlugin.toGame`); false when it has none.
pub fn back_to_game() -> bool {
    GAME.get()
        .and_then(|game| {
            game.ask::<serde_json::Value>("toGame", serde_json::json!({}))
                .ok()
        })
        .and_then(|answer| answer.get("shown")?.as_bool())
        .unwrap_or(false)
}

/// `word` when it is one of [`phone::SCREENS`].
pub fn screen_word(word: &str) -> Option<&'static str> {
    phone::SCREENS.iter().copied().find(|s| *s == word)
}

/// A computer's sign-in code from an opened `oauth.lapi.sh/link` (`GamePlugin.wantedLink`,
/// stage 6), taken once and only when it is a code of the server's alphabet.
pub fn wanted_link() -> Option<String> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("wantedLink", serde_json::json!({}))
        .ok()?;
    crate::launcher_account::link_code(answer.get("code")?.as_str()?)
}

/// A computer's QR code from an opened `fenek.to/take` (`GamePlugin.wantedTake`):
/// what follows its `#`, taken once; the core reads it again as a link.
pub fn wanted_take() -> Option<String> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("wantedTake", serde_json::json!({}))
        .ok()?;
    let fragment = answer.get("fragment")?.as_str()?;
    crate::transfer::link::Link::parse_fragment(fragment).map(|_| fragment.to_owned())
}

/// A server's page on our site from an opened `fenek.to/play/…` (`GamePlugin.wantedPlay`):
///the `fenek://play/…` link the app made of it, taken once; the core reads it again.
pub fn wanted_play() -> Option<String> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("wantedPlay", serde_json::json!({}))
        .ok()?;
    let link = answer.get("link")?.as_str()?;
    (!link.is_empty() && link.len() <= 120).then(|| link.to_owned())
}

/// The system build (`GamePlugin.systemBuild`), printable and bounded; it is only
/// for knowing when to check the phone's Vulkan again, and is never logged or sent.
pub fn system_build() -> Option<String> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("systemBuild", serde_json::json!({}))
        .ok()?;
    let build = answer.get("build")?.as_str()?;
    (!build.is_empty() && build.len() <= 200 && build.bytes().all(|b| (b' '..=b'~').contains(&b)))
        .then(|| build.to_owned())
}

/// The answer of the phone's Vulkan check (`GamePlugin.vulkan`), as text that
/// [`super::vulkan::parse`] checks; `None` when the plugin did not answer.
pub fn vulkan_answer() -> Option<String> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("vulkan", serde_json::json!({}))
        .ok()?;
    Some(answer.get("answer")?.as_str()?.to_owned())
}

/// Whether a screen reader is on: Android's touch exploration (TalkBack and the
/// like), as `GamePlugin.screenReader` answers. `None` when it does not answer: the game
/// then shows its accessibility screen. The answer is never logged.
pub fn screen_reader() -> Option<bool> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("screenReader", serde_json::json!({}))
        .ok()?;
    answer.get("on")?.as_bool()
}

/// The phone's preferred BCP-47 languages in order (`GamePlugin.locales`), reading
/// `configuration.locales` and `LocaleList.getDefault()` so Android 8+ SELinux rules
/// on `persist.sys.locale` never fall back to the factory `ro.product.locale`.
pub fn locales() -> Option<Vec<String>> {
    let answer = GAME
        .get()?
        .ask::<serde_json::Value>("locales", serde_json::json!({}))
        .ok()?;
    let list = answer.get("locales")?.as_array()?;
    let tags: Vec<String> = list
        .iter()
        .filter_map(|v| v.as_str())
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 35
                && !s.eq_ignore_ascii_case("und")
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .take(16)
        .map(str::to_owned)
        .collect();
    (!tags.is_empty()).then_some(tags)
}

fn unavailable() -> LauncherError {
    LauncherError::new(ErrorCode::GameSpawnFailed, "Couldn’t open the game screen.")
}

/// Opens the game screen with `launch` and follows the game process.
pub fn start(
    launch: &PhoneLaunch,
    sink: LineSink,
    on_process_exit: impl FnOnce() + Send + 'static,
    on_exit: impl FnOnce(ChildOutcome) + Send + 'static,
) -> LauncherResult<Supervised> {
    let game = GAME.get().ok_or_else(unavailable)?;
    std::fs::create_dir_all(&launch.run)
        .map_err(|e| LauncherError::from_io(&e, "Preparing the launch"))?;
    let text = serde_json::to_string(launch).map_err(|_| unavailable())?;
    if text.len() > MAX_LAUNCH {
        return Err(LauncherError::new(
            ErrorCode::GameSpawnFailed,
            "The game's launch options are too long for a phone.",
        ));
    }
    start_screen(game, &text)?;
    let pid = written_pid(&launch.run, b":game").map_err(|process| {
        unavailable()
            .with_detail("step", "pid".to_owned())
            .with_detail("process", process.to_owned())
    })?;
    let process = GameProcess {
        pid,
        name: game_process_name().ok_or_else(unavailable)?,
        exit: launch.run.join(phone::EXIT_FILE),
    };
    // After the game, the class cache's dump it left (`GameCds.kt`), once the launcher's
    // screen is back to ask.
    let on_exit = move |outcome| {
        on_exit(outcome);
        std::thread::spawn(class_cache_dump);
    };
    child::supervise_remote(
        process,
        pid,
        launch.run.join(phone::OUTPUT_FILE),
        sink,
        on_process_exit,
        on_exit,
    )
    .map_err(|_| unavailable())
}

/// Asks the app to start the class cache's dump a game left, in its `:tool` process; tries
/// for a minute while the launcher's screen is not there to answer.
fn class_cache_dump() {
    let Some(game) = GAME.get() else { return };
    for _ in 0..12 {
        match game.ask::<serde_json::Value>("cds", serde_json::json!({})) {
            Err(PluginInvokeError::UnreachableWebview) => {
                std::thread::sleep(Duration::from_secs(5))
            }
            _ => return,
        }
    }
}

/// The pid the app's process `suffix` writes into `run` once it took the launch. Waits
/// [`PID_WAIT`], and up to [`PID_WAIT_STARTED`] while that process is already there.
/// Otherwise says whether the process was there ("started"), not ("none"), or the phone
/// keeps the names of processes from the app ("unknown").
fn written_pid(run: &Path, suffix: &[u8]) -> Result<u32, &'static str> {
    let pid_file = run.join(phone::PID_FILE);
    let begun = Instant::now();
    loop {
        if let Some(pid) = std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .filter(|pid| *pid > 1)
        {
            return Ok(pid);
        }
        let waited = begun.elapsed();
        if waited > PID_WAIT {
            let process = own_process_name(suffix).and_then(|name| process_running(&name));
            match process {
                Some(true) if waited <= PID_WAIT_STARTED => {}
                Some(true) => return Err("started"),
                Some(false) => return Err("none"),
                None => return Err("unknown"),
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether one of this app's processes is named `name`; `None` when no process of the
/// app shows its name (some phones keep them from the app).
fn process_running(name: &[u8]) -> Option<bool> {
    let mut named = false;
    for entry in std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .take(MAX_PROCESSES)
    {
        let file_name = entry.file_name();
        let Some(pid) = file_name
            .to_str()
            .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        if pid.parse::<u32>().ok() == Some(std::process::id()) {
            continue;
        }
        let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let Some(own) = cmdline.split(|b| *b == 0).next().filter(|n| !n.is_empty()) else {
            continue;
        };
        named = true;
        if own == name {
            return Some(true);
        }
    }
    named.then_some(false)
}

fn start_screen<R: Runtime>(game: &PluginHandle<R>, launch: &str) -> LauncherResult<()> {
    game.ask::<serde_json::Value>("start", serde_json::json!({ "launch": launch }))
        .map(|_| ())
        .map_err(|_| unavailable().with_detail("step", "screen".to_owned()))
}

/// The game process's name: this app's own with `:game` (AndroidManifest.xml).
fn game_process_name() -> Option<Vec<u8>> {
    own_process_name(b":game")
}

/// One of the app's processes by its suffix in AndroidManifest.xml (`:game`, `:tool`).
fn own_process_name(suffix: &[u8]) -> Option<Vec<u8>> {
    let own = std::fs::read("/proc/self/cmdline").ok()?;
    let mut name = own.split(|b| *b == 0).next()?.to_vec();
    if name.is_empty() {
        return None;
    }
    name.extend_from_slice(suffix);
    Some(name)
}

/// The app's `:game` process while it runs the game (or its `:tool` process, a step).
struct GameProcess {
    pid: u32,
    name: Vec<u8>,
    exit: PathBuf,
}

impl GameProcess {
    /// Whether the pid is still the game process: a pid freed by the game and taken by
    /// another process is not. A signal test says the pid is there and this app's (Android
    /// refuses it for another app's process); its name then says which of the app's
    /// processes it is, unless the phone shows the name empty or keeps it from the app,
    /// as some do. A wrong "gone" here ended a run within seconds of its start while the
    /// game played on, and called it killed.
    fn alive(&self) -> bool {
        let ours = i32::try_from(self.pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok());
        ours && std::fs::read(format!("/proc/{}/cmdline", self.pid))
            .ok()
            .and_then(|cmdline| cmdline.split(|b| *b == 0).next().map(<[u8]>::to_vec))
            .filter(|name| !name.is_empty())
            .is_none_or(|name| same_process(&name, &self.name))
    }
}

impl Remote for GameProcess {
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, String> {
        if self.alive() {
            return Ok(None);
        }
        if let Some(status) = written_exit(&self.exit) {
            return Ok(Some(status));
        }
        // No exit code: Android ended it (memory, a crash below Java). Its reason goes
        // into the run's folder, for the crash analysis and a report (stage 10).
        // Android is asked through the launcher's screen: one closed for the game
        // (`phone_pace::leave_launcher`) opens again as the launcher's task comes back.
        let screen_by = Instant::now() + SCREEN_BACK_WAIT;
        while !crate::stay::screen_here() && Instant::now() < screen_by {
            std::thread::sleep(Duration::from_millis(250));
        }
        let deadline = Instant::now() + EXIT_REASON_WAIT;
        let found = loop {
            if let Some(found) = exit_reason(self.pid) {
                break Some(found);
            }
            if Instant::now() > deadline {
                break None;
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let signal = match &found {
            Some(found) if found.reason == "crash_native" && found.signal > 0 => found.signal,
            _ => 9,
        };
        if let (Some(found), Some(run)) = (&found, self.exit.parent())
            && let Ok(json) = serde_json::to_vec(found)
        {
            let _ = crate::storage::atomic::write(&run.join(phone::EXIT_REASON_FILE), &json);
        }
        Ok(Some(ExitStatus::from_raw(signal & 0x7f)))
    }

    fn kill(&mut self) {
        if !self.alive() {
            return;
        }
        if let Some(pid) = i32::try_from(self.pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
}

/// Whether a command line's name is the expected process (`<app>:game`): the same name,
/// or one with the same `:` suffix (the signal test already said it is this app's).
fn same_process(name: &[u8], expected: &[u8]) -> bool {
    if name == expected {
        return true;
    }
    let suffix = |n: &[u8]| {
        n.iter()
            .rposition(|b| *b == b':')
            .map(|at| n[at..].to_vec())
    };
    match (suffix(name), suffix(expected)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The code the game process wrote as it ended; without one it was ended from outside
/// (the system, or a crash below Java).
fn written_exit(exit: &Path) -> Option<ExitStatus> {
    std::fs::read_to_string(exit)
        .ok()
        .as_deref()
        .and_then(phone::exit_code)
        .map(|code| ExitStatus::from_raw((code & 0xff) << 8))
}

/// One step of a mod loader's installer on a phone (stage 13, `ToolLaunch.kt`): a
/// Java main class on jars of the app's storage, run in the app's `:tool` process.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolLaunch {
    /// The format; the tool process refuses another.
    pub version: u32,
    /// The step's own folder: the tool process writes its pid, output and exit code there.
    pub run: PathBuf,
    /// The step's working folder.
    pub dir: PathBuf,
    pub classpath: Vec<String>,
    pub main: String,
    pub args: Vec<String>,
    /// The step's Java heap at most, in MiB ([`tool_memory_mib`]).
    pub memory_mib: u32,
    /// Localized error text if the app's bundled game files are damaged.
    pub files_damaged: &'static str,
    /// Localized error text if Java fails to start in the installer process.
    pub java_start_failed: &'static str,
}

/// A step's heap: a quarter of the phone's memory, from 768 MiB to 2 GiB (the `java`
/// launcher's own default share; a phone's process may not tell Java its memory).
pub fn tool_memory_mib(physical_mib: Option<u64>) -> u32 {
    physical_mib.map_or(1024, |mib| {
        u32::try_from((mib / 4).clamp(768, 2048)).unwrap_or(1024)
    })
}

/// The format `ToolLaunch.kt` takes.
pub const TOOL_FORMAT: u32 = 1;
/// A step's launch, at most (`ToolLaunch.kt`, MAX_BYTES).
const MAX_TOOL: usize = 256 * 1024;
/// A line of a step's output, at most; longer ones are cut.
const MAX_LINE: usize = 4096;

/// How a step ended: its exit status, `None` when it was cancelled or went quiet
/// (`stalled`).
pub struct ToolEnd {
    pub status: Option<ExitStatus>,
    pub stalled: bool,
}

/// Runs `tool` and hands each line of its output to `line`, ending it when `cancelled`
/// says so or it prints nothing for `quiet_limit`.
pub fn run_tool(
    tool: &ToolLaunch,
    cancelled: &dyn Fn() -> bool,
    quiet_limit: Duration,
    line: &mut dyn FnMut(String),
) -> LauncherResult<ToolEnd> {
    let game = GAME.get().ok_or_else(tool_unavailable)?;
    // A folder of its own: an earlier step's files are not this one's.
    let _ = std::fs::remove_dir_all(&tool.run);
    std::fs::create_dir_all(&tool.run)
        .map_err(|e| LauncherError::from_io(&e, "Starting the mod loader installer"))?;
    let text = serde_json::to_string(tool).map_err(|_| tool_unavailable())?;
    if text.len() > MAX_TOOL {
        return Err(tool_unavailable().with_detail("step", "size".to_owned()));
    }
    game.ask::<serde_json::Value>("tool", serde_json::json!({ "launch": text }))
        .map_err(|_| tool_unavailable().with_detail("step", "service".to_owned()))?;
    let pid = written_pid(&tool.run, b":tool").map_err(|process| {
        tool_unavailable()
            .with_detail("step", "pid".to_owned())
            .with_detail("process", process.to_owned())
    })?;
    let mut process = GameProcess {
        pid,
        name: own_process_name(b":tool").ok_or_else(tool_unavailable)?,
        exit: tool.run.join(phone::EXIT_FILE),
    };
    let mut output = Output::new(tool.run.join(phone::OUTPUT_FILE));
    let mut last_line = Instant::now();
    loop {
        if output.read(line) {
            last_line = Instant::now();
        }
        if cancelled() {
            process.kill();
            return Ok(ToolEnd {
                status: None,
                stalled: false,
            });
        }
        if let Some(status) = process.try_wait().map_err(|_| tool_unavailable())? {
            output.read(line);
            output.rest(line);
            return Ok(ToolEnd {
                status: Some(status),
                stalled: false,
            });
        }
        if last_line.elapsed() > quiet_limit {
            process.kill();
            return Ok(ToolEnd {
                status: None,
                stalled: true,
            });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn tool_unavailable() -> LauncherError {
    LauncherError::new(
        ErrorCode::LoaderInstallFailed,
        "The mod loader installer couldn’t start on this phone.",
    )
}

/// A step's output file as it grows: whole lines, each at most [`MAX_LINE`] bytes.
struct Output {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
}

impl Output {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// Hands over the lines written since the last read; whether there were any.
    fn read(&mut self, line: &mut dyn FnMut(String)) -> bool {
        use std::io::{Read as _, Seek as _, SeekFrom};
        let Ok(mut file) = std::fs::File::open(&self.path) else {
            return false;
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return false;
        }
        let mut fresh = Vec::new();
        let Ok(read) = file.by_ref().take(1024 * 1024).read_to_end(&mut fresh) else {
            return false;
        };
        self.offset += read as u64;
        let mut any = false;
        for byte in fresh {
            if byte == b'\n' {
                line(Self::text(&std::mem::take(&mut self.partial)));
                any = true;
            } else if self.partial.len() < MAX_LINE {
                self.partial.push(byte);
            }
        }
        any || read > 0
    }

    /// The last line, when the step ended without a newline after it.
    fn rest(&mut self, line: &mut dyn FnMut(String)) {
        if !self.partial.is_empty() {
            line(Self::text(&std::mem::take(&mut self.partial)));
        }
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes)
            .trim_end_matches('\r')
            .to_owned()
    }
}
