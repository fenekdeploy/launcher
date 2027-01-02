//! OpenGL or Vulkan for 26.2+.
//!
//! From 26.2 the game has two graphics backends and the argument
//! `--graphicsBackend opengl|vulkan`. With the argument the game does not fall back to
//! the other backend after a crash; its own "Default" tries Vulkan first, and OpenGL only
//! where Vulkan does not start (26.4.1; a test build of 26.4 picked one at random).
//! An installation chooses "As in the game", OpenGL or Vulkan:
//!
//! - The argument is built only from [`Backend`], never from text of a form or a file,
//!   and only for a game whose classpath has `lwjgl-vulkan` ([`offered`]).
//! - "As in the game" passes OpenGL when Iris, Oculus or OptiFine is on and draws its
//!   shaders only on OpenGL (Iris before 1.12, Oculus, OptiFine; Iris 1.12 for 26.3 and
//!   26.4 has its own Vulkan renderer), nothing when the game's own setting names a
//!   backend, OpenGL once the game crashed on Vulkan here, and otherwise the backend the
//!   game last ran on.
//! - The game's own words are read with a size limit, and only the known words count.

use std::io::Read as _;
use std::path::Path;

use crate::storage::models::{ArtifactRole, LockedArtifact};
use serde::{Deserialize, Serialize};

/// A graphics backend of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Opengl,
    Vulkan,
}

impl Backend {
    /// The word of the game's argument and of its `options.txt`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Opengl => "opengl",
            Self::Vulkan => "vulkan",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Opengl => Self::Vulkan,
            Self::Vulkan => Self::Opengl,
        }
    }

    /// Only the two known words, in any case.
    pub fn from_word(word: &str) -> Option<Self> {
        if word.eq_ignore_ascii_case("opengl") {
            Some(Self::Opengl)
        } else if word.eq_ignore_ascii_case("vulkan") {
            Some(Self::Vulkan)
        } else {
            None
        }
    }
}

/// What an installation asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// "As in the game": the game's own setting, held to the backend it last ran on.
    #[default]
    Game,
    Opengl,
    Vulkan,
}

impl Choice {
    pub fn is_game(&self) -> bool {
        *self == Self::Game
    }

    pub fn backend(self) -> Option<Backend> {
        match self {
            Self::Game => None,
            Self::Opengl => Some(Backend::Opengl),
            Self::Vulkan => Some(Backend::Vulkan),
        }
    }
}

impl From<Backend> for Choice {
    fn from(backend: Backend) -> Self {
        match backend {
            Backend::Opengl => Self::Opengl,
            Backend::Vulkan => Self::Vulkan,
        }
    }
}

/// An installation's graphics. Only what differs from "As in the game" with nothing
/// known is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default, skip_serializing_if = "Choice::is_game")]
    pub choice: Choice,
    /// The backend the game last ran on, from its own line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Backend>,
    /// The game on this computer has the choice ([`offered`]), from the install record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub offered: bool,
    /// A phone's game that can draw with Vulkan ([`on_phone`]), from the install
    /// record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phone: bool,
    /// How the last counted game ran on each backend, for "Smooth play".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opengl: Option<crate::frames::FrameSample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vulkan: Option<crate::frames::FrameSample>,
    /// `choice` came from the installation's modpack: a new version of the
    /// pack may change it, and the settings say "Set by the modpack's author".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_pack: bool,
    /// The player chose by hand: a pack never changes the choice again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hand: bool,
    /// What the pack's author set for the other kind of device (phones on a
    /// computer, computers on a phone), carried on when this installation is
    /// shared or published again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_other: Option<Backend>,
    /// The game crashed in its graphics on Vulkan here: a pack's Vulkan is not taken, and
    /// a computer's "As in the game" is OpenGL until that crashes too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vulkan_crashed: bool,
    /// The phone's Vulkan driver lacks what this game needs, or there is none,
    /// as the last launch's check found: the settings offer no Vulkan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phone_unfit: bool,
}

impl Record {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Keeps a counted game under the backend it ran on.
    pub fn counted(&mut self, backend: Backend, sample: crate::frames::FrameSample) {
        match backend {
            Backend::Opengl => self.opengl = Some(sample),
            Backend::Vulkan => self.vulkan = Some(sample),
        }
    }
}

/// A modpack's graphics for 26.2+, from its index's `graphicsBackend`
/// (computers) and `graphicsBackendPhone`, or the catalog's `graphics` {pc, phone}.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PackGraphics {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pc: Option<Backend>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<Backend>,
}

/// The index's keys.
pub const PACK_KEY: &str = "graphicsBackend";
pub const PACK_PHONE_KEY: &str = "graphicsBackendPhone";

/// One of the two words exactly, as a pack carries it; anything else, of any type
/// or length, is no choice (the pack installs all the same).
pub fn pack_word(value: &serde_json::Value) -> Option<Backend> {
    match value.as_str()? {
        "opengl" => Some(Backend::Opengl),
        "vulkan" => Some(Backend::Vulkan),
        _ => None,
    }
}

impl PackGraphics {
    /// The catalog's answer: `{"pc": …, "phone": …}`.
    pub fn from_catalog(value: &serde_json::Value) -> Self {
        Self {
            pc: pack_word(&value["pc"]),
            phone: pack_word(&value["phone"]),
        }
    }

    /// This device's side, and the other one.
    pub fn here(self) -> (Option<Backend>, Option<Backend>) {
        if crate::smooth::PHONE {
            (self.phone, self.pc)
        } else {
            (self.pc, self.phone)
        }
    }

