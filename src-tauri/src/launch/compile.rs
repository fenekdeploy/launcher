//! Launch argument compiler.
//!
//! Produces an ordered argument vector, never a shell string: memory setting,
//! metadata JVM arguments, logging argument, no-lookups switch, the player's
//! options, the Base64 switch, main class, metadata game arguments. Every
//! placeholder in an included argument must have an explicit value; an unknown one
//! is a hard error. The access token may only appear in game arguments, which are
//! passed directly to the process and never written to an argument file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::plan::GamePlan;
use crate::secrets::SecretString;
use crate::storage::models::Resolution;
use crate::storage::paths::{CLASSPATH_SEPARATOR, DataRoot, TargetOs};

pub const LAUNCHER_NAME: &str = "launcher";
pub const REDACTED: &str = "<redacted>";
pub const NO_LOOKUPS: &str = "-Dlog4j2.formatMsgNoLookups=true";

/// The game reaches Mojang's and Microsoft's services (joining servers in online mode,
/// skins, the 26.2 friends list) through the computer's proxy, as the launcher itself
/// does: Java leaves the system proxy unused unless asked. A player's own
/// `-Djava.net.useSystemProxies=false` comes later and wins. On a phone the option
/// allowlist leaves every `-Djava.` property out, so it stays a computer's.
/// Never on Linux, see [`linux_proxies`].
pub const SYSTEM_PROXIES: &str = "-Djava.net.useSystemProxies=true";

/// The computer's proxy as Java options on Linux. There [`SYSTEM_PROXIES`] makes Java
/// load GNOME's GIO, which opens and closes libraries on the game's services thread while
/// LWJGL looks one up on the render thread. The two take glibc's loader locks in
/// opposite order, and the game hangs for good before its window opens. So the launcher
/// names the proxy itself, from the variables its own requests go by. Only the host and
/// port are passed: a name and password would stand in the process list, and Java reads
/// none from there.
fn linux_proxies(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut options = Vec::new();
    // A CGI server hands a request's `Proxy` header over as HTTP_PROXY, so only the small
    // letters count for http, as in curl.
    for (scheme, names) in [
        ("http", &["http_proxy", "all_proxy", "ALL_PROXY"][..]),
        (
            "https",
            &["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"][..],
        ),
    ] {
        let Some(value) = names
            .iter()
            .find_map(|name| var(name).filter(|value| !value.trim().is_empty()))
        else {
            continue;
        };
        let value = value.trim();
        let address = if value.contains("://") {
            value.to_owned()
        } else {
            format!("http://{value}")
        };
        // Java speaks to an http proxy in plain HTTP only; a SOCKS one would also take
        // the game's own connections to servers.
        let Ok(address) = url::Url::parse(&address) else {
            continue;
        };
        if address.scheme() != "http" {
            continue;
        }
        if let (Some(host), Some(port)) = (address.host_str(), address.port_or_known_default()) {
            options.push(format!("-D{scheme}.proxyHost={host}"));
            options.push(format!("-D{scheme}.proxyPort={port}"));
        }
    }
    options
}

/// CVE-2026-114938 ("Java4Shell"): HotSpot's AVX-512 Base64 decode intrinsic writes
/// past its buffer on Intel Ice Lake, AMD Zen 4 and newer, in Java 17.0.6 on (fixed in
/// the November 2026 updates). The game decodes Base64 a server sends (the server
/// list's icons, profiles' textures), and so does a hosted world's server. The switch
/// turns the intrinsic off and Base64 runs as plain Java code; Java 8 and 11 have no
/// such intrinsic. It stays while a player's own Java or a runtime we hand out may be
/// an older build.
pub const NO_BASE64_INTRINSICS: &str = "-XX:-UseBASE64Intrinsics";

/// [`NO_BASE64_INTRINSICS`] for a Java of this major on this computer: x86-64 only,
/// Java 17 and later. An Arm computer or phone has no such instructions.
pub fn base64_guard(java_major: u16) -> Option<&'static str> {
    base64_guard_on(cfg!(target_arch = "x86_64"), java_major)
}

fn base64_guard_on(x86_64: bool, java_major: u16) -> Option<&'static str> {
    (x86_64 && java_major >= 17).then_some(NO_BASE64_INTRINSICS)
}

