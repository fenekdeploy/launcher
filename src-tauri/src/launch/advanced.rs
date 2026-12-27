//! "Advanced launch": the game's priority on Windows, Feral GameMode and
//! the discrete graphics card on Linux, the player's own environment variables, a
//! command before the launch and after the exit, and a wrapper program.
//!
//! What a player sets here runs programs on this computer, so it comes from one
//! place only: the installation's form on this computer. It is kept in the
//! launcher's own file (`advanced-launch.json` in the data folder), keyed by the
//! installation's id, never in `instance.json`: no pack, friend, import from
//! another launcher, the shared installation settings or copied folder can bring it. Every
//! value is checked here, in the core, on save and again on every launch. A
//! command or wrapper runs only once the player has confirmed that exact text
//! (its digest is kept beside it); a changed one asks again. Reports carry the
//! variables' names and yes or no for the rest, never a value or a path.
//!
//! Commands never go through a shell: the line is split at spaces with quotes
//! kept together (as the JVM options are), `~` is the home folder, and the program
//! gets what it needs from `INST_*` variables, never from text put into its line.
//! A `.bat` or `.cmd` on Windows goes through `cmd /c` with Rust's escaping, which
//! refuses an argument it cannot pass safely.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::{DataRoot, InstanceId};

/// The launcher's file with every installation's options.
pub const FILE: &str = "advanced-launch.json";
/// A larger file is not read: 32 variables of 1 KiB and three commands are far less.
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_VARIABLES: usize = 32;
pub const MAX_NAME_CHARS: usize = 64;
pub const MAX_VALUE_CHARS: usize = 1024;
pub const MAX_COMMAND_CHARS: usize = 1024;
/// Words in a command line, the program included.
pub const MAX_COMMAND_WORDS: usize = 64;
/// How long the launch waits for the command before it.
pub const PRE_LAUNCH_TIMEOUT: Duration = Duration::from_secs(60);
/// Lines of a command's output shown in the console; the rest are counted.
pub const MAX_OUTPUT_LINES: usize = 200;

/// Names a player cannot set: they load other code into the game or into Java,
/// change which programs or libraries run, or bypass the JVM options' checks. A
/// trailing `*` is a prefix. Compared without regard to case, as Windows does.
pub const BLOCKED: &[&str] = &[
    // Loaders: libraries put into every process (Linux, macOS).
    "LD_*",
    "DYLD_*",
    // Java options and classes outside the checked JVM options.
    "JAVA_TOOL_OPTIONS",
    "_JAVA_OPTIONS",
    "JDK_JAVA_OPTIONS",
    "CLASSPATH",
    "JAVA_HOME",
    // Which programs run, and how a .bat runs on Windows.
    "PATH",
    "PATHEXT",
    "COMSPEC",
    "SYSTEMROOT",
    "WINDIR",
    // Shell start-up files and options: wrappers such as gamemoderun are scripts.
    "BASH_ENV",
    "ENV",
    "SHELLOPTS",
    "BASHOPTS",
    "PS4",
    "IFS",
    "CDPATH",
    "GLOBIGNORE",
    // gamemoderun runs the program this names before the game.
    "GAMEMODERUNEXEC",
    // glibc's tunables and audit modules.
    "GLIBC_TUNABLES",
    // Vulkan and EGL loaders, Mesa and GBM drivers: libraries loaded from a path.
    "VK_LAYER_PATH",
    "VK_ADD_LAYER_PATH",
    "VK_IMPLICIT_LAYER_PATH",
    "VK_ADD_IMPLICIT_LAYER_PATH",
    "VK_INSTANCE_LAYERS",
    "VK_LOADER_LAYERS_ENABLE",
    "VK_ICD_FILENAMES",
    "VK_DRIVER_FILES",
    "VK_ADD_DRIVER_FILES",
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "__EGL_VENDOR_LIBRARY_DIRS",
    "LIBGL_DRIVERS_PATH",
    "GBM_BACKENDS_PATH",
    "GALLIUM_PIPE_SEARCH_DIR",
    // SDL's own replacement library, and plugins of window frames, sound and GIO.
    "SDL_DYNAMIC_API",
    "SDL3_DYNAMIC_API",
    "LIBDECOR_PLUGIN_DIR",
    "PIPEWIRE_MODULE_DIR",
    "SPA_PLUGIN_DIR",
    "GIO_EXTRA_MODULES",
    // GTK's modules (the file dialogs), OpenSSL's, and VA-API's video drivers.
    "GTK_MODULES",
    "GTK3_MODULES",
    "GTK_PATH",
    "GTK_EXE_PREFIX",
    "OPENSSL_CONF",
    "OPENSSL_MODULES",
    "OPENSSL_ENGINES",
    "LIBVA_DRIVERS_PATH",
    "VDPAU_DRIVER_PATH",
    // glibc's character set modules and ALSA's configuration with its plugins.
    "GCONV_PATH",
    "ALSA_CONFIG_PATH",
    "ALSA_CONFIG_DIR",
    "ALSA_PLUGIN_DIR",
    // OpenJ9's own option variables.
    "OPENJ9_JAVA_OPTIONS",
    "IBM_JAVA_OPTIONS",
    // Wrappers written in other languages.
    "PYTHONPATH",
    "PYTHONSTARTUP",
    "PYTHONHOME",
    "PERL5LIB",
    "PERL5OPT",
    "PERLLIB",
    "RUBYOPT",
    "RUBYLIB",
    "NODE_OPTIONS",
    "NODE_PATH",
    // What the launcher gives the commands itself.
    "INST_*",
];

/// The game's priority (Windows only).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    #[default]
    Normal,
    AboveNormal,
    High,
}