    /// What an installation passes on to its pack: its own choice for this kind of
    /// device (only where the game has the choice), and the author's for the other.
    pub fn of(record: &Record) -> Self {
        let here = record
            .choice
            .backend()
            .filter(|_| record.offered || crate::smooth::PHONE);
        if crate::smooth::PHONE {
            Self {
                pc: record.for_other,
                phone: here,
            }
        } else {
            Self {
                pc: here,
                phone: record.for_other,
            }
        }
    }

    /// Writes the keys into a pack's index; a side without a choice writes none.
    pub fn write(self, index: &mut serde_json::Value) {
        if let Some(pc) = self.pc {
            index[PACK_KEY] = pc.word().into();
        }
        if let Some(phone) = self.phone {
            index[PACK_PHONE_KEY] = phone.word().into();
        }
    }
}

impl Record {
    /// Takes a pack's graphics on install or update. `pack` is this device's
    /// side; `vulkan_failed` is true when Vulkan already crashed on this device. The
    /// player's own choice is never changed; a pack's Vulkan where it failed leaves
    /// "As in the game", whose own protection works.
    pub fn take_pack(
        &mut self,
        pack: Option<Backend>,
        other: Option<Backend>,
        vulkan_failed: bool,
    ) {
        self.for_other = other;
        if self.hand {
            return;
        }
        match pack {
            Some(Backend::Vulkan) if vulkan_failed || self.vulkan_crashed => {
                self.choice = Choice::Game;
                self.by_pack = false;
            }
            Some(backend) => {
                self.choice = backend.into();
                self.by_pack = true;
            }
            // The author no longer sets one: theirs goes.
            None if self.by_pack => {
                self.choice = Choice::Game;
                self.by_pack = false;
            }
            None => {}
        }
    }

    /// The player chose by hand (settings or the crash button).
    pub fn chosen_by_hand(&mut self, choice: Choice) {
        if choice != self.choice || self.by_pack {
            self.hand = true;
            self.by_pack = false;
        }
        self.choice = choice;
    }

    /// The game crashed in its graphics: a crash on Vulkan is kept,
    /// and a pack's Vulkan gives way to "As in the game". `on` is the backend this very run
    /// was on, never [`Self::last`], which may be another day's: without one only the
    /// installation's own choice counts.
    pub fn graphics_crashed(&mut self, on: Option<Backend>) {
        let on = on
            .filter(|_| self.offered || self.phone)
            .or(self.choice.backend());
        if on == Some(Backend::Vulkan) {
            self.vulkan_crashed = true;
        } else if on.is_some() && self.offered && self.choice.is_game() {
            // OpenGL fails here as well: the game's own order and fallback again.
            self.vulkan_crashed = false;
        }
        if self.by_pack && self.choice == Choice::Vulkan {
            self.choice = Choice::Game;
            self.by_pack = false;
        }
    }
}

/// The game's argument.
pub const ARGUMENT: &str = "--graphicsBackend";

/// Whether this game has a choice on a computer: Mojang's `lwjgl-vulkan` is on its
/// classpath (26.2 and later, on this computer's system). Never on a phone, where the
/// launcher picks ([`on_phone`]).
pub fn offered<S: AsRef<str>>(classpath: &[S], artifacts: &[LockedArtifact]) -> bool {
    !crate::smooth::PHONE && has_vulkan(classpath, artifacts)
}

/// Whether a phone's game can draw with Vulkan: the same libraries as on a
/// computer, which the engine's own LWJGL stands in for. The launcher picks the backend
/// there; the installation's row waits for its design.
pub fn on_phone<S: AsRef<str>>(classpath: &[S], artifacts: &[LockedArtifact]) -> bool {
    crate::smooth::PHONE && has_vulkan(classpath, artifacts)
}

/// Mojang's `lwjgl-vulkan` is on the classpath. A game with no loader keeps its
/// libraries in the shared store under their hash, so the library's Maven name in the
/// installation record counts too, for an entry on the classpath.
pub fn has_vulkan<S: AsRef<str>>(classpath: &[S], artifacts: &[LockedArtifact]) -> bool {
    let by_path = classpath.iter().any(|entry| {
        let entry = entry.as_ref().replace('\\', "/");
        entry.contains("org/lwjgl/lwjgl-vulkan/")
    });
    by_path
        || artifacts.iter().any(|artifact| {
            artifact.role == ArtifactRole::Library
                && artifact
                    .provenance
                    .as_deref()
                    .is_some_and(|name| name.starts_with(VULKAN_LIBRARY))
                && classpath
                    .iter()
                    .any(|entry| entry.as_ref() == artifact.path)
        })
}

/// The Maven name of LWJGL's Vulkan binding, before its version.
const VULKAN_LIBRARY: &str = "org.lwjgl:lwjgl-vulkan:";

/// Whether the player's own game arguments already choose; theirs then stay alone.
pub fn typed<S: AsRef<str>>(game_arguments: &[S]) -> bool {
    game_arguments.iter().any(|argument| {
        let argument = argument.as_ref();
        argument == ARGUMENT || argument.starts_with("--graphicsBackend=")
    })
}

/// The game's arguments for a backend.
/// The backend the arguments name, if they name one of the two words.
pub fn named<S: AsRef<str>>(game_arguments: &[S]) -> Option<Backend> {
    let mut words = game_arguments.iter().map(AsRef::as_ref);
    while let Some(argument) = words.next() {
        if argument == ARGUMENT {
            return words.next().and_then(Backend::from_word);
        }
        if let Some(word) = argument.strip_prefix("--graphicsBackend=") {
            return Backend::from_word(word);
        }
    }
    None
}