/// The verified account data a launch needs. Built from a fresh launch
/// authorization; never persisted.
pub struct LaunchIdentity {
    pub player_name: String,
    /// 32 hex characters without dashes, as returned by the profile service.
    pub uuid: String,
    pub access_token: SecretString,
    /// Only from the authenticated XSTS claim; empty when the service gave none.
    pub xuid: Option<String>,
    pub client_id: String,
    /// Minecraft's demo mode (`--demo`). Only the debug-build test profile sets it;
    /// a signed-in account never does.
    pub notoken: bool,
    /// An account started without the online check.
    pub offline: bool,
}

/// A run of "Find the culprit in this world".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeWorld {
    /// Seconds of the world's ticks to play.
    pub seconds: u32,
    /// Before 1.20, without Quick Play: the mod opens the copy from the menu, as
    /// `-Dfenekskins.probe.open`.
    pub from_menu: bool,
}

pub struct LaunchInputs<'a> {
    pub plan: &'a GamePlan,
    pub root: &'a DataRoot,
    pub game_dir: &'a Path,
    /// `${game_assets}`: the by-name asset directory of legacy versions.
    pub game_assets: &'a Path,
    pub natives_dir: &'a Path,
    pub max_heap_mib: u32,
    pub resolution: Resolution,
    pub identity: &'a LaunchIdentity,
    pub launcher_version: &'a str,
    /// The user's JVM options; later options win in the JVM.
    pub extra_jvm_args: &'a [String],
    /// The major of the Java that runs the game: the managed runtime's or the
    /// player's own ([`base64_guard`]).
    pub java_major: u16,
    /// The user's Minecraft arguments, after the version's own.
    pub extra_game_args: &'a [String],
    pub fullscreen: bool,
    /// Compatibility mode: its agent and LWJGL's library option, first of
    /// the launcher's own options so Mesa is loaded before any other agent runs; after
    /// them [`crate::compat::low_files_option`], before the game opens its files.
    pub compat_jvm: &'a [String],
    /// The game's closed servers: `-javaagent:<compat agent>=servers=<file>`,
    /// so the game reads our signed list in place of Mojang's.
    pub closed_servers: Option<&'a str>,
    /// Java's write check in a game the Windows sandbox runs at Low integrity:
    /// `-javaagent:<compat agent>=low`, [`crate::compat::low_writes_option`].
    pub low_writes: Option<&'a str>,
    /// LabyMod's guard, [`crate::compat::labymod_option`]: required for a
    /// LabyMod installation, the first agent of all.
    pub labymod_guard: Option<&'a str>,
    /// Fenek Skins: the verified Java agent for a game without a
    /// loader, passed as `-javaagent` before the user's options.
    pub skins_agent: Option<&'a Path>,
    /// The frame counter of "Smooth play" and the file it writes:
    /// `-javaagent:<jar>=<file>`, before the user's options.
    pub frames_agent: Option<(&'a Path, &'a Path)>,
    /// The frame counter also opens the window without Retina or Windows' scale
    /// ([`crate::retina::PROPERTY_OFF`]); nothing without the counter.
    pub retina_off: bool,
    /// The skins API address of a test build (`-Dfenekskins.api`); `None`
    /// leaves the mod's own default.
    pub skins_api: Option<&'a str>,
    /// The run's folder the launcher mod shares with the launcher for "Invite
    /// friends": `-Dfenekskins.share`, and with it "Open to LAN" without
    /// Mojang's check: `-Dfenekskins.lan`. Only with the mod, never in a demo.
    pub skins_share: Option<&'a Path>,
    /// Which of the game's own menus get "Invite friends" from the mod, as
    /// `-Dfenekskins.menu`: [`crate::worlds::solo::menu_buttons`]. Only with
    /// [`Self::skins_share`].
    pub skins_menu: Option<&'static str>,
    /// The certificates Java trusts: the launcher's file of Mozilla's and
    /// the system's roots. A phone never has one.
    pub trust_store: Option<&'a Path>,
    /// The launcher's tweaker jar for a game before 1.6 that takes one
    /// ([`super::legacy::legacy_tweaker`]): added to the classpath, its class named
    /// with `--tweakClass` or in place of Mojang's `AlphaVanillaTweaker`.
    pub legacy_tweaker: Option<&'a Path>,
    /// A crash search's run: the file the skins mod writes `menu` to
    /// when the menu is shown, as `-Dfenekskins.probe`.
    pub probe: Option<&'a Path>,
    /// "Find the culprit in this world": with [`Self::probe`], the seconds of the
    /// world's ticks a run plays before the mod writes `world`, as
    /// `-Dfenekskins.probe.world`.
    pub probe_world: Option<ProbeWorld>,
    /// A phone's run (stage 4): the file the skins mod writes the player's
    /// state to for the touch controls, as `-Dfenekskins.touch`.
    pub touch: Option<&'a Path>,
    /// "Stop the broken thing" (variant C): the run's file the skins mod lists what
    /// it stopped in, as `-Dfenekskins.guard`.
    pub guard: Option<&'a Path>,
    /// The parental control: the run's file with when play ends, as
    /// `-Dfenekskins.parental`.
    pub parental: Option<&'a Path>,
    /// The safe chat: the run's file with the word lists, as
    /// `-Dfenekskins.chatguard`.
    pub chat_guard: Option<&'a Path>,
    /// The mod is in the game only for the guard or the parental control:
    /// `-Dfenekskins.skins=off`.
    pub skins_off: bool,
}