impl Priority {
    pub fn word(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::AboveNormal => "aboveNormal",
            Self::High => "high",
        }
    }

    /// The `CreateProcess` priority class.
    fn class(self) -> u32 {
        match self {
            Self::Normal => 0x0000_0020,
            Self::AboveNormal => 0x0000_8000,
            Self::High => 0x0000_0080,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

/// What the player set for one installation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub gamemode: bool,
    #[serde(default)]
    pub discrete_gpu: bool,
    #[serde(default)]
    pub env: Vec<EnvVar>,
    #[serde(default)]
    pub pre_launch: String,
    #[serde(default)]
    pub post_exit: String,
    #[serde(default)]
    pub wrapper: String,
}

impl Options {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The commands set, each with its kind.
    pub fn commands(&self) -> impl Iterator<Item = (CommandKind, &str)> {
        [
            (CommandKind::PreLaunch, self.pre_launch.as_str()),
            (CommandKind::PostExit, self.post_exit.as_str()),
            (CommandKind::Wrapper, self.wrapper.as_str()),
        ]
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandKind {
    PreLaunch,
    PostExit,
    Wrapper,
    /// The environment variables, as one set.
    Env,
}

impl CommandKind {
    fn word(self) -> &'static str {
        match self {
            Self::PreLaunch => "preLaunch",
            Self::PostExit => "postExit",
            Self::Wrapper => "wrapper",
            Self::Env => "env",
        }
    }
}

/// One installation's entry in the file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    options: Options,
    /// Digests of what the player confirmed in the launcher's own dialog.
    #[serde(default)]
    confirmed: Vec<String>,
    /// Of those, the ones confirmed while the parental control had a PIN,
    /// so with the PIN given: the only ones that count while it has one.
    #[serde(default)]
    by_parent: Vec<String>,
}

impl Entry {
    /// The yes that counts now: under the parental control only the parent's.
    fn accepted(&self, parent: bool) -> &[String] {
        if parent {
            &self.by_parent
        } else {
            &self.confirmed
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileData {
    schema_version: u32,
    #[serde(default)]
    instances: BTreeMap<InstanceId, Entry>,
}

const SCHEMA_VERSION: u32 = 1;

/// What this computer offers, for the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offered {
    /// Windows: the priority list.
    pub priority: bool,
    /// Linux with `gamemoderun` found.
    pub gamemode: bool,
    /// Linux with two graphics cards.
    pub discrete_gpu: bool,
    /// Linux and macOS.
    pub wrapper: bool,
}

/// What the form shows: the saved options, what still waits for the player's yes,
/// and what this computer offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub options: Options,
    pub unconfirmed: Vec<CommandKind>,
    pub offered: Offered,
}

/// One thing that runs, as the confirmation shows it and its digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub kind: CommandKind,
    /// The program as a resolved absolute path and its arguments, or the variables.
    pub shown: String,
    pub digest: String,
}

/// An installation's options for a launch: read once, checked, every command
/// resolved and confirmed. Only these words run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    pub options: Options,
    pub pre_launch: Option<Vec<String>>,
    pub post_exit: Option<Vec<String>>,
    pub wrapper: Option<Vec<String>>,
}

fn path(root: &DataRoot) -> PathBuf {
    root.path().join(FILE)
}

fn digest(instance_id: InstanceId, kind: CommandKind, parts: &[String]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"advanced-launch\0");
    hash.update(instance_id.to_string().as_bytes());
    hash.update([0]);
    hash.update(kind.word().as_bytes());
    for part in parts {
        hash.update([0]);
        hash.update(part.as_bytes());
    }
    hex::encode(hash.finalize())
}

/// The file, or nothing when it is missing, too large or damaged: then nothing
/// extra runs, and the next save writes a whole new file.
fn read_file(root: &DataRoot) -> FileData {
    let path = path(root);
    let fits = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES);
    if !fits {
        return FileData::default();
    }
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<FileData>(&bytes).ok())
        .filter(|data| data.schema_version == SCHEMA_VERSION)
        .unwrap_or_default()
}

fn write_file(root: &DataRoot, data: &FileData) -> LauncherResult<()> {
    let storage = |e: std::io::Error| LauncherError::from_io(&e, "Saving the launch options");
    let mut bytes = serde_json::to_vec_pretty(data)
        .map_err(|_| LauncherError::internal("Couldn’t save the launch options."))?;
    bytes.push(b'\n');
    std::fs::create_dir_all(root.path()).map_err(storage)?;
    crate::storage::atomic::write_private(&path(root), &bytes).map_err(storage)
}

/// The variables as the confirmation shows them and as their digest covers them:
/// sorted by name.
fn env_lines(options: &Options) -> Vec<String> {
    let mut lines: Vec<String> = options
        .env
        .iter()
        .map(|v| format!("{}={}", v.name, v.value))
        .collect();
    lines.sort();
    lines
}

/// A command line as it is shown: each word quoted when it has a space or a quote.
fn shown(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            if w.is_empty()
                || w.chars()
                    .any(|c| c.is_whitespace() || c == '"' || c == '\'')
            {
                format!("\"{}\"", w.replace('"', "\\\""))
            } else {
                w.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Everything of `options` that runs, resolved now, with its digest.
fn questions_of(
    root: &DataRoot,
    instance_id: InstanceId,
    options: &Options,
) -> LauncherResult<Vec<Question>> {
    let mut out = Vec::new();
    for (kind, text) in options.commands() {
        let words =
            resolved(root, instance_id, text).map_err(|e| e.with_detail("field", kind.word()))?;
        out.push(Question {
            kind,
            shown: shown(&words),
            digest: digest(instance_id, kind, &words),
        });
    }
    if !options.env.is_empty() {
        let lines = env_lines(options);
        out.push(Question {
            kind: CommandKind::Env,
            shown: lines.join("\n"),
            digest: digest(instance_id, CommandKind::Env, &lines),
        });
    }
    Ok(out)
}

fn unconfirmed_error(waiting: &[CommandKind]) -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "This installation's command is new or has changed. Confirm it in the installation's settings, then play.",
    )
    .with_detail("advancedLaunch", "unconfirmed")
    .with_detail(
        "commands",
        waiting
            .iter()
            .map(|k| k.word())
            .collect::<Vec<_>>()
            .join(","),
    )
}