pub fn arguments(backend: Backend) -> Vec<String> {
    vec![ARGUMENT.to_owned(), backend.word().to_owned()]
}

/// What a game folder says about graphics, read before a launch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Folder {
    /// The backend the game's own setting names; `None` for "Default", a missing
    /// file or anything else.
    pub preferred: Option<Backend>,
    /// Iris, Oculus or OptiFine is on.
    pub shaders: bool,
    /// Every shader mod that is on also draws on Vulkan (Iris 1.12 and later).
    pub shaders_on_vulkan: bool,
}

/// Why a backend is passed, for the console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Chosen,
    Shaders,
    /// The game crashed on Vulkan in this installation.
    VulkanCrashed,
    Last,
    /// A phone's "Smoothest" where Vulkan is not for this phone.
    Phone,
    /// A phone's "Smoothest" where the phone's driver has all the game needs.
    PhoneVulkan,
}

impl Why {
    pub fn words(self) -> &'static str {
        match self {
            Self::Chosen => "chosen for the installation",
            Self::Shaders => "this shader mod draws only on OpenGL",
            Self::VulkanCrashed => "the game crashed on Vulkan here",
            Self::Last => "the backend the game last ran on",
            Self::Phone => "the phone's own choice",
            Self::PhoneVulkan => "the phone's driver has all the game needs",
        }
    }
}

/// The backend to pass, or `None` to let the game decide.
pub fn decide(
    choice: Choice,
    last: Option<Backend>,
    vulkan_crashed: bool,
    folder: Folder,
    offered: bool,
) -> Option<(Backend, Why)> {
    if !offered {
        return None;
    }
    if let Some(backend) = choice.backend() {
        return Some((backend, Why::Chosen));
    }
    if folder.shaders && !folder.shaders_on_vulkan {
        return Some((Backend::Opengl, Why::Shaders));
    }
    if folder.preferred.is_some() {
        return None;
    }
    if vulkan_crashed {
        return Some((Backend::Opengl, Why::VulkanCrashed));
    }
    last.map(|backend| (backend, Why::Last))
}

/// The backend for a phone's game: always one, since a 26.4 snapshot picks at
/// random and never falls back, and the game's own setting is not the player's to find
/// on a phone. The installation's own choice first, OpenGL for shaders (even Iris's
/// Vulkan renderer: no phone's driver was checked with it), and for
/// "Smoothest" Vulkan where the phone's check allows it (`vulkan`,
/// [`crate::phone_vulkan::allowed`]), else OpenGL.
pub fn decide_on_phone(
    choice: Choice,
    folder: Folder,
    offered: bool,
    vulkan: bool,
) -> Option<(Backend, Why)> {
    if !offered {
        return None;
    }
    if let Some(backend) = choice.backend() {
        return Some((backend, Why::Chosen));
    }
    if folder.shaders {
        return Some((Backend::Opengl, Why::Shaders));
    }
    if vulkan {
        return Some((Backend::Vulkan, Why::PhoneVulkan));
    }
    Some((Backend::Opengl, Why::Phone))
}

/// The longest file read: the game's `options.txt` is a few kilobytes, the shader
/// mods' files less.
const MAX_BYTES: u64 = 256 * 1024;

/// A file of the game folder, `None` when missing, too large or not text.
fn read(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// The value of `key` in a `key:value` or `key=value` file, trimmed and without the
/// JSON quotes the game writes around a string.
fn value<'a>(text: &'a str, key: &str, separator: char) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (k, v) = line.split_once(separator)?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').trim())
    })
}

/// The backend `options.txt` names (`preferredGraphicsBackend`).
pub fn preferred(text: &str) -> Option<Backend> {
    let word = value(text, "preferredGraphicsBackend", ':')?;
    (word.len() <= 16)
        .then(|| Backend::from_word(word))
        .flatten()
}

/// Whether `jar` (a lowercase `.jar` file name in `mods/`) is the mod `name`
/// (`iris.jar`, `iris-fabric-1.11.4+mc26.2.jar`, `oculus_mc26.2.jar`).
fn mod_jar_named(jar: &str, name: &str) -> bool {
    jar.strip_prefix(name)
        .and_then(|rest| rest.as_bytes().first())
        .is_some_and(|b| matches!(b, b'-' | b'_' | b'+' | b'.'))
}

/// Whether a shader mod is on, and whether every one on also draws on Vulkan. Iris and
/// Oculus count as soon as their jar is on: before 1.12 Iris hooks
/// `RenderSystem.initRenderer` and queries `GL.getCapabilities()` during startup even
/// before a shaderpack is turned on, so it requires OpenGL on 26.2+. Iris 1.12 (26.3,
/// 26.4) brings its own Vulkan renderer ([`draws_on_vulkan`]). OptiFine checks
/// `optionsshaders.txt` and draws only on OpenGL. A settings file left behind by a removed
/// or disabled mod does not count.
fn shaders(game: &Path) -> (bool, bool) {
    let mods_dir = game.join("mods");
    let mods = mods_named(&mods_dir);
    let iris_like: Vec<&Jar> = mods
        .iter()
        .filter(|m| {
            ["iris", "oculus"]
                .iter()
                .any(|name| mod_jar_named(&m.lower, name))
        })
        .collect();
    let optifine = mods.iter().any(|m| m.lower.contains("optifine"))
        && read(&game.join("optionsshaders.txt")).is_some_and(|text| {
            value(&text, "shaderPack", '=')
                .is_some_and(|pack| !pack.is_empty() && !pack.eq_ignore_ascii_case("off"))
        });
    let on = !iris_like.is_empty() || optifine;
    let on_vulkan = on
        && !optifine
        && iris_like
            .iter()
            .all(|jar| draws_on_vulkan(&mods_dir, &jar.name));
    (on, on_vulkan)
}