/// A fully resolved launch, ready to spawn.
pub struct CompiledLaunch {
    pub working_dir: PathBuf,
    /// Non-secret JVM arguments, including the classpath; may go to an argfile.
    pub jvm_args: Vec<String>,
    pub main_class: String,
    /// Game arguments; contain the access token.
    pub game_args: Vec<String>,
    /// Directories named by `${natives_directory}/<suffix>` arguments.
    pub native_dirs: Vec<PathBuf>,
    secrets: Vec<String>,
}

impl CompiledLaunch {
    #[cfg(test)]
    pub fn for_test(
        working_dir: PathBuf,
        jvm_args: Vec<String>,
        main_class: String,
        game_args: Vec<String>,
    ) -> Self {
        Self {
            working_dir,
            jvm_args,
            main_class,
            game_args,
            native_dirs: Vec::new(),
            secrets: Vec::new(),
        }
    }

    /// Values that must never appear in logs or previews.
    pub fn secrets(&self) -> &[String] {
        &self.secrets
    }

    /// Human-readable argument list with secrets replaced and the home directory
    /// shortened to `~`.
    pub fn preview(&self, home: Option<&Path>) -> Vec<String> {
        let home = home.and_then(Path::to_str).filter(|h| h.len() > 1);
        self.jvm_args
            .iter()
            .chain(std::iter::once(&self.main_class))
            .chain(self.game_args.iter())
            .map(|arg| {
                let mut text = arg.clone();
                for secret in &self.secrets {
                    text = text.replace(secret.as_str(), REDACTED);
                }
                match home {
                    Some(home) => text.replace(home, "~"),
                    None => text,
                }
            })
            .collect()
    }
}

fn unresolved(name: &str) -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedVersionMetadata,
        "The version data uses a launch setting this launcher doesn’t support.",
    )
    .with_detail("placeholder", name.to_owned())
}

fn path_text(path: &Path) -> LauncherResult<String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        LauncherError::new(
            ErrorCode::UnsupportedPathEncoding,
            "A game path can’t be passed to Java as text.",
        )
    })
}

/// An agent jar's path for `-javaagent:`, which ends the path at its first `=`: a data folder
/// with `=` in its name is reached from the game folder, the game's working directory,
/// through the part of the path below it.
fn agent_path(agent: &Path, game_dir: &Path) -> LauncherResult<String> {
    let text = path_text(agent)?;
    if !text.contains('=') {
        return Ok(text);
    }
    let unusable = || {
        LauncherError::new(
            ErrorCode::UnsupportedPathEncoding,
            "A game path can’t be passed to Java as text.",
        )
    };
    let from: Vec<_> = game_dir.components().collect();
    let to: Vec<_> = agent.components().collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return Err(unusable());
    }
    let mut relative = PathBuf::new();
    for _ in shared..from.len() {
        relative.push("..");
    }
    for part in &to[shared..] {
        relative.push(part);
    }
    let relative = path_text(&relative)?;
    if relative.contains('=') || relative.is_empty() {
        return Err(unusable());
    }
    Ok(relative)
}