/// An installation's options for a launch, from one read of the file: checked
/// again, so a file changed by hand cannot bring what the form refuses, every
/// program resolved again, and refused while anything waits for the player's yes.
/// `parent`: the parental control has a PIN, so only a yes given with it counts
/// (a wrapper could start the game without its limits, as a custom Java could).
pub fn for_launch(
    root: &DataRoot,
    instance_id: InstanceId,
    parent: bool,
) -> LauncherResult<Checked> {
    let Some(entry) = read_file(root).instances.remove(&instance_id) else {
        return Ok(Checked::default());
    };
    validate(&entry.options)?;
    let questions = questions_of(root, instance_id, &entry.options)?;
    let waiting: Vec<CommandKind> = questions
        .iter()
        .filter(|q| !entry.accepted(parent).contains(&q.digest))
        .map(|q| q.kind)
        .collect();
    if !waiting.is_empty() {
        return Err(unconfirmed_error(&waiting));
    }
    let options = entry.options;
    let words = |text: &str| -> LauncherResult<Option<Vec<String>>> {
        if text.is_empty() {
            Ok(None)
        } else {
            resolved(root, instance_id, text).map(Some)
        }
    };
    Ok(Checked {
        pre_launch: words(&options.pre_launch)?,
        post_exit: words(&options.post_exit)?,
        wrapper: words(&options.wrapper)?,
        options,
    })
}

/// The options without the confirmation check, for a report.
pub fn load(root: &DataRoot, instance_id: InstanceId) -> LauncherResult<Options> {
    let Some(entry) = read_file(root).instances.remove(&instance_id) else {
        return Ok(Options::default());
    };
    validate(&entry.options)?;
    Ok(entry.options)
}

/// What of an installation waits for the player's yes now (the parent's, with
/// `parent`), with what the confirmation shows. A program that no longer
/// resolves waits too.
pub fn questions(
    root: &DataRoot,
    instance_id: InstanceId,
    parent: bool,
) -> LauncherResult<Vec<Question>> {
    let entry = read_file(root)
        .instances
        .remove(&instance_id)
        .unwrap_or_default();
    Ok(questions_of(root, instance_id, &entry.options)?
        .into_iter()
        .filter(|q| !entry.accepted(parent).contains(&q.digest))
        .collect())
}

/// Keeps the player's yes to `asked`, the questions their dialog showed; with
/// `parent`, given while the parental control's PIN was open. A digest that no
/// longer matches the saved options (changed meanwhile) is dropped.
pub fn confirm(
    root: &DataRoot,
    instance_id: InstanceId,
    asked: &[Question],
    parent: bool,
) -> LauncherResult<()> {
    let mut data = read_file(root);
    let Some(entry) = data.instances.get_mut(&instance_id) else {
        return Ok(());
    };
    let current = questions_of(root, instance_id, &entry.options)?;
    for question in asked {
        if !current.iter().any(|q| q.digest == question.digest) {
            continue;
        }
        if !entry.confirmed.contains(&question.digest) {
            entry.confirmed.push(question.digest.clone());
        }
        if parent && !entry.by_parent.contains(&question.digest) {
            entry.by_parent.push(question.digest.clone());
        }
    }
    let now = |d: &String| current.iter().any(|q| &q.digest == d);
    entry.confirmed.retain(now);
    entry.by_parent.retain(now);
    data.schema_version = SCHEMA_VERSION;
    write_file(root, &data)
}

/// The form's view of an installation; `parent` as for [`for_launch`].
pub fn view(root: &DataRoot, instance_id: InstanceId, parent: bool) -> View {
    let entry = read_file(root)
        .instances
        .remove(&instance_id)
        .unwrap_or_default();
    let unconfirmed = match questions_of(root, instance_id, &entry.options) {
        Ok(questions) => questions
            .into_iter()
            .filter(|q| !entry.accepted(parent).contains(&q.digest))
            .map(|q| q.kind)
            .collect(),
        // A program gone since the save: everything set waits.
        Err(_) => entry
            .options
            .commands()
            .map(|(kind, _)| kind)
            .chain((!entry.options.env.is_empty()).then_some(CommandKind::Env))
            .collect(),
    };
    View {
        unconfirmed,
        options: entry.options,
        offered: offered(),
    }
}

/// Saves an installation's options from its form. Nothing here confirms
/// anything: a yes comes only from the launcher's own dialog ([`confirm`]); a yes
/// given earlier is kept while what it covered stays the same.
pub fn save(
    root: &DataRoot,
    instance_id: InstanceId,
    options: Options,
    parent: bool,
) -> LauncherResult<View> {
    let options = normalized(options);
    validate(&options)?;
    let questions = questions_of(root, instance_id, &options)?;
    let mut data = read_file(root);
    data.schema_version = SCHEMA_VERSION;
    let previous = data.instances.remove(&instance_id).unwrap_or_default();
    let kept = |yes: &[String]| -> Vec<String> {
        questions
            .iter()
            .map(|q| q.digest.clone())
            .filter(|d| yes.contains(d))
            .collect()
    };
    let confirmed = kept(&previous.confirmed);
    let by_parent = kept(&previous.by_parent);
    if !options.is_empty() {
        data.instances.insert(
            instance_id,
            Entry {
                options,
                confirmed,
                by_parent,
            },
        );
    }
    write_file(root, &data)?;
    Ok(view(root, instance_id, parent))
}