/// The largest shader mod jar looked into: Iris is a few megabytes.
const MAX_JAR_BYTES: u64 = 64 * 1024 * 1024;

/// The most entries of a shader mod jar looked through: Iris has about 1,300.
const MAX_JAR_ENTRIES: usize = 20_000;

/// The folder of Iris's Vulkan renderer, there from Iris 1.12 (26.3, 26.4) on.
const IRIS_VULKAN: &str = "net/irisshaders/iris/vulkan/";

/// Whether a shader mod jar has Iris's Vulkan renderer: only its list of files is read,
/// with a size and a count limit; a jar that cannot be read counts as OpenGL only.
fn draws_on_vulkan(mods: &Path, jar: &std::ffi::OsStr) -> bool {
    // By the name it has on disk, never through a link.
    let Ok(Some(file)) = crate::storage::plain::open(mods, Path::new(jar)) else {
        return false;
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_JAR_BYTES)
    {
        return false;
    }
    let Ok(archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return false;
    };
    archive.len() <= MAX_JAR_ENTRIES
        && archive
            .file_names()
            .any(|name| name.is_ok_and(|name| name.starts_with(IRIS_VULKAN)))
}

/// A jar that is on in `mods/`: its name on disk, and in lower case to compare.
struct Jar {
    name: std::ffi::OsString,
    lower: String,
}

/// The jars that are on in `mods/`, a bounded look.
fn mods_named(mods: &Path) -> Vec<Jar> {
    let Ok(entries) = std::fs::read_dir(mods) else {
        return Vec::new();
    };
    entries
        .take(10_000)
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name();
            let lower = name.to_string_lossy().to_ascii_lowercase();
            lower.ends_with(".jar").then_some(Jar { name, lower })
        })
        .collect()
}

/// What the game folder says, read before a launch.
pub fn folder(game: &Path) -> Folder {
    let (shaders, shaders_on_vulkan) = shaders(game);
    Folder {
        preferred: read(&game.join("options.txt")).and_then(|text| preferred(&text)),
        shaders,
        shaders_on_vulkan,
    }
}

/// The game's line once its graphics device works:
/// `Using graphics backend Vulkan, using drivers: …`.
const USING: &str = "Using graphics backend ";