/// Replaces every `${name}` in `template`. Unknown names are errors.
pub fn substitute(template: &str, values: &HashMap<&str, String>) -> LauncherResult<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find('}').ok_or_else(|| unresolved("unterminated"))?;
        let name = &after[..end];
        let value = values.get(name).ok_or_else(|| unresolved(name))?;
        out.push_str(value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn safe_suffix(suffix: &str) -> bool {
    !suffix.is_empty()
        && suffix.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}

pub fn compile(inputs: &LaunchInputs<'_>) -> LauncherResult<CompiledLaunch> {
    let plan = inputs.plan;
    let root = inputs.root.path();
    let identity = inputs.identity;
    // LabyMod never runs without its guard: its own updates would come in unread.
    let labymod = plan
        .loader
        .as_ref()
        .is_some_and(|l| l.kind == crate::loader::LoaderKind::LabyMod);
    if labymod && inputs.labymod_guard.is_none() {
        return Err(LauncherError::internal(
            "Couldn’t prepare LabyMod’s protection, so LabyMod won’t start.",
        ));
    }
    let mut classpath = Vec::with_capacity(plan.classpath.len());
    for entry in &plan.classpath {
        let mut path = root.to_path_buf();
        path.extend(entry.split('/'));
        let text = path_text(&path)?;
        if text.contains(CLASSPATH_SEPARATOR) {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedDataPath,
                "A game file path contains the Java classpath separator.",
            ));
        }
        classpath.push(text);
    }
    if let Some(jar) = inputs.legacy_tweaker {
        let text = path_text(jar)?;
        if text.contains(CLASSPATH_SEPARATOR) {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedDataPath,
                "A game file path contains the Java classpath separator.",
            ));
        }
        classpath.push(text);
    }
    let natives = path_text(inputs.natives_dir)?;
    let token = identity.access_token.expose().to_owned();
    if token.is_empty() {
        return Err(LauncherError::new(
            ErrorCode::AuthReauthRequired,
            "Sign in again to play.",
        ));
    }
    let mut values: HashMap<&str, String> = HashMap::new();
    values.insert("auth_player_name", identity.player_name.clone());
    values.insert("auth_uuid", identity.uuid.clone());
    values.insert("auth_xuid", identity.xuid.clone().unwrap_or_default());
    values.insert("clientid", identity.client_id.clone());
    values.insert("user_type", "msa".into());
    values.insert("version_name", plan.version_name().to_owned());
    // Mod loaders; unused by vanilla arguments.
    let library_directory = path_text(&inputs.root.maven_root())?;
    if library_directory.contains(CLASSPATH_SEPARATOR) {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedDataPath,
            "A game file path contains the Java classpath separator.",
        ));
    }
    values.insert("library_directory", library_directory);
    values.insert("version_type", plan.version_type.clone());
    values.insert("game_directory", path_text(inputs.game_dir)?);
    values.insert("assets_root", path_text(&inputs.root.assets_root())?);
    values.insert("assets_index_name", plan.asset_index.id.as_str().to_owned());
    values.insert("game_assets", path_text(inputs.game_assets)?);
    // Legacy arguments: no Twitch or skin properties are passed.
    values.insert("user_properties", "{}".into());
    values.insert("natives_directory", natives.clone());
    values.insert("launcher_name", LAUNCHER_NAME.into());
    values.insert("launcher_version", inputs.launcher_version.to_owned());
    values.insert(
        "classpath",
        classpath.join(&CLASSPATH_SEPARATOR.to_string()),
    );
    values.insert("classpath_separator", CLASSPATH_SEPARATOR.to_string());
    values.insert("resolution_width", inputs.resolution.width.to_string());
    values.insert("resolution_height", inputs.resolution.height.to_string());

    // The token is substituted into game arguments only.
    let mut jvm_values = values.clone();
    jvm_values.remove("auth_access_token");
    values.insert("auth_access_token", token.clone());
    // The pre-1.7 session format; it contains the token, so game arguments only.
    let session = format!("token:{token}:{}", identity.uuid);
    values.insert("auth_session", session.clone());

    // The initial heap is min(512 MiB, maximum) (spec 01/06); options the
    // player added come later and win.
    let mut jvm_args = vec![
        format!("-Xmx{}M", inputs.max_heap_mib),
        format!(
            "-Xms{}M",
            crate::validation::MemoryPolicy::initial_heap_mib(inputs.max_heap_mib)
        ),
    ];
    let mut native_dirs = Vec::new();
    for template in &plan.jvm_arguments {
        if template.contains("${auth_access_token}") || template.contains("${auth_session}") {
            return Err(unresolved("auth_access_token in JVM arguments"));
        }
        if let Some(index) = template.find("${natives_directory}/") {
            let suffix = &template[index + "${natives_directory}/".len()..];
            if !safe_suffix(suffix) {
                return Err(unresolved("natives_directory suffix"));
            }
            let mut dir = inputs.natives_dir.to_path_buf();
            dir.extend(suffix.split('/'));
            native_dirs.push(dir);
        }
        jvm_args.push(substitute(template, &jvm_values)?);
    }
    if let Some(logging) = &plan.logging {
        let mut path = root.to_path_buf();
        path.extend(logging.artifact.path.split('/'));
        let mut logging_values = HashMap::new();
        logging_values.insert("path", path_text(&path)?);
        jvm_args.push(substitute(&logging.argument, &logging_values)?);
    }
    // No lookups in log messages (Log4Shell) where Log4j reads this (2.10 on),
    // beside Mojang's patched logging configuration; versions without Log4j
    // ignore it.
    jvm_args.push(NO_LOOKUPS.to_owned());
    if plan.runtime.os == TargetOs::Linux {
        jvm_args.extend(linux_proxies(|name| std::env::var(name).ok()));
    } else {
        jvm_args.push(SYSTEM_PROXIES.to_owned());
    }
    // Java trusts what the system trusts; a player's own trust store
    // options come later and win.
    if let Some(file) = inputs.trust_store
        && let Some(options) = super::trust::jvm_args(file)
    {
        jvm_args.extend(options);
    }
    // LabyMod's guard first: every class after it is checked.
    if let Some(option) = inputs.labymod_guard.filter(|_| labymod) {
        jvm_args.push(option.to_owned());
    }
    // Compatibility mode: its agent comes before the other agents.
    jvm_args.extend(inputs.compat_jvm.iter().cloned());
    // The game's closed servers: the agent changes one address in Mojang's
    // list reader, so its place among the agents does not matter.
    if let Some(option) = inputs.closed_servers {
        jvm_args.push(option.to_owned());
    }
    // Java's write check at Low integrity: before the game's own code runs.
    if let Some(option) = inputs.low_writes {
        jvm_args.push(option.to_owned());
    }
    // Fenek Skins, before the user's options.
    if let Some(api) = inputs.skins_api {
        jvm_args.push(format!("-Dfenekskins.api={api}"));
    }
    if let Some(share) = inputs.skins_share {
        jvm_args.push(format!(
            "-D{}={}",
            crate::worlds::solo::channel::PROPERTY,
            path_text(share)?
        ));
        // "Open to LAN" lets in guests of the same network without Mojang's check
        // the mod's rules, off without this word.
        jvm_args.push("-Dfenekskins.lan=on".to_owned());
        if let Some(menu) = inputs.skins_menu {
            jvm_args.push(format!("-Dfenekskins.menu={menu}"));
        }
    }
    if let Some(probe) = inputs.probe {
        jvm_args.push(format!(
            "-D{}={}",
            crate::bisect::PROBE_PROPERTY,
            path_text(probe)?
        ));
        if let Some(world) = inputs.probe_world.filter(|w| {
            (crate::bisect::world::MIN_SECONDS..=crate::bisect::world::MAX_SECONDS)
                .contains(&w.seconds)
        }) {
            jvm_args.push(format!(
                "-D{}={}",
                crate::skins_mod::WORLD_PROBE_PROPERTY,
                world.seconds
            ));
            if world.from_menu {
                jvm_args.push(format!(
                    "-D{}={}",
                    crate::skins_mod::WORLD_OPEN_PROPERTY,
                    crate::bisect::world::COPY
                ));
                // Forge up to 1.15 asks before it opens a world that had more mods.
                jvm_args.push("-Dfml.queryResult=confirm".to_owned());
            }
        }
    }
    if let Some(touch) = inputs.touch {
        jvm_args.push(format!(
            "-D{}={}",
            crate::skins_mod::TOUCH_PROPERTY,
            path_text(touch)?
        ));
    }
    if let Some(guard) = inputs.guard {
        jvm_args.push(format!(
            "-D{}={}",
            crate::guard::PROPERTY,
            path_text(guard)?
        ));
    }
    // The parental control's clock and safe chat, here and again after the
    // player's own options, which cannot turn them off (Java keeps the last value).
    let mut parental_properties = Vec::new();
    if let Some(parental) = inputs.parental {
        parental_properties.push(format!(
            "-D{}={}",
            crate::skins_mod::PARENTAL_PROPERTY,
            path_text(parental)?
        ));
    }
    if let Some(chat_guard) = inputs.chat_guard {
        parental_properties.push(format!(
            "-D{}={}",
            crate::skins_mod::CHAT_GUARD_PROPERTY,
            path_text(chat_guard)?
        ));
    }
    jvm_args.extend(parental_properties.iter().cloned());
    if inputs.skins_off
        && (inputs.guard.is_some()
            || inputs.parental.is_some()
            || inputs.chat_guard.is_some()
            || inputs.probe_world.is_some())
    {
        jvm_args.push(crate::skins_mod::SKINS_OFF.to_owned());
    }
    if let Some(agent) = inputs.skins_agent {
        jvm_args.push(format!(
            "-javaagent:{}",
            agent_path(agent, inputs.game_dir)?
        ));
    }
    if let Some((agent, out)) = inputs.frames_agent {
        if inputs.retina_off {
            jvm_args.push(crate::retina::PROPERTY_OFF.to_owned());
        }
        jvm_args.push(format!(
            "-javaagent:{}={}",
            agent_path(agent, inputs.game_dir)?,
            path_text(out)?
        ));
    }
    jvm_args.extend(inputs.extra_jvm_args.iter().cloned());
    jvm_args.extend(parental_properties);
    // After the player's own options, so a `-XX:+UseBASE64Intrinsics` of theirs does
    // not turn the vulnerable path back on.
    jvm_args.extend(base64_guard(inputs.java_major).map(str::to_owned));
    // GTNH Lib's dependency loader reads its libraries from the game folder,
    // where the launcher laid them out, and never from a folder another launcher
    // named in `MINECRAFT_SHARED_DATA_DIR`; after the player's own arguments, so it
    // stays so.
    let library_folder = format!("{}/", crate::loader::lwjgl3ify::LIBRARY_FOLDER);
    if plan
        .game_files
        .iter()
        .any(|f| f.name.starts_with(&library_folder))
    {
        jvm_args.push(format!(
            "-Dminecraft.sharedDataDir={}",
            path_text(inputs.game_dir)?
        ));
    }
    let mut game_args = plan
        .game_arguments
        .iter()
        .map(|template| substitute(template, &values))
        .collect::<LauncherResult<Vec<_>>>()?;
    if inputs.legacy_tweaker.is_some() {
        use super::legacy::{ALPHA_TWEAKER_CLASS, ALPHA_VANILLA_TWEAKER, LegacyTweaker};
        match super::legacy::legacy_tweaker(plan) {
            Some(LegacyTweaker::GameFolder) => {
                game_args.push("--tweakClass".to_owned());
                game_args.push(super::legacy::LEGACY_TWEAKER_CLASS.to_owned());
            }
            Some(LegacyTweaker::ForgeSort) => {
                game_args.push("--tweakClass".to_owned());
                game_args.push(super::legacy::FORGE_SORT_TWEAKER_CLASS.to_owned());
            }
            Some(LegacyTweaker::WindowClose) => {
                if let Some(at) = game_args
                    .windows(2)
                    .position(|pair| pair[0] == "--tweakClass" && pair[1] == ALPHA_VANILLA_TWEAKER)
                {
                    ALPHA_TWEAKER_CLASS.clone_into(&mut game_args[at + 1]);
                }
            }
            None => {}
        }
    }
    // Plans are evaluated with `is_demo_user` false; both qualified descriptors
    // map that feature to exactly this argument. Mod loaders pass it on to the
    // game's own main class.
    if identity.notoken {
        game_args.push("--demo".to_owned());
    }
    if inputs.fullscreen {
        game_args.push("--fullscreen".to_owned());
    }
    game_args.extend(inputs.extra_game_args.iter().cloned());
    Ok(CompiledLaunch {
        working_dir: inputs.game_dir.to_path_buf(),
        jvm_args,
        main_class: plan.main_class.clone(),
        game_args,
        native_dirs,
        secrets: vec![session, token],
    })
}

#[cfg(test)]
mod tests;