/// The confirmation's text: what runs, for which installation. The name comes
/// from the installation (a pack may have chosen it), so it is cut to one plain line.
pub fn question_text(words: &text::Words, name: &str, questions: &[Question]) -> String {
    let name: String = name.chars().filter(|c| !hidden(*c)).take(64).collect();
    let mut out = words.intro_for(&name);
    for question in questions {
        let label = match question.kind {
            CommandKind::PreLaunch => words.pre_launch,
            CommandKind::PostExit => words.post_exit,
            CommandKind::Wrapper => words.wrapper,
            CommandKind::Env => words.env,
        };
        out.push_str(&format!("\n\n{label}:\n{}", question.shown));
    }
    out.push_str(&format!("\n\n{}", words.warning));
    out
}

/// Forgets a deleted installation's options.
pub fn forget(root: &DataRoot, instance_id: InstanceId) {
    let mut data = read_file(root);
    if data.instances.remove(&instance_id).is_some() {
        let _ = write_file(root, &data);
    }
}

/// Trims the text fields and drops empty variable rows.
pub fn normalized(mut options: Options) -> Options {
    options.pre_launch = options.pre_launch.trim().to_owned();
    options.post_exit = options.post_exit.trim().to_owned();
    options.wrapper = options.wrapper.trim().to_owned();
    options
        .env
        .retain(|v| !(v.name.is_empty() && v.value.is_empty()));
    for var in &mut options.env {
        var.name = var.name.trim().to_owned();
    }
    options
}

/// Whether `name` is refused, by [`BLOCKED`].
pub fn blocked(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    BLOCKED.iter().any(|b| match b.strip_suffix('*') {
        Some(prefix) => upper.starts_with(prefix),
        None => upper == *b,
    })
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= MAX_NAME_CHARS
}

fn bad_text(text: &str) -> bool {
    text.chars().any(hidden)
}

/// A character that is not plain text on one line: a control, a line or paragraph
/// separator, a direction override or isolate, an invisible one (zero-width, soft
/// hyphen, Unicode tags) or any space but the plain one. In what the confirmation
/// shows, they could hide part of a command or make it read as something else.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(
            c,
            '\u{ad}'
                | '\u{600}'..='\u{605}'
                | '\u{61c}'
                | '\u{6dd}'
                | '\u{70f}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

/// Checks every option against the limits; the form shows the first problem.
pub fn validate(options: &Options) -> LauncherResult<()> {
    if options.env.len() > MAX_VARIABLES {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "You can use up to {max} environment variables.",
            crate::error::params([("max", (MAX_VARIABLES as u64).into())]),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for var in &options.env {
        if !valid_name(&var.name) {
            return Err(LauncherError::invalid_input(
                "A variable's name can use Latin letters, digits and _. It must start with a letter or _ and be at most 64 characters long.",
            )
            .with_detail("field", "env"));
        }
        if blocked(&var.name) {
            return Err(LauncherError::templated(
                ErrorCode::InvalidInput,
                "You can’t set {name} here because it replaces the game’s or Java’s code.",
                crate::error::params([("name", var.name.clone().into())]),
            )
            .with_detail("field", "env"));
        }
        if !seen.insert(var.name.to_ascii_uppercase()) {
            return Err(LauncherError::templated(
                ErrorCode::InvalidInput,
                "{name} is set twice.",
                crate::error::params([("name", var.name.clone().into())]),
            )
            .with_detail("field", "env"));
        }
        if var.value.chars().count() > MAX_VALUE_CHARS || bad_text(&var.value) {
            return Err(LauncherError::templated(
                ErrorCode::InvalidInput,
                "The value of {name} must be a single line of no more than {max} characters.",
                crate::error::params([
                    ("name", var.name.clone().into()),
                    ("max", (MAX_VALUE_CHARS as u64).into()),
                ]),
            )
            .with_detail("field", "env"));
        }
    }
    for (kind, text) in options.commands() {
        words(text).map_err(|e| e.with_detail("field", kind.word()))?;
    }
    let offered = offered();
    if !options.wrapper.is_empty() && !offered.wrapper {
        return Err(LauncherError::invalid_input(
            "Launching through another program isn’t available on this system.",
        ));
    }
    if options.priority != Priority::Normal && !offered.priority {
        return Err(LauncherError::invalid_input(
            "The game's priority can only be set on Windows.",
        ));
    }
    if (options.gamemode || options.discrete_gpu) && !cfg!(target_os = "linux") {
        return Err(LauncherError::invalid_input(
            "GameMode and choosing a graphics card are only available on Linux.",
        ));
    }
    Ok(())
}

/// A command line as its program and arguments: split at spaces, quotes keep
/// spaces inside a word, `~` at a word's start is the home folder.
pub fn words(text: &str) -> LauncherResult<Vec<String>> {
    if text.chars().count() > MAX_COMMAND_CHARS || bad_text(text) {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "A command must be one line of at most {max} characters.",
            crate::error::params([("max", (MAX_COMMAND_CHARS as u64).into())]),
        ));
    }
    let Some(words) = crate::runtime::custom::split_quoted(text) else {
        return Err(LauncherError::invalid_input(
            "A quote in the command isn’t closed.",
        ));
    };
    if words.is_empty() || words[0].is_empty() {
        return Err(LauncherError::invalid_input("The command has no program."));
    }
    if words.len() > MAX_COMMAND_WORDS {
        return Err(LauncherError::invalid_input(
            "The command has too many words.",
        ));
    }
    Ok(words.into_iter().map(|w| home(&w)).collect())
}