/// The backend a line of the game's output says it runs on, in plain or XML log
/// output. The words must start the logger's message, so a chat line that repeats them
/// does not count, nor one that writes the XML around them or a line of its own; only the word right after them is read, and the drivers and the rest
/// of the line are never kept.
pub fn seen(line: &str) -> Option<Backend> {
    let at = line.find(USING)?;
    let before = &line[..at];
    let starts_message = before.trim() == "<log4j:Message><![CDATA["
        || (before.ends_with("]: ") && before.matches("]: ").count() == 1);
    if !starts_message {
        return None;
    }
    let rest = &line[at + USING.len()..];
    let word = rest.split(',').next()?;
    (word.len() <= 16)
        .then(|| Backend::from_word(word.trim()))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_always_names_a_backend() {
        let none = Folder::default();
        assert_eq!(decide_on_phone(Choice::Game, none, false, false), None);
        assert_eq!(
            decide_on_phone(Choice::Game, none, true, false),
            Some((Backend::Opengl, Why::Phone))
        );
        assert_eq!(
            decide_on_phone(Choice::Vulkan, none, true, false),
            Some((Backend::Vulkan, Why::Chosen))
        );
        let shaders = Folder {
            preferred: Some(Backend::Vulkan),
            shaders: true,
            shaders_on_vulkan: false,
        };
        assert_eq!(
            decide_on_phone(Choice::Game, shaders, true, false),
            Some((Backend::Opengl, Why::Shaders))
        );
        // Iris's own Vulkan renderer is not taken on a phone: no phone's driver was
        // checked with it.
        let iris_vulkan = Folder {
            shaders_on_vulkan: true,
            ..shaders
        };
        assert_eq!(
            decide_on_phone(Choice::Game, iris_vulkan, true, true),
            Some((Backend::Opengl, Why::Shaders))
        );
        // "Smoothest" takes Vulkan where the phone's check allows it, never over shaders.
        assert_eq!(
            decide_on_phone(Choice::Game, none, true, true),
            Some((Backend::Vulkan, Why::PhoneVulkan))
        );
        assert_eq!(
            decide_on_phone(Choice::Opengl, none, true, true),
            Some((Backend::Opengl, Why::Chosen))
        );
        assert_eq!(
            decide_on_phone(Choice::Game, shaders, true, true),
            Some((Backend::Opengl, Why::Shaders))
        );
        // The game's own setting does not count on a phone.
        let preferred = Folder {
            preferred: Some(Backend::Vulkan),
            ..Folder::default()
        };
        assert_eq!(
            decide_on_phone(Choice::Game, preferred, true, false),
            Some((Backend::Opengl, Why::Phone))
        );
    }

    #[test]
    fn a_packs_graphics_are_only_the_two_words() {
        use serde_json::json;
        let read = |pc: serde_json::Value, phone: serde_json::Value| {
            PackGraphics::from_catalog(&json!({ "pc": pc, "phone": phone }))
        };
        assert_eq!(
            read(json!("vulkan"), json!("opengl")),
            PackGraphics {
                pc: Some(Backend::Vulkan),
                phone: Some(Backend::Opengl),
            }
        );
        for junk in [
            json!("Vulkan"),
            json!("OPENGL"),
            json!(" vulkan"),
            json!("vulkan\n"),
            json!("default"),
            json!(""),
            json!(1),
            json!(true),
            json!(["vulkan"]),
            json!({ "pc": "vulkan" }),
            json!(null),
            json!("v".repeat(1 << 20)),
            json!("--graphicsBackend vulkan"),
        ] {
            assert_eq!(
                read(junk.clone(), junk.clone()),
                PackGraphics::default(),
                "{junk}"
            );
        }
        assert_eq!(
            PackGraphics::from_catalog(&json!("vulkan")),
            PackGraphics::default()
        );
        assert_eq!(
            PackGraphics::from_catalog(&json!(null)),
            PackGraphics::default()
        );
    }

    #[test]
    fn a_pack_sets_the_choice_until_the_player_picks() {
        let mut record = Record::default();
        record.take_pack(Some(Backend::Vulkan), Some(Backend::Opengl), false);
        assert_eq!((record.choice, record.by_pack), (Choice::Vulkan, true));
        assert_eq!(record.for_other, Some(Backend::Opengl));
        // A new version changes it, and one without a choice gives it back.
        record.take_pack(Some(Backend::Opengl), None, false);
        assert_eq!((record.choice, record.by_pack), (Choice::Opengl, true));
        record.take_pack(None, None, false);
        assert_eq!((record.choice, record.by_pack), (Choice::Game, false));
        // The player's own choice stays, whatever the pack says later.
        record.take_pack(Some(Backend::Vulkan), None, false);
        record.chosen_by_hand(Choice::Opengl);
        assert_eq!(
            (record.choice, record.by_pack, record.hand),
            (Choice::Opengl, false, true)
        );
        record.take_pack(Some(Backend::Vulkan), None, false);
        record.take_pack(None, None, false);
        assert_eq!(record.choice, Choice::Opengl);
        // Keeping the pack's choice by hand makes it the player's.
        let mut kept = Record::default();
        kept.take_pack(Some(Backend::Vulkan), None, false);
        kept.chosen_by_hand(Choice::Vulkan);
        assert_eq!((kept.by_pack, kept.hand), (false, true));
        // A player who never chose keeps "As in the game" when the pack sets none.
        let mut plain = Record::default();
        plain.take_pack(None, Some(Backend::Vulkan), false);
        assert_eq!((plain.choice, plain.by_pack), (Choice::Game, false));
    }

    #[test]
    fn a_packs_vulkan_never_goes_where_vulkan_crashed() {
        let mut record = Record::default();
        record.take_pack(Some(Backend::Vulkan), None, true);
        assert_eq!((record.choice, record.by_pack), (Choice::Game, false));
        // OpenGL works everywhere and is taken as it is.
        record.take_pack(Some(Backend::Opengl), None, true);
        assert_eq!((record.choice, record.by_pack), (Choice::Opengl, true));
        // A graphics crash on the pack's Vulkan: noted, and the pack's choice goes.
        let mut crashed = Record::default();
        crashed.take_pack(Some(Backend::Vulkan), None, false);
        crashed.graphics_crashed(None);
        assert_eq!(
            (crashed.choice, crashed.by_pack, crashed.vulkan_crashed),
            (Choice::Game, false, true)
        );
        crashed.take_pack(Some(Backend::Vulkan), None, false);
        assert_eq!(crashed.choice, Choice::Game);
        // The player's own Vulkan stays theirs after a crash; the crash button offers OpenGL.
        let mut own = Record::default();
        own.chosen_by_hand(Choice::Vulkan);
        own.graphics_crashed(None);
        assert_eq!((own.choice, own.vulkan_crashed), (Choice::Vulkan, true));
        // An OpenGL crash says nothing about Vulkan.
        let mut gl = Record {
            last: Some(Backend::Opengl),
            ..Record::default()
        };
        gl.graphics_crashed(gl.last);
        assert!(!gl.vulkan_crashed);
        // Vulkan named by the cause counts only for a game that has the choice.
        gl.graphics_crashed(Some(Backend::Vulkan));
        assert!(!gl.vulkan_crashed);
    }

    #[test]
    fn an_installation_passes_its_own_choice_on() {
        let mut record = Record {
            offered: true,
            ..Record::default()
        };
        assert_eq!(PackGraphics::of(&record), PackGraphics::default());
        record.chosen_by_hand(Choice::Vulkan);
        record.for_other = Some(Backend::Opengl);
        let pack = PackGraphics::of(&record);
        assert_eq!(pack.here(), (Some(Backend::Vulkan), Some(Backend::Opengl)));
        let mut index = serde_json::json!({});
        pack.write(&mut index);
        if !crate::smooth::PHONE {
            assert_eq!(
                index,
                serde_json::json!({ "graphicsBackend": "vulkan", "graphicsBackendPhone": "opengl" })
            );
        }
        // A game without the choice passes nothing of its own.
        let old = Record {
            offered: false,
            choice: Choice::Vulkan,
            ..Record::default()
        };
        if !crate::smooth::PHONE {
            assert_eq!(PackGraphics::of(&old).pc, None);
        }
    }

    #[test]
    fn only_a_game_with_lwjgl_vulkan_has_the_choice() {
        assert!(offered(
            &[
                "libraries/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3.jar",
                "libraries/org/lwjgl/lwjgl-vulkan/3.4.3/lwjgl-vulkan-3.4.3.jar",
            ],
            &[]
        ));
        assert!(offered(
            &[r"libraries\org\lwjgl\lwjgl-vulkan\3.4.1\lwjgl-vulkan-3.4.1.jar"],
            &[]
        ));
        assert!(!offered(
            &[
                "libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar",
                "libraries/org/lwjgl/lwjgl-opengl/3.3.3/lwjgl-opengl-3.3.3.jar",
                "mods/lwjgl-vulkan-fake.jar",
            ],
            &[]
        ));
        assert!(!offered::<&str>(&[], &[]));
    }

    fn library(path: &str, name: Option<&str>) -> LockedArtifact {
        LockedArtifact {
            role: ArtifactRole::Library,
            path: path.to_owned(),
            size: 1,
            algorithm: crate::storage::models::HashAlgorithm::Sha1,
            digest: "0".repeat(40),
            url: String::new(),
            provenance: name.map(str::to_owned),
        }
    }

    #[test]
    fn a_shared_library_counts_by_its_maven_name() {
        // A game with no loader: libraries under their hash in the shared store.
        let vulkan = "shared/libraries/1111111111111111111111111111111111111111/artifact.jar";
        let core = "shared/libraries/2222222222222222222222222222222222222222/artifact.jar";
        let artifacts = [
            library(core, Some("org.lwjgl:lwjgl:3.4.3")),
            library(vulkan, Some("org.lwjgl:lwjgl-vulkan:3.4.3")),
        ];
        assert!(offered(&[core, vulkan], &artifacts));
        // Not on the classpath, another library, no name, or not a library: no choice.
        assert!(!offered(&[core], &artifacts));
        let other = [library(vulkan, Some("org.lwjgl:lwjgl-vulkanish:3.4.3"))];
        assert!(!offered(&[vulkan], &other));
        assert!(!offered(&[vulkan], &[library(vulkan, None)]));
        let mut client = library(vulkan, Some("org.lwjgl:lwjgl-vulkan:3.4.3"));
        client.role = ArtifactRole::Client;
        assert!(!offered(&[vulkan], &[client]));
    }

    #[test]
    fn the_argument_comes_only_from_the_two_words() {
        assert_eq!(arguments(Backend::Opengl), ["--graphicsBackend", "opengl"]);
        assert_eq!(arguments(Backend::Vulkan), ["--graphicsBackend", "vulkan"]);
        assert_eq!(Backend::from_word("VULKAN"), Some(Backend::Vulkan));
        for junk in [
            "",
            "gl",
            "vulkan ",
            "metal",
            "opengl;rm",
            "default",
            "vulkan\n--demo",
        ] {
            assert_eq!(Backend::from_word(junk), None, "{junk:?}");
        }
        assert!(typed(&["--width", "854", "--graphicsBackend", "vulkan"]));
        assert!(typed(&["--graphicsBackend=opengl"]));
        assert!(!typed(&["--graphicsBackendX", "--width"]));
    }

    #[test]
    fn the_choice_and_the_folder_decide_in_order() {
        let none = Folder::default();
        let shaders = Folder {
            shaders: true,
            ..none
        };
        let own = Folder {
            preferred: Some(Backend::Vulkan),
            ..none
        };
        let last = Some(Backend::Vulkan);
        // No lwjgl-vulkan: never an argument.
        assert_eq!(decide(Choice::Vulkan, last, false, none, false), None);
        // A chosen backend wins over everything.
        assert_eq!(
            decide(Choice::Vulkan, None, false, shaders, true),
            Some((Backend::Vulkan, Why::Chosen))
        );
        assert_eq!(
            decide(Choice::Opengl, last, false, own, true),
            Some((Backend::Opengl, Why::Chosen))
        );
        // "As in the game": shaders first, then the game's own setting, then the last one.
        assert_eq!(
            decide(Choice::Game, last, false, shaders, true),
            Some((Backend::Opengl, Why::Shaders))
        );
        assert_eq!(decide(Choice::Game, last, false, own, true), None);
        assert_eq!(
            decide(Choice::Game, last, false, none, true),
            Some((Backend::Vulkan, Why::Last))
        );
        // Iris with its own Vulkan renderer (1.12+) holds nothing: the game's own
        // setting, then the last backend, as with no shader mod.
        let iris_vulkan = Folder {
            shaders: true,
            shaders_on_vulkan: true,
            ..none
        };
        assert_eq!(
            decide(Choice::Game, last, false, iris_vulkan, true),
            Some((Backend::Vulkan, Why::Last))
        );
        assert_eq!(
            decide(
                Choice::Game,
                last,
                false,
                Folder {
                    preferred: Some(Backend::Vulkan),
                    ..iris_vulkan
                },
                true
            ),
            None
        );
        assert_eq!(decide(Choice::Game, None, false, none, true), None);
    }

    #[test]
    fn after_a_crash_on_vulkan_as_in_the_game_is_opengl() {
        let none = Folder::default();
        let launch =
            |r: &Record, folder| decide(r.choice, r.last, r.vulkan_crashed, folder, r.offered);
        // As the launch service keeps a crash: noted, and the last backend forgotten.
        let crash = |r: &mut Record| {
            r.graphics_crashed(r.last);
            r.last = None;
        };
        let mut record = Record {
            offered: true,
            last: Some(Backend::Vulkan),
            ..Record::default()
        };
        crash(&mut record);
        let opengl = Some((Backend::Opengl, Why::VulkanCrashed));
        assert_eq!(launch(&record, none), opengl);
        // It stays there once the game has run on OpenGL.
        record.last = Some(Backend::Opengl);
        assert_eq!(launch(&record, none), opengl);
        // The game's own setting and the player's choice still win.
        let own = Folder {
            preferred: Some(Backend::Vulkan),
            ..none
        };
        assert_eq!(launch(&record, own), None);
        let mut chosen = record;
        chosen.chosen_by_hand(Choice::Vulkan);
        assert_eq!(launch(&chosen, none), Some((Backend::Vulkan, Why::Chosen)));
        // OpenGL crashes too: back to the game's own order, which can fall back.
        crash(&mut record);
        assert_eq!(launch(&record, none), None);
        // A game that ended while Vulkan started, before it said what it runs on.
        let mut early = Record {
            offered: true,
            ..Record::default()
        };
        early.graphics_crashed(Some(Backend::Vulkan));
        assert_eq!(launch(&early, none), opengl);
        // A game held to OpenGL that ran on Vulkan before.
        let mut held = Record {
            offered: true,
            last: Some(Backend::Vulkan),
            ..Record::default()
        };
        held.graphics_crashed(Some(Backend::Opengl));
        assert!(!held.vulkan_crashed);
        // Nothing says what this run was on: nothing is learned.
        held.graphics_crashed(None);
        assert!(!held.vulkan_crashed);
        early.graphics_crashed(None);
        assert!(early.vulkan_crashed);
        // A phone keeps the note: it decides in its own way.
        let mut phone = Record {
            phone: true,
            vulkan_crashed: true,
            last: Some(Backend::Opengl),
            ..Record::default()
        };
        phone.graphics_crashed(phone.last);
        assert!(phone.vulkan_crashed);
    }

    #[test]
    fn options_name_a_backend_only_with_a_known_word() {
        let file = |line: &str| format!("version:4671\nfov:0.0\n{line}\nguiScale:0\n");
        assert_eq!(
            preferred(&file("preferredGraphicsBackend:\"vulkan\"")),
            Some(Backend::Vulkan)
        );
        assert_eq!(
            preferred(&file("preferredGraphicsBackend:opengl")),
            Some(Backend::Opengl)
        );
        assert_eq!(
            preferred(&file("preferredGraphicsBackend:\"default\"")),
            None
        );
        assert_eq!(preferred(&file("preferredGraphicsBackend:\"metal\"")), None);
        assert_eq!(
            preferred(&file("preferredGraphicsBackendX:\"vulkan\"")),
            None
        );
        assert_eq!(
            preferred(&file(&format!(
                "preferredGraphicsBackend:{}",
                "v".repeat(100_000)
            ))),
            None
        );
        assert_eq!(preferred("garbage\0\u{1}:::"), None);
        assert_eq!(preferred(""), None);
    }

    #[test]
    fn a_shaderpack_counts_only_with_its_mod_on() {
        let game = tempfile::tempdir().unwrap();
        let root = game.path();
        std::fs::create_dir_all(root.join("mods")).unwrap();
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::write(
            root.join("config/iris.properties"),
            "#Iris\nenableShaders=true\nshaderPack=ComplementaryReimagined_r5.5.zip\n",
        )
        .unwrap();
        // The settings of a removed (or turned off) Iris do not count.
        assert!(!folder(root).shaders);
        std::fs::write(root.join("mods/iris-fabric-1.9.6+mc26.3.jar.disabled"), b"").unwrap();
        assert!(!folder(root).shaders);
        // Unrelated mod sharing the prefix must not count.
        std::fs::write(root.join("mods/irish-hats-1.0.jar"), b"").unwrap();
        assert!(!folder(root).shaders);
        // An enabled Iris jar requires OpenGL even with shaders off or no config yet.
        std::fs::remove_file(root.join("config/iris.properties")).unwrap();
        std::fs::write(root.join("mods/Iris-Fabric-1.11.4+mc26.2.jar"), b"").unwrap();
        assert!(folder(root).shaders);
        std::fs::write(
            root.join("config/iris.properties"),
            "enableShaders=false\nshaderPack=pack.zip\n",
        )
        .unwrap();
        assert!(folder(root).shaders);
        std::fs::remove_file(root.join("mods/Iris-Fabric-1.11.4+mc26.2.jar")).unwrap();
        // Oculus behaves the same way.
        std::fs::write(root.join("mods/oculus-mc26.2-1.8.0.jar"), b"").unwrap();
        assert!(folder(root).shaders);
        std::fs::remove_file(root.join("mods/oculus-mc26.2-1.8.0.jar")).unwrap();
        // OptiFine still checks optionsshaders.txt.
        std::fs::write(root.join("mods/OptiFine_26.3_HD_U_J1.jar"), b"").unwrap();
        std::fs::write(root.join("optionsshaders.txt"), "shaderPack=OFF\n").unwrap();
        assert!(!folder(root).shaders);
        std::fs::write(root.join("optionsshaders.txt"), "shaderPack=BSL_v10.zip\n").unwrap();
        assert!(folder(root).shaders);
        // The game's own setting.
        std::fs::write(
            root.join("options.txt"),
            "preferredGraphicsBackend:\"opengl\"\n",
        )
        .unwrap();
        assert_eq!(folder(root).preferred, Some(Backend::Opengl));
    }

    /// A jar with these entries, as a shader mod's.
    fn jar(path: &Path, entries: &[&str]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for entry in entries {
            zip.start_file(*entry, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, b"x").unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn iris_with_its_vulkan_renderer_does_not_hold_opengl() {
        let game = tempfile::tempdir().unwrap();
        let root = game.path();
        let mods = root.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        // Iris 1.12 for 26.4 (its Vulkan renderer's folder).
        let new_iris = mods.join("iris-fabric-1.12.4+mc26.4.jar");
        jar(
            &new_iris,
            &[
                "fabric.mod.json",
                "net/irisshaders/iris/vulkan/VulkanChecks.class",
            ],
        );
        let found = folder(root);
        assert!(found.shaders && found.shaders_on_vulkan);
        assert_eq!(decide(Choice::Game, None, false, found, true), None);
        // Iris 1.11 for 26.2 has none: OpenGL.
        std::fs::remove_file(&new_iris).unwrap();
        let old_iris = mods.join("iris-fabric-1.11.4+mc26.2.jar");
        jar(
            &old_iris,
            &[
                "fabric.mod.json",
                "net/irisshaders/iris/Iris.class",
                // A name that only looks like the folder.
                "net/irisshaders/iris/vulkanish/A.class",
                "assets/net/irisshaders/iris/vulkan/a.png",
            ],
        );
        let found = folder(root);
        assert!(found.shaders && !found.shaders_on_vulkan);
        assert_eq!(
            decide(Choice::Game, Some(Backend::Vulkan), false, found, true),
            Some((Backend::Opengl, Why::Shaders))
        );
        // A jar that is not a zip, or an empty one, is OpenGL only.
        std::fs::write(&old_iris, b"not a zip").unwrap();
        assert!(!folder(root).shaders_on_vulkan);
        std::fs::write(&old_iris, b"").unwrap();
        assert!(!folder(root).shaders_on_vulkan);
        std::fs::remove_file(&old_iris).unwrap();
        // With an old Oculus beside the new Iris, OpenGL still.
        jar(
            &new_iris,
            &["net/irisshaders/iris/vulkan/VulkanChecks.class"],
        );
        std::fs::write(mods.join("oculus-mc26.2-1.8.0.jar"), b"").unwrap();
        assert!(!folder(root).shaders_on_vulkan);
        std::fs::remove_file(mods.join("oculus-mc26.2-1.8.0.jar")).unwrap();
        // OptiFine with a shaderpack on is OpenGL only, whatever Iris is there.
        std::fs::write(mods.join("OptiFine_26.3_HD_U_J1.jar"), b"").unwrap();
        std::fs::write(
            root.join("optionsshaders.txt"),
            "shaderPack=BSL_v10.zip
",
        )
        .unwrap();
        assert!(!folder(root).shaders_on_vulkan);
        // A folder named like a jar counts as nothing.
        let game = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(game.path().join("mods/iris-1.12.jar")).unwrap();
        assert_eq!(folder(game.path()), Folder::default());
    }

    #[test]
    fn the_game_line_tells_the_backend_and_nothing_else() {
        assert_eq!(
            seen(
                "[12:00:01] [Render thread/INFO]: Using graphics backend Vulkan, using drivers: NVIDIA 591.44"
            ),
            Some(Backend::Vulkan)
        );
        assert_eq!(
            seen(
                "[Render thread/INFO]: Using graphics backend OpenGL, using drivers: 4.6 (Core Profile) Mesa 25.2"
            ),
            Some(Backend::Opengl)
        );
        assert_eq!(seen("Using graphics backend Metal, using drivers: x"), None);
        assert_eq!(seen("Using graphics backend "), None);
        assert_eq!(
            seen(&format!("Using graphics backend {}", "V".repeat(10_000))),
            None
        );
        assert_eq!(
            seen("Graphics backend forced to vulkan by launch argument"),
            None
        );
        assert_eq!(
            seen("<log4j:Message><![CDATA[Using graphics backend Vulkan, using drivers: x]]>"),
            Some(Backend::Vulkan)
        );
        assert_eq!(
            seen("  <log4j:Message><![CDATA[Using graphics backend OpenGL, using drivers: x]]>"),
            Some(Backend::Opengl)
        );
        // Chat that repeats the words is not the game, whatever stands before them.
        for chat in [
            "Using graphics backend OpenGL, using drivers: x",
            "<log4j:Message><![CDATA[[CHAT] <Bob> <![CDATA[Using graphics backend OpenGL, x]]>",
            "[12:00:02] [Render thread/INFO]: [CHAT] <![CDATA[Using graphics backend OpenGL, x",
        ] {
            assert_eq!(seen(chat), None, "{chat}");
        }
        assert_eq!(
            seen(
                "[12:00:02] [Render thread/INFO]: [System] [CHAT] <Bob> Using graphics backend Vulkan, x"
            ),
            None
        );
        assert_eq!(
            seen(
                "[12:00:02] [Render thread/INFO]: [System] [CHAT] <Bob> ]: Using graphics backend Vulkan, x"
            ),
            None
        );
        assert_eq!(
            seen(
                "<log4j:Message><![CDATA[[System] [CHAT] <Bob> Using graphics backend Vulkan, x]]>"
            ),
            None
        );
        assert_eq!(seen("Using graphics backendVulkan,"), None);
    }
}