/// A command's words with its program as an absolute path: a bare name is looked
/// up in the absolute folders of `PATH` (and `PATHEXT` on Windows), a relative
/// path with folders is refused, and so is a program inside the launcher's data
/// folder, where packs, imports and friends' worlds write. A command starts in the game
/// folder, so a file there given by a relative path is refused too.
pub fn resolved(root: &DataRoot, id: InstanceId, text: &str) -> LauncherResult<Vec<String>> {
    let mut words = words(text)?;
    let program = PathBuf::from(&words[0]);
    let found = if program.is_absolute() {
        program.is_file().then_some(program)
    } else if words[0].contains(['/', '\\']) {
        return Err(LauncherError::invalid_input(
            "Enter the program’s full path, or just its name if it’s on PATH.",
        ));
    } else {
        find_program(&words[0])
    };
    let Some(found) = found else {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "Couldn’t find the program {program}.",
            crate::error::params([("program", words[0].clone().into())]),
        ));
    };
    let data = std::fs::canonicalize(root.path()).unwrap_or_else(|_| root.path().to_path_buf());
    let inside = |path: &Path| {
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        real.starts_with(&data) || path.starts_with(root.path())
    };
    if inside(&found) {
        return Err(LauncherError::invalid_input(
            "You can’t run a program from the launcher’s data folder here, because packs and imports change the files there.",
        ));
    }
    // The same for a script given to an interpreter (`/bin/sh <data>/run.sh`).
    let game = root.game_dir(id);
    if words[1..].iter().any(|arg| {
        names_a_file_in(&game, arg)
            || values_of(arg).any(|v| Path::new(v).has_root() && inside(&game.join(v)))
    }) {
        return Err(given_from_inside());
    }
    words[0] = found.to_string_lossy().into_owned();
    Ok(words)
}

fn given_from_inside() -> LauncherError {
    LauncherError::invalid_input(
        "A file inside the launcher's data folder cannot be given to a command: packs and \
         imports change the files there.",
    )
}

/// What of a command's argument may be a path: the argument itself, or an option's value,
/// after `=` (`--config=/a/b.sh`, a variable's `NAME=/a/b.sh` too) or right after its letter
/// (`-f/a/b.sh`).
fn values_of(arg: &str) -> impl Iterator<Item = &str> {
    let option = arg.starts_with('-');
    let given = arg.split_once('=').map(|(_, value)| value);
    let attached = arg
        .char_indices()
        .nth(2)
        .map(|(at, _)| &arg[at..])
        .filter(|_| !arg.starts_with("--"));
    if option {
        [None, given, attached]
    } else {
        [Some(arg), given, None]
    }
    .into_iter()
    .flatten()
}

/// Whether an argument of a command started in `game` names a file by a relative path: one
/// with folders in it, as a pack may bring the file later, or a name that is there now. An
/// option (`--config=scripts/a.sh`) is looked at by its value, and a web address is none.
fn names_a_file_in(game: &Path, arg: &str) -> bool {
    let value = if arg.starts_with('-') {
        arg.split_once('=').map_or("", |(_, value)| value)
    } else {
        arg
    };
    // `.` alone is the folder itself; on Windows a drive without a root (`C:run.bat`) is
    // relative too, and a root without a drive is not.
    if value.is_empty() || value.contains("://") || Path::new(value).has_root() {
        return false;
    }
    // A text with spaces may be a script of its own (`-c "touch /tmp/a"`): only a file that
    // is there counts.
    let folders = !value.contains(char::is_whitespace)
        && (value.contains('/') || (cfg!(windows) && value.contains(['\\', ':'])));
    folders || (value != "." && std::fs::symlink_metadata(game.join(value)).is_ok())
}

fn home(word: &str) -> String {
    let rest = if word == "~" {
        Some("")
    } else {
        word.strip_prefix("~/")
            .or_else(|| cfg!(windows).then(|| word.strip_prefix("~\\")).flatten())
    };
    match (rest, home_dir()) {
        (Some(""), Some(home)) => home.to_string_lossy().into_owned(),
        (Some(rest), Some(home)) => home.join(rest).to_string_lossy().into_owned(),
        _ => word.to_owned(),
    }
}

fn home_dir() -> Option<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// What this computer offers.
pub fn offered() -> Offered {
    Offered {
        priority: cfg!(windows),
        gamemode: cfg!(target_os = "linux") && gamemode_program().is_some(),
        discrete_gpu: cfg!(target_os = "linux") && gpu::cards().len() >= 2,
        wrapper: cfg!(any(target_os = "linux", target_os = "macos")),
    }
}

/// `gamemoderun` on the launcher's `PATH`, as an absolute path.
fn gamemode_program() -> Option<PathBuf> {
    find_program("gamemoderun")
}

fn find_program(name: &str) -> Option<PathBuf> {
    // Windows: a name without its extension, as the shell finds it.
    let names: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        [".exe", ".com", ".bat", ".cmd"]
            .iter()
            .map(|ext| format!("{name}{ext}"))
            .collect()
    } else {
        vec![name.to_owned()]
    };
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .filter(|dir| dir.is_absolute())
            .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
            .find(|candidate| candidate.is_file())
    })
}

/// What the launcher tells a command about the installation (like Prism's).
#[derive(Debug, Clone)]
pub struct Facts {
    pub name: String,
    pub id: InstanceId,
    pub dir: PathBuf,
    pub game_dir: PathBuf,
    pub java: PathBuf,
    pub version: String,
}

impl Facts {
    fn vars(&self) -> Vec<(&'static str, std::ffi::OsString)> {
        vec![
            ("INST_NAME", plain(&self.name).into()),
            ("INST_ID", self.id.to_string().into()),
            ("INST_DIR", self.dir.clone().into_os_string()),
            ("INST_MC_DIR", self.game_dir.clone().into_os_string()),
            ("INST_JAVA", self.java.clone().into_os_string()),
            ("INST_MC_VERSION", plain(&self.version).into()),
        ]
    }
}

/// A name from a pack as a command may use it: letters, digits, spaces and
/// `-_.` only, so a `.bat` that writes it unquoted cannot be made to run more.
fn plain(text: &str) -> String {
    text.chars()
        .take(128)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// A command's process: no shell, the system's environment
/// ([`crate::runtime::probe::clean_env`]), no console window, started in the game folder.
fn command_for(words: &[String], facts: &Facts) -> Command {
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]);
    crate::runtime::probe::clean_env(&mut command);
    command.envs(facts.vars());
    command.current_dir(&facts.game_dir);
    crate::lifecycle::child::no_window(&mut command);
    // Its own group: a timeout ends the script's children too. On Linux the spawn
    // gives it a session of its own, which is also its own group.
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Code(Option<i32>),
    TimedOut,
    NotStarted(String),
}

/// Runs a command and passes each line of its output to `line`, at most
/// [`MAX_OUTPUT_LINES`]. Waits at most `limit`, then ends it and its group.
pub fn run(
    words: &[String],
    facts: &Facts,
    extra: &[(&str, String)],
    limit: Option<Duration>,
    mut line: impl FnMut(&str) + Send + 'static,
) -> Ended {
    use crate::lifecycle::child;
    // Looked at again: the game or a pack may have put the file there since the launch.
    if words[1..]
        .iter()
        .any(|arg| names_a_file_in(&facts.game_dir, arg))
    {
        return Ended::NotStarted("a file of the game folder".to_owned());
    }
    let mut command = command_for(words, facts);
    for (name, value) in extra {
        command.env(name, value);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let mut shown = 0usize;
    let sink = Box::new(move |out: child::OutputLine| {
        shown += 1;
        if shown <= MAX_OUTPUT_LINES {
            line(&out.text);
        } else if shown == MAX_OUTPUT_LINES + 1 {
            line("…");
        }
    });
    let supervised = match child::spawn_grouped(
        command,
        sink,
        || {},
        move |outcome| {
            let _ = tx.send(outcome);
        },
    ) {
        Ok(supervised) => supervised,
        Err(error) => return Ended::NotStarted(format!("{:?}", error.kind())),
    };
    let outcome = match limit {
        Some(limit) => match rx.recv_timeout(limit) {
            Ok(outcome) => outcome,
            Err(_) => {
                supervised.kill();
                let _ = rx.recv_timeout(child::DRAIN_LIMIT + Duration::from_secs(1));
                return Ended::TimedOut;
            }
        },
        None => match rx.recv() {
            Ok(outcome) => outcome,
            Err(_) => return Ended::Code(None),
        },
    };
    Ended::Code(outcome.status.ok().and_then(|s| s.code()))
}

/// What the launch does after the command before it: goes on after code 0,
/// else stops with the code, a timeout or why it did not start.
pub fn pre_launch_result(console: &crate::console::Console, ended: Ended) -> LauncherResult<()> {
    match ended {
        Ended::Code(Some(0)) => {
            console.info("The command before the launch finished");
            Ok(())
        }
        Ended::Code(code) => {
            let code = code.map_or_else(|| "none".to_owned(), |c| c.to_string());
            console.error(format!(
                "The command before the launch ended with code {code}"
            ));
            Err(LauncherError::templated(
                ErrorCode::GameSpawnFailed,
                "The pre-launch command ended with code {code}. You can see its output in the console.",
                crate::error::params([("code", code.into())]),
            )
            .with_detail("advancedLaunch", "preLaunch"))
        }
        Ended::TimedOut => {
            console
                .error("The command before the launch did not finish in 60 seconds and was ended");
            Err(LauncherError::new(
                ErrorCode::GameSpawnFailed,
                "The pre-launch command didn’t finish within 60 seconds, so the game didn’t start.",
            )
            .with_detail("advancedLaunch", "preLaunch"))
        }
        Ended::NotStarted(kind) => {
            console.error(format!(
                "The command before the launch could not be started: {kind}"
            ));
            Err(LauncherError::new(
                ErrorCode::GameSpawnFailed,
                "Couldn’t run the pre-launch command. Check the path to the program.",
            )
            .with_detail("advancedLaunch", "preLaunch")
            .with_detail("ioKind", kind))
        }
    }
}

/// Runs the command after the game's exit on its own thread, with
/// `INST_EXIT_CODE`; nothing waits for it.
pub fn after_exit(
    words: Vec<String>,
    facts: &Facts,
    exit_code: String,
    line: impl Fn(&str) + Send + Sync + 'static,
) {
    let facts = facts.clone();
    let _ = std::thread::Builder::new()
        .name("post-exit".to_owned())
        .spawn(move || {
            let line = std::sync::Arc::new(line);
            line("Running the command after the exit");
            let out = std::sync::Arc::clone(&line);
            let ended = run(
                &words,
                &facts,
                &[("INST_EXIT_CODE", exit_code)],
                None,
                move |text| out(&format!("  {text}")),
            );
            line(&match ended {
                Ended::Code(Some(code)) => {
                    format!("The command after the exit ended with code {code}")
                }
                Ended::Code(None) | Ended::TimedOut => {
                    "The command after the exit ended".to_owned()
                }
                Ended::NotStarted(kind) => {
                    format!("The command after the exit could not be started: {kind}")
                }
            });
        });
}

/// The game's process with this installation's options: the wrapper and
/// GameMode before Java, the player's variables (never over one the launcher
/// set itself), the discrete card's variables and the priority. True when the
/// game runs under another program, which then starts in its own process group.
pub fn apply(
    command: Command,
    checked: &Checked,
    smooth: bool,
    console: &crate::console::Console,
) -> LauncherResult<(Command, bool)> {
    let options = &checked.options;
    let mut prefix: Vec<String> = Vec::new();
    // Smooth play turns GameMode on where it is installed (variant C).
    let gamemode = (options.gamemode || smooth) && cfg!(target_os = "linux");
    if gamemode {
        match gamemode_program() {
            Some(program) => {
                prefix.push(program.to_string_lossy().into_owned());
                console.info("GameMode: the game starts through gamemoderun");
            }
            None if options.gamemode => {
                console.warn("GameMode: gamemoderun is not installed, the game starts without it");
            }
            None => {}
        }
    }
    if let Some(wrapper) = &checked.wrapper {
        // Looked at again, as in `run`: the file may be there since the launch was checked.
        if let Some(game) = command.get_current_dir()
            && wrapper[1..].iter().any(|arg| names_a_file_in(game, arg))
        {
            return Err(given_from_inside().with_detail("field", CommandKind::Wrapper.word()));
        }
        prefix.extend(wrapper.iter().cloned());
    }
    let wrapped = !prefix.is_empty();
    let mut command = if wrapped {
        wrap(command, &prefix)
    } else {
        command
    };
    let ours: std::collections::HashSet<String> = command
        .get_envs()
        .filter(|(_, v)| v.is_some())
        .map(|(k, _)| k.to_string_lossy().to_ascii_uppercase())
        .collect();
    let mut kept = Vec::new();
    for var in &options.env {
        if ours.contains(&var.name.to_ascii_uppercase()) {
            console.warn(format!(
                "{} is set by the launcher for this game; your value is not used",
                var.name
            ));
            continue;
        }
        command.env(&var.name, &var.value);
        kept.push(var.name.as_str());
    }
    if !kept.is_empty() {
        console.info(format!("Your environment variables: {}", kept.join(", ")));
    }
    if options.discrete_gpu && cfg!(target_os = "linux") {
        let vars = gpu::discrete_vars(&gpu::cards());
        if vars.is_empty() {
            console.warn("Discrete graphics card: none found, the game starts on the usual one");
        } else {
            for (name, value) in &vars {
                if !ours.contains(*name) {
                    command.env(name, value);
                }
            }
            console.info("Discrete graphics card: on");
        }
    }
    #[cfg(target_os = "linux")]
    ensure_utf8_locale(&mut command);
    tell_priority(options.priority, smooth, console);
    // On Linux the spawn gives it a session of its own, which is also its own group.
    #[cfg(all(unix, not(target_os = "linux")))]
    if wrapped {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    Ok((command, wrapped))
}

/// Whether the inherited POSIX locale variables resolve to a 7-bit ASCII locale
/// (`C`, `POSIX`, or unset), which causes Java's `UnixPath.encode` to fail with
/// `InvalidPathException` on non-ASCII mod or resourcepack filenames.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn needs_utf8_locale_fallback(
    lc_all: Option<&str>,
    lc_ctype: Option<&str>,
    lang: Option<&str>,
) -> bool {
    let effective = lc_all
        .filter(|v| !v.is_empty())
        .or_else(|| lc_ctype.filter(|v| !v.is_empty()))
        .or_else(|| lang.filter(|v| !v.is_empty()));
    match effective {
        None => true,
        Some(v) => v.eq_ignore_ascii_case("C") || v.eq_ignore_ascii_case("POSIX"),
    }
}

/// On Linux, when neither the game command nor the inherited environment
/// specifies a UTF-8 locale (for example minimal containers or systemd units
/// running under `C`/`POSIX`), fall back to `C.UTF-8` so Java's filesystem
/// encoding accepts non-ASCII filenames.
#[cfg(target_os = "linux")]
fn ensure_utf8_locale(command: &mut Command) {
    let explicit: std::collections::HashSet<String> = command
        .get_envs()
        .filter(|(_, v)| v.is_some())
        .map(|(k, _)| k.to_string_lossy().to_ascii_uppercase())
        .collect();
    if explicit.contains("LC_ALL") || explicit.contains("LC_CTYPE") || explicit.contains("LANG") {
        return;
    }
    let lc_all = std::env::var("LC_ALL").ok();
    let lc_ctype = std::env::var("LC_CTYPE").ok();
    let lang = std::env::var("LANG").ok();
    if needs_utf8_locale_fallback(lc_all.as_deref(), lc_ctype.as_deref(), lang.as_deref()) {
        command.env("LANG", "C.UTF-8");
        command.env("LC_CTYPE", "C.UTF-8");
        if lc_all.as_deref().is_some_and(|v| !v.is_empty()) {
            command.env("LC_ALL", "C.UTF-8");
        }
    }
}

/// Windows: the priority class with the usual no-window flag. Smooth play
/// raises a normal priority to above normal.
fn tell_priority(priority: Priority, smooth: bool, console: &crate::console::Console) {
    let priority = effective(priority, smooth);
    if cfg!(windows) && priority != Priority::Normal {
        console.info(format!("Game priority: {}", priority.word()));
    }
}

/// Smooth play raises a normal priority to above normal.
fn effective(priority: Priority, smooth: bool) -> Priority {
    if smooth && priority == Priority::Normal {
        Priority::AboveNormal
    } else {
        priority
    }
}

/// The game's process creation flags on Windows: always without a console window,
/// together with its effective priority class (`Normal`, `AboveNormal`, or `High`).
pub fn creation_flags(checked: &Checked, smooth: bool) -> u32 {
    let priority = effective(checked.options.priority, smooth);
    crate::lifecycle::child::WINDOWS_NO_WINDOW | priority.class()
}

/// `prefix… java args…`, with the same folder and environment changes.
fn wrap(command: Command, prefix: &[String]) -> Command {
    let mut wrapped = Command::new(&prefix[0]);
    wrapped.args(&prefix[1..]);
    wrapped.arg(command.get_program());
    wrapped.args(command.get_args());
    if let Some(dir) = command.get_current_dir() {
        wrapped.current_dir(dir);
    }
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => wrapped.env(name, value),
            None => wrapped.env_remove(name),
        };
    }
    wrapped
}

/// The game's Java under a wrapper: the wrapper itself once it has replaced
/// itself with Java (as gamemoderun, mangohud and prime-run do), else the first
/// process below it running `java`. Waits up to `limit`.
pub fn java_below(pid: u32, java: &Path, limit: Duration) -> Option<u32> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let deadline = std::time::Instant::now() + limit;
    let java = std::fs::canonicalize(java).unwrap_or_else(|_| java.to_path_buf());
    let mut system = System::new();
    loop {
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
        );
        let mut below = vec![Pid::from_u32(pid)];
        let mut index = 0;
        while index < below.len() && below.len() < 256 {
            let parent = below[index];
            if let Some(process) = system.process(parent)
                && process
                    .exe()
                    .is_some_and(|exe| std::fs::canonicalize(exe).is_ok_and(|e| e == java))
            {
                return Some(parent.as_u32());
            }
            below.extend(
                system
                    .processes()
                    .iter()
                    .filter(|(_, p)| p.parent() == Some(parent))
                    .map(|(child, _)| *child),
            );
            index += 1;
        }
        if std::time::Instant::now() >= deadline || system.process(Pid::from_u32(pid)).is_none() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether `pid` is still that Java (`java`) below `wrapper`: checked just before a
/// request goes to it, as its PID could belong to another program by then.
pub fn still_below(pid: u32, wrapper: u32, java: &Path) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let java = std::fs::canonicalize(java).unwrap_or_else(|_| java.to_path_buf());
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let Some(process) = system.process(Pid::from_u32(pid)) else {
        return false;
    };
    if !process
        .exe()
        .is_some_and(|exe| std::fs::canonicalize(exe).is_ok_and(|e| e == java))
    {
        return false;
    }
    let mut parent = process.parent();
    for _ in 0..64 {
        match parent {
            Some(p) if p.as_u32() == wrapper => return true,
            Some(p) => parent = system.process(p).and_then(sysinfo::Process::parent),
            None => return false,
        }
    }
    false
}

/// What a report says about these options: names and yes or no, never a value,
/// a command or a path.
pub fn report_facts(options: &Options) -> Value {
    if options.is_empty() {
        return Value::Null;
    }
    json!({
        "priority": options.priority.word(),
        "gamemode": options.gamemode,
        "discreteGpu": options.discrete_gpu,
        "env": options.env.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        "preLaunch": !options.pre_launch.is_empty(),
        "postExit": !options.post_exit.is_empty(),
        "wrapper": !options.wrapper.is_empty(),
    })
}

/// The graphics cards of a Linux computer, from `/sys/class/drm`.
pub mod gpu {
    use std::path::Path;

    pub const NVIDIA: &str = "0x10de";

    /// Each card's PCI vendor and whether it is the boot (usual) card.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Card {
        pub vendor: String,
        pub boot: bool,
    }

    pub fn cards() -> Vec<Card> {
        cards_in(Path::new("/sys/class/drm"))
    }

    /// The kernel drivers of the display devices with no PCI vendor (the chips of ARM
    /// computers: `vc4`, `panfrost`, `asahi`), from their `uevent`'s `DRIVER=`.
    pub fn soc_drivers() -> Vec<String> {
        soc_drivers_in(Path::new("/sys/class/drm"))
    }

    pub fn soc_drivers_in(drm: &Path) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(drm) else {
            return Vec::new();
        };
        let mut drivers: Vec<String> = entries
            .flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_prefix("card")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
            .filter(|entry| !entry.path().join("device/vendor").exists())
            .filter_map(|entry| {
                let uevent = std::fs::read_to_string(entry.path().join("device/uevent")).ok()?;
                uevent.lines().take(64).find_map(|line| {
                    let driver = line.strip_prefix("DRIVER=")?.trim().to_ascii_lowercase();
                    ((1..=32).contains(&driver.len())
                        && driver
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
                    .then_some(driver)
                })
            })
            .take(16)
            .collect();
        drivers.sort_unstable();
        drivers.dedup();
        drivers
    }

    pub fn cards_in(drm: &Path) -> Vec<Card> {
        let Ok(entries) = std::fs::read_dir(drm) else {
            return Vec::new();
        };
        let mut cards: Vec<(String, Card)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                // card0, card1: not connectors such as card0-HDMI-A-1.
                let number = name.strip_prefix("card")?;
                if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let device = entry.path().join("device");
                let read = |file: &str| {
                    std::fs::read_to_string(device.join(file))
                        .ok()
                        .map(|t| t.trim().to_ascii_lowercase())
                        .filter(|t| t.len() <= 16)
                };
                let vendor = read("vendor")?;
                let boot = read("boot_vga").is_some_and(|b| b == "1");
                Some((name, Card { vendor, boot }))
            })
            .take(16)
            .collect();
        cards.sort_by(|a, b| a.0.cmp(&b.0));
        cards.into_iter().map(|(_, card)| card).collect()
    }

    /// The variables that move the game to the card that is not the usual one:
    /// NVIDIA's render offload, else Mesa's `DRI_PRIME`.
    pub fn discrete_vars(cards: &[Card]) -> Vec<(&'static str, &'static str)> {
        if cards.len() < 2 {
            return Vec::new();
        }
        let other_nvidia = cards.iter().any(|c| !c.boot && c.vendor == NVIDIA);
        if other_nvidia {
            vec![
                ("__NV_PRIME_RENDER_OFFLOAD", "1"),
                ("__GLX_VENDOR_LIBRARY_NAME", "nvidia"),
                ("__VK_LAYER_NV_optimus", "NVIDIA_only"),
            ]
        } else {
            vec![("DRI_PRIME", "1")]
        }
    }
}

pub mod text;

#[cfg(test)]
mod tests;
