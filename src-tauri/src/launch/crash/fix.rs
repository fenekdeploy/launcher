//! Fixes of a crash in one click: turn off the mod the loader names, give the
//! game the memory it ran out of, put in the Java its mods need.
//!
//! Worked out after the run from the installation as it is now, so a button
//! is offered only when it can work: the mod's jar is in `mods/` and nothing
//! else there needs it, the memory fits this computer, the launcher has that
//! Java. What a button changes goes in [`CrashFix`]; the player can turn the
//! mod back on, and the settings keep the memory and Java it chose.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{CrashAction, CrashDiagnosis, CrashKind};

/// What the one-click actions change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashFix {
    /// The jar in `mods/` that [`CrashAction::DisableMod`] turns off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable: Option<String>,
    /// The memory [`CrashAction::RaiseMemory`] gives the game, in MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u32>,
    /// The ID of the mod [`CrashAction::SaveMemory`] puts in from the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mod: Option<String>,
    /// The launcher's Java that [`CrashAction::InstallJava`] puts in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_major: Option<u16>,
    /// The backend [`CrashAction::SwitchGraphics`] starts the game on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphics: Option<crate::graphics::Backend>,
    /// The driver [`CrashAction::CompatMode`] starts the game on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat: Option<crate::compat::Driver>,
    /// The fast driver did not open the game: the launcher took LLVMpipe and starts the
    /// game again by itself, without a second question.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compat_retry: bool,
}

impl CrashFix {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The Java the game ran on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JavaInUse {
    /// The major the version asks for (after the launcher's own mapping).
    pub declared: u16,
    /// The major of the Java that ran.
    pub major: u16,
    /// The player's own Java, not the launcher's.
    pub custom: bool,
}

/// The installation as it is after the run.
pub struct Setup<'a> {
    /// Its `mods/` folder, when it has a loader.
    pub mods: Option<&'a Path>,
    /// The memory it ran with and the most this computer allows, in MiB.
    pub heap_mib: u32,
    pub heap_limit_mib: Option<u32>,
    pub java: Option<JavaInUse>,
    /// The game has the OpenGL or Vulkan choice (26.2+), on a computer.
    pub graphics: bool,
    /// Compatibility mode as it was, where this computer can take it.
    pub compat: Option<crate::compat::Record>,
    /// The driver's maker page or Windows Update can open (Windows): elsewhere the
    /// driver comes with the system.
    pub driver_page: bool,
    /// The mods that make the game's Java need less memory, by ID, any one of them being
    /// enough (Smooth play's plan): on a phone, for a loader they are made for.
    pub memory_mods: Vec<String>,
}

/// Mods that almost every other one needs: turning one off never fixes a
/// crash, it only moves it.
pub(crate) const KEPT: &[&str] = &[
    "minecraft",
    "java",
    "fabricloader",
    "fabric-loader",
    "fabric",
    "fabric-api",
    "quilt_loader",
    "quilted_fabric_api",
    "qsl",
    "forge",
    "neoforge",
    "fml",
];

/// Bounds of the look into `mods/` after a crash: how many files, how large
/// one may be and how long it may take in all.
const MAX_FILES: usize = 2000;
pub(crate) const MAX_JAR_BYTES: u64 = 256 * 1024 * 1024;
const MAX_LOOK: Duration = Duration::from_secs(15);

/// The analyzer's words for a mod's native library that does not load here
/// (`mod_native_incompatible` in `shared/crash-analyze`).
const NATIVE_AREAS: &[&str] = &[
    "android_native",
    "android_align",
    "macos_arch",
    "platform_native",
];

/// Less than this more memory is not worth a button.
const MIN_RAISE_MIB: u32 = 512;

/// Adds the one-click fixes this crash allows, first among its actions; a
/// mod from the catalog (`UpdateMod`) stays first.
pub fn offer(d: &mut CrashDiagnosis, setup: &Setup<'_>) {
    if let Some(id) = setup.mods.and_then(|mods| mod_with_library(d, mods)) {
        d.details.insert("modId".to_owned(), id);
    }
    let mut fixes = Vec::new();
    // A game that crashed inside the driver: a newer driver first, the mode after it.
    if d.kind == CrashKind::GraphicsDriver && setup.driver_page {
        fixes.push(CrashAction::UpdateDriver);
    }
    // For a player whose card cannot run the game, the one button that starts it.
    if let Some((driver, retry)) = compat_fix(d, setup) {
        d.fix.compat = Some(driver);
        d.fix.compat_retry = retry;
        fixes.push(CrashAction::CompatMode);
    }
    if let Some(java) = java_fix(d, setup) {
        d.fix.java_major = Some(java);
        fixes.push(CrashAction::InstallJava);
    }
    if let Some(mib) = memory_fix(d, setup) {
        d.fix.memory_mib = Some(mib);
        fixes.push(CrashAction::RaiseMemory);
    }
    if let Some(id) = memory_mod(d, setup) {
        d.fix.memory_mod = Some(id);
        fixes.push(CrashAction::SaveMemory);
    }
    if let Some(backend) = graphics_fix(d, setup) {
        d.fix.graphics = Some(backend);
        fixes.push(CrashAction::SwitchGraphics);
    }
    if let Some(file) = setup.mods.and_then(|mods| mod_to_disable(d, mods)) {
        d.fix.disable = Some(file);
        fixes.push(CrashAction::DisableMod);
    }
    let at = usize::from(d.actions.first() == Some(&CrashAction::UpdateMod));
    for (n, action) in fixes.into_iter().enumerate() {
        d.actions.insert(at + n, action);
    }
}

/// The leading number of "21", "21 or later", ">=21", "Java 17".
fn leading_major(text: &str) -> Option<u16> {
    let digits: String = text
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    let major: u16 = digits.parse().ok()?;
    // "1.8" is Java 8.
    if major == 1 {
        let rest = text.split_once("1.")?.1;
        return leading_major(rest).filter(|m| *m <= 8);
    }
    Some(major)
}

fn java_fix(d: &CrashDiagnosis, setup: &Setup<'_>) -> Option<u16> {
    let java = setup.java?;
    match d.kind {
        CrashKind::JavaTooOld => {
            let required = leading_major(d.details.get("required")?)?;
            let major = java_for(required.max(java.declared))?;
            // The Java that ran already is that new: something else is wrong.
            (major > java.major || java.custom).then_some(major)
        }
        // The player's own Java, or one chosen for mods, is newer than the
        // version starts on: back to the version's own.
        CrashKind::JavaTooNew => {
            (java.custom || java.major > java.declared).then_some(java.declared)
        }
        _ => None,
    }
}

/// The launcher's Java that runs code built for `major`: a computer's for mods, or one
/// of the phone's four.
fn java_for(major: u16) -> Option<u16> {
    if cfg!(target_os = "android") {
        crate::runtime::app::choose(major, &crate::runtime::app::MAJORS)
    } else {
        crate::runtime::java_for_mods(major)
    }
}

/// The other backend, when the game failed on a known one: with the argument the game
/// never tries the other by itself.
fn graphics_fix(d: &CrashDiagnosis, setup: &Setup<'_>) -> Option<crate::graphics::Backend> {
    if !setup.graphics
        || !matches!(
            d.kind,
            CrashKind::OpenglUnsupported | CrashKind::GraphicsDriver | CrashKind::PhoneGraphics
        )
    {
        return None;
    }
    let ran = crate::graphics::Backend::from_word(d.details.get("backend")?)?;
    Some(ran.other())
}

/// Compatibility mode after a game that could not open its window or crashed
/// inside the driver: turned on from the fast driver, or, when the fast driver was the one that failed, LLVMpipe
/// at once. `true`: the launcher turns it on or moves it to LLVMpipe and starts the game
/// again by itself, unless the player turned the mode off themselves,
/// where only the button offers it. Nothing after LLVMpipe.
fn compat_fix(d: &CrashDiagnosis, setup: &Setup<'_>) -> Option<(crate::compat::Driver, bool)> {
    use crate::compat::Driver;
    let record = setup.compat?;
    let graphics = matches!(
        d.kind,
        CrashKind::OpenglUnsupported | CrashKind::GraphicsDriver
    );
    if !record.on {
        // A crash inside the driver is a button only: a newer driver may fix it.
        return match d.kind {
            CrashKind::OpenglUnsupported => Some((Driver::Fast, !record.chosen)),
            CrashKind::GraphicsDriver => Some((Driver::Fast, false)),
            _ => None,
        };
    }
    crate::compat::falls_back(&record, graphics).then_some((Driver::Software, true))
}

fn memory_fix(d: &CrashDiagnosis, setup: &Setup<'_>) -> Option<u32> {
    // Memory set by the installation's own JVM options is changed there.
    if !d.actions.contains(&CrashAction::MemorySettings) {
        return None;
    }
    let limit = setup.heap_limit_mib?;
    let wanted: u32 = match d.kind {
        CrashKind::OutOfMemory | CrashKind::NotResponding => {
            d.details.get("suggested")?.parse().ok()?
        }
        // The pack's own minimum, rounded up to a whole half GiB. A device that cannot
        // give the minimum gets no raise: less than the pack refuses to start with
        // would only take the device's memory (a 4 GiB phone offered 3072 for 4096).
        CrashKind::PackNeedsMemory => {
            let required: u32 = d.details.get("required")?.parse().ok()?;
            if required > limit {
                return None;
            }
            required.checked_add(511)? / 512 * 512
        }
        _ => return None,
    };
    let mib = wanted.min(limit);
    (mib >= setup.heap_mib.saturating_add(MIN_RAISE_MIB)).then_some(mib)
}

/// The mod that makes the game's Java need less memory, after a game whose heap ran
/// out, while `mods/` has none of its kind.
fn memory_mod(d: &CrashDiagnosis, setup: &Setup<'_>) -> Option<String> {
    let area = d.details.get("area")?;
    if d.kind != CrashKind::OutOfMemory || !super::HEAP_AREAS.contains(&area.as_str()) {
        return None;
    }
    let id = setup.memory_mods.first()?;
    (!has_mod(setup.mods?, &setup.memory_mods)).then(|| id.clone())
}

/// Whether a jar of `mods/` is one of these mods. A look cut short counts as yes: nothing
/// is offered that may be there.
fn has_mod(mods: &Path, ids: &[String]) -> bool {
    let started = Instant::now();
    jars_in(mods).iter().any(|jar| {
        started.elapsed() > MAX_LOOK
            || open_jar(mods, jar, MAX_JAR_BYTES).is_some_and(|file| {
                mod_meta::read(std::io::BufReader::new(file))
                    .iter()
                    .any(|m| m.mods.iter().any(|p| ids.contains(&p.id)))
            })
    })
}

/// The one mod of `mods/` that brought the library the game stopped on: the log names only
/// the library, a Java module ("required by kotlin.stdlib.jdk7") or a native file, after
/// which the analyzer only guesses the mod (`zstd` for Distant Horizons). None when
/// several carry it.
fn mod_with_library(d: &CrashDiagnosis, mods: &Path) -> Option<String> {
    if d.kind != CrashKind::ModFailedToLoad {
        return None;
    }
    let named = |key: &str| d.details.get(key).filter(|l| !l.is_empty());
    let native = named("area")
        .filter(|area| NATIVE_AREAS.contains(&area.as_str()))
        .and_then(|_| named("module"));
    let library = match native {
        Some(file) => file,
        None if d.details.contains_key("modId") => return None,
        None => named("requiredBy")?,
    };
    let started = Instant::now();
    let mut found = None;
    for jar in jars_in(mods) {
        if started.elapsed() > MAX_LOOK {
            return None;
        }
        let carries = open_jar(mods, &jar, MAX_JAR_BYTES).is_some_and(|file| {
            let jar = std::io::BufReader::new(file);
            if native.is_some() {
                mod_meta::carries_library(jar, library)
            } else {
                mod_meta::carries_module(jar, library)
            }
        });
        if !carries {
            continue;
        }
        let manifests = mod_meta::read(std::io::BufReader::new(open_jar(
            mods,
            &jar,
            MAX_JAR_BYTES,
        )?));
        let own = manifests
            .iter()
            .flat_map(|m| &m.mods)
            .find(|p| !p.nested && !p.alias)?;
        if found.replace(own.id.clone()).is_some() {
            return None;
        }
    }
    found
}

/// The kinds that name the one mod at fault, and the mod it is by ID or by
/// file name.
fn culprit(d: &CrashDiagnosis) -> Option<Culprit<'_>> {
    use CrashKind as K;
    match d.kind {
        K::MixinFailed
        | K::ModFailedToLoad
        | K::WrongMinecraftVersion
        | K::IncompatibleMods
        | K::MissingDependency
        | K::WrongDependencyVersion
        | K::LoaderTooOld
        | K::JavaTooOld => d.details.get("modId").map(|id| Culprit::Id(id)),
        K::CorruptModFile if d.details.get("place").is_some_and(|p| p == "mods") => {
            d.details.get("file").map(|f| Culprit::File(f))
        }
        K::ModForOtherLoader => d
            .details
            .get("modId")
            .map(|id| Culprit::Id(id))
            .or_else(|| d.details.get("file").map(|f| Culprit::File(f))),
        _ => None,
    }
}

enum Culprit<'a> {
    Id(&'a str),
    File(&'a str),
}

/// A plain jar file name: no folder, no hidden or odd names.
pub(crate) fn plain_jar(name: &str) -> bool {
    (5..=255).contains(&name.len())
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && name.to_ascii_lowercase().ends_with(".jar")
}

/// The jar to turn off: the one in `mods/` the crash names, when exactly one
/// is that mod and no other jar there needs it.
fn mod_to_disable(d: &CrashDiagnosis, mods: &Path) -> Option<String> {
    match culprit(d)? {
        Culprit::File(file) => {
            let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
            jars_in(mods)
                .into_iter()
                .find(|j| j == file && !crate::skins_mod::is_ours(j))
        }
        Culprit::Id(id) => jar_of_mod(mods, id),
    }
}

/// The game folder and the name of its `mods` folder.
fn game_and_name(mods: &Path) -> Option<(&Path, &std::ffi::OsStr)> {
    Some((mods.parent()?, mods.file_name()?))
}

/// The plain jars in `mods/`, sorted, at most [`MAX_FILES`]; none when `mods/` is not
/// the game folder's own (a link or junction a game in the sandbox left).
pub(crate) fn jars_in(mods: &Path) -> Vec<String> {
    let own = game_and_name(mods)
        .is_some_and(|(game, name)| crate::sandbox::plain_way(game, &Path::new(name).join("x")));
    if !own {
        return Vec::new();
    }
    let mut jars: Vec<String> = std::fs::read_dir(mods)
        .map(|dir| {
            dir.take(MAX_FILES)
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|name| plain_jar(name))
                .collect()
        })
        .unwrap_or_default();
    jars.sort();
    jars
}

/// A jar of `mods/` listed by [`jars_in`], opened as it is now: never through a link,
/// never waiting on a pipe a game swapped in, and none larger than `max` bytes.
pub(crate) fn open_jar(mods: &Path, jar: &str, max: u64) -> Option<std::fs::File> {
    let (game, name) = game_and_name(mods)?;
    let file = crate::storage::plain::open(game, &Path::new(name).join(jar))
        .ok()
        .flatten()?;
    (file.metadata().ok()?.len() <= max).then_some(file)
}

/// The jar in `mods/` that is the mod `id` (as its own manifest names it, not a
/// nested one), when exactly one is and no other jar there needs it; never one of
/// the mods nearly all others need ([`KEPT`]). The crash window's known solution
/// turns a mod off by its id through this too. Never our own skins mod: its crash is
/// the launcher's to ease, not a button that takes the player's skins away.
pub fn jar_of_mod(mods: &Path, id: &str) -> Option<String> {
    if id.is_empty() || KEPT.contains(&id.to_ascii_lowercase().as_str()) {
        return None;
    }
    let started = Instant::now();
    let jars = jars_in(mods);
    let mut found: Vec<&String> = Vec::new();
    let mut needed = BTreeSet::new();
    for jar in &jars {
        if started.elapsed() > MAX_LOOK {
            return None;
        }
        let Some(file) = open_jar(mods, jar, MAX_JAR_BYTES) else {
            continue;
        };
        let manifests = mod_meta::read(std::io::BufReader::new(file));
        let own = manifests
            .iter()
            .any(|m| m.mods.iter().any(|p| !p.nested && p.id == id));
        if own {
            found.push(jar);
        } else if manifests.iter().any(|m| m.needs.iter().any(|n| n.id == id)) {
            needed.insert(jar);
        }
    }
    match found.as_slice() {
        [one] if needed.is_empty() && !crate::skins_mod::is_ours(one) => Some((*one).clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn diagnosis(
        kind: CrashKind,
        details: &[(&str, &str)],
        actions: Vec<CrashAction>,
    ) -> CrashDiagnosis {
        CrashDiagnosis {
            kind,
            details: details
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            evidence: Vec::new(),
            suspects: Vec::new(),
            report: None,
            actions,
            notes: Vec::new(),
            signature: String::new(),
            fix: CrashFix::default(),
            ours: false,
            skins_fault: None,
            skins_eased: None,
            changes: None,
            in_world: None,
        }
    }

    fn setup(mods: Option<&Path>) -> Setup<'_> {
        Setup {
            mods,
            heap_mib: 4096,
            heap_limit_mib: Some(12_000),
            java: Some(JavaInUse {
                declared: 17,
                major: 17,
                custom: false,
            }),
            graphics: false,
            compat: None,
            driver_page: false,
            memory_mods: Vec::new(),
        }
    }

    /// A Fabric jar giving `id` and needing `needs`.
    fn jar(dir: &Path, name: &str, id: &str, needs: &[&str]) {
        let depends: serde_json::Map<String, serde_json::Value> = needs
            .iter()
            .map(|n| ((*n).to_owned(), serde_json::Value::from("*")))
            .collect();
        let manifest = serde_json::json!({
            "schemaVersion": 1, "id": id, "version": "1.0.0", "depends": depends,
        });
        let file = std::fs::File::create(dir.join(name)).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(manifest.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn the_mod_the_loader_names_is_turned_off_unless_another_needs_it() {
        let dir = tempfile::tempdir().unwrap();
        jar(dir.path(), "broken-1.0.jar", "broken", &["fabric-api"]);
        jar(dir.path(), "fabric-api-0.92.jar", "fabric-api", &[]);
        jar(dir.path(), "other.jar", "other", &["fabric-api"]);
        let mut d = diagnosis(
            CrashKind::MixinFailed,
            &[("modId", "broken")],
            vec![CrashAction::OpenMods],
        );
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.fix.disable.as_deref(), Some("broken-1.0.jar"));
        assert_eq!(d.actions, [CrashAction::DisableMod, CrashAction::OpenMods]);

        // Another mod needs it: turning it off only moves the crash.
        jar(dir.path(), "addon.jar", "addon", &["broken"]);
        let mut d = diagnosis(CrashKind::MixinFailed, &[("modId", "broken")], vec![]);
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.fix.disable, None);
        assert!(d.actions.is_empty());

        // The API every mod needs is never offered.
        let mut d = diagnosis(CrashKind::MixinFailed, &[("modId", "fabric-api")], vec![]);
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.fix.disable, None);

        // Not in the folder, or no loader: nothing.
        let mut d = diagnosis(CrashKind::ModFailedToLoad, &[("modId", "gone")], vec![]);
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.fix.disable, None);
        let mut d = diagnosis(CrashKind::ModFailedToLoad, &[("modId", "other")], vec![]);
        offer(&mut d, &setup(None));
        assert_eq!(d.fix.disable, None);
    }

    /// A Forge jar giving `id` with these libraries inside.
    fn forge_jar(dir: &Path, name: &str, id: &str, libraries: &[&str]) {
        let options = zip::write::SimpleFileOptions::default();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join(name)).unwrap());
        zip.start_file("META-INF/mods.toml", options).unwrap();
        zip.write_all(
            format!("modLoader=\"javafml\"\n[[mods]]\nmodId=\"{id}\"\nversion=\"1\"\n").as_bytes(),
        )
        .unwrap();
        let jars: Vec<_> = libraries
            .iter()
            .map(|l| serde_json::json!({ "path": format!("META-INF/jarjar/{l}") }))
            .collect();
        zip.start_file("META-INF/jarjar/metadata.json", options)
            .unwrap();
        zip.write_all(serde_json::json!({ "jars": jars }).to_string().as_bytes())
            .unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn the_mod_that_brought_a_library_is_named_and_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let details = [
            ("module", "kotlin.stdlib"),
            ("requiredBy", "kotlin.stdlib.jdk7"),
        ];
        forge_jar(
            dir.path(),
            "lib-mod.jar",
            "libmod",
            &["kotlin-stdlib-jdk7-2.0.0.jar"],
        );
        forge_jar(
            dir.path(),
            "other.jar",
            "other",
            &["kotlin-stdlib-jdk8-2.0.0.jar"],
        );
        let mut d = diagnosis(
            CrashKind::ModFailedToLoad,
            &details,
            vec![CrashAction::OpenMods],
        );
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.details.get("modId").map(String::as_str), Some("libmod"));
        assert_eq!(d.fix.disable.as_deref(), Some("lib-mod.jar"));

        // Two mods carry it: nobody is accused.
        forge_jar(
            dir.path(),
            "third.jar",
            "third",
            &["kotlin-stdlib-jdk7-1.9.0.jar"],
        );
        let mut d = diagnosis(CrashKind::ModFailedToLoad, &details, vec![]);
        offer(&mut d, &setup(Some(dir.path())));
        assert!(!d.details.contains_key("modId"));
        assert_eq!(d.fix.disable, None);
    }

    #[test]
    fn the_mod_whose_native_library_failed_replaces_the_guess() {
        let dir = tempfile::tempdir().unwrap();
        let options = zip::write::SimpleFileOptions::default();
        let write = |file: &str, id: &str, library: &str| {
            let out = std::fs::File::create(dir.path().join(file)).unwrap();
            let mut zip = zip::ZipWriter::new(out);
            zip.start_file("fabric.mod.json", options).unwrap();
            zip.write_all(
                serde_json::json!({ "schemaVersion": 1, "id": id, "version": "1" })
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
            zip.start_file(library, options).unwrap();
            zip.finish().unwrap();
        };
        let details = [
            ("area", "android_native"),
            ("modId", "zstd"),
            ("module", "libzstd-jni_dh-1.6.0-1214623715671477172038.so"),
        ];
        write(
            "dh.jar",
            "distanthorizons",
            "linux/aarch64/libzstd-jni_dh-1.6.0-1.so",
        );
        write("other.jar", "axiom", "linux/aarch64/libzstd-jni-1.6.0-1.so");
        let mut d = diagnosis(CrashKind::ModFailedToLoad, &details, vec![]);
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(
            d.details.get("modId").map(String::as_str),
            Some("distanthorizons")
        );
        assert_eq!(d.fix.disable.as_deref(), Some("dh.jar"));

        // Two mods carry it: the guess stays, and nobody is turned off.
        write(
            "copy.jar",
            "copy",
            "linux/aarch64/libzstd-jni_dh-1.6.0-1.so",
        );
        let mut d = diagnosis(CrashKind::ModFailedToLoad, &details, vec![]);
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.details.get("modId").map(String::as_str), Some("zstd"));
        assert_eq!(d.fix.disable, None);
    }

    #[test]
    fn two_jars_of_one_mod_are_left_to_the_player() {
        let dir = tempfile::tempdir().unwrap();
        jar(dir.path(), "a-1.jar", "same", &[]);
        jar(dir.path(), "a-2.jar", "same", &[]);
        let mut d = diagnosis(CrashKind::ModFailedToLoad, &[("modId", "same")], vec![]);
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.fix.disable, None);
    }

    #[test]
    fn a_broken_jar_is_turned_off_by_its_file_name_only_inside_mods() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("half.jar"), b"PK").unwrap();
        for (file, found) in [
            ("half.jar", Some("half.jar")),
            ("<mods>/half.jar", Some("half.jar")),
            ("../half.jar", Some("half.jar")),
            ("missing.jar", None),
            ("..", None),
        ] {
            let mut d = diagnosis(
                CrashKind::CorruptModFile,
                &[("file", file), ("place", "mods")],
                vec![CrashAction::OpenMods],
            );
            offer(&mut d, &setup(Some(dir.path())));
            assert_eq!(d.fix.disable.as_deref(), found, "{file}");
        }
        let mut d = diagnosis(
            CrashKind::CorruptModFile,
            &[("file", "half.jar"), ("place", "game")],
            vec![CrashAction::Repair],
        );
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.fix.disable, None);
    }

    #[test]
    fn a_fix_from_the_catalog_stays_first() {
        let dir = tempfile::tempdir().unwrap();
        jar(dir.path(), "needs.jar", "needs", &["lib"]);
        let mut d = diagnosis(
            CrashKind::MissingDependency,
            &[("modId", "needs"), ("dependencyId", "lib")],
            vec![CrashAction::UpdateMod, CrashAction::OpenMods],
        );
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(
            d.actions,
            [
                CrashAction::UpdateMod,
                CrashAction::DisableMod,
                CrashAction::OpenMods
            ]
        );
    }

    #[test]
    fn memory_is_raised_only_as_far_as_this_computer_allows() {
        let oom = |suggested: &str| {
            diagnosis(
                CrashKind::OutOfMemory,
                &[("suggested", suggested)],
                vec![CrashAction::MemorySettings],
            )
        };
        let mut d = oom("6144");
        offer(&mut d, &setup(None));
        assert_eq!(d.fix.memory_mib, Some(6144));
        assert_eq!(
            d.actions,
            [CrashAction::RaiseMemory, CrashAction::MemorySettings]
        );

        let mut small = setup(None);
        small.heap_limit_mib = Some(5000);
        let mut d = oom("8192");
        offer(&mut d, &small);
        assert_eq!(d.fix.memory_mib, Some(5000));
        // No room left on this computer.
        small.heap_limit_mib = Some(4200);
        let mut d = oom("8192");
        offer(&mut d, &small);
        assert_eq!(d.fix.memory_mib, None);

        // A frozen game is given more where its installation has too little.
        let frozen = |details: &[(&str, &str)], actions| {
            let mut d = diagnosis(CrashKind::NotResponding, details, actions);
            offer(&mut d, &setup(None));
            d.fix.memory_mib
        };
        let settings = vec![CrashAction::MemorySettings];
        assert_eq!(frozen(&[("suggested", "6144")], settings), Some(6144));
        assert_eq!(frozen(&[("area", "loading")], Vec::new()), None);

        // Memory set by the JVM options is changed there.
        let mut d = diagnosis(
            CrashKind::OutOfMemory,
            &[("suggested", "8192")],
            vec![CrashAction::JavaSettings],
        );
        offer(&mut d, &setup(None));
        assert_eq!(d.fix.memory_mib, None);

        let mut d = diagnosis(
            CrashKind::PackNeedsMemory,
            &[("required", "6000")],
            vec![CrashAction::MemorySettings],
        );
        offer(&mut d, &setup(None));
        assert_eq!(d.fix.memory_mib, Some(6144));
        let pack = |required: &str| {
            diagnosis(
                CrashKind::PackNeedsMemory,
                &[("required", required)],
                vec![CrashAction::MemorySettings],
            )
        };
        // Rounding up past the limit still gives the minimum.
        small.heap_limit_mib = Some(6000);
        let mut d = pack("6000");
        offer(&mut d, &small);
        assert_eq!(d.fix.memory_mib, Some(6000));
        // A device that cannot give the pack's minimum is offered no raise.
        small.heap_limit_mib = Some(3072);
        let mut d = pack("4096");
        offer(&mut d, &small);
        assert_eq!(d.fix.memory_mib, None);
        // Junk numbers give nothing.
        for junk in ["", "x", "-1", "99999999999"] {
            let mut d = oom(junk);
            offer(&mut d, &setup(None));
            assert_eq!(d.fix.memory_mib, None, "{junk}");
        }
    }

    #[test]
    fn a_phone_out_of_heap_is_offered_the_mod_that_saves_memory_once() {
        let oom = |kind, area: &str| {
            diagnosis(kind, &[("area", area)], vec![CrashAction::MemorySettings])
        };
        let heap = || oom(CrashKind::OutOfMemory, "Java heap space");
        let dir = tempfile::tempdir().unwrap();
        jar(dir.path(), "big.jar", "big", &[]);
        let phone = || Setup {
            memory_mods: vec!["ferritecore".to_owned(), "other".to_owned()],
            ..setup(Some(dir.path()))
        };
        let mut d = heap();
        offer(&mut d, &phone());
        assert_eq!(d.fix.memory_mod.as_deref(), Some("ferritecore"));
        assert_eq!(
            d.actions,
            [CrashAction::SaveMemory, CrashAction::MemorySettings]
        );
        // More memory, where the phone has it, comes first.
        let mut d = heap();
        d.details.insert("suggested".to_owned(), "6144".to_owned());
        offer(&mut d, &phone());
        assert_eq!(
            d.actions[..2],
            [CrashAction::RaiseMemory, CrashAction::SaveMemory]
        );
        // Memory outside the heap, and a phone that itself ran out: the mod does not help.
        for mut d in [
            oom(CrashKind::OutOfMemory, "Metaspace"),
            oom(CrashKind::PhoneMemory, "Java heap space"),
        ] {
            offer(&mut d, &phone());
            assert_eq!(d.fix.memory_mod, None);
        }
        // A computer, a game without a loader.
        let mut d = heap();
        offer(&mut d, &setup(Some(dir.path())));
        assert_eq!(d.fix.memory_mod, None);
        let mut d = heap();
        offer(
            &mut d,
            &Setup {
                mods: None,
                ..phone()
            },
        );
        assert_eq!(d.fix.memory_mod, None);
        // One of its kind is there.
        jar(dir.path(), "there.jar", "other", &[]);
        let mut d = heap();
        offer(&mut d, &phone());
        assert!(!d.actions.contains(&CrashAction::SaveMemory));
    }

    #[test]
    fn the_java_a_mod_needs_is_one_the_launcher_has() {
        let old = |required: &str| {
            diagnosis(
                CrashKind::JavaTooOld,
                &[("required", required)],
                vec![CrashAction::JavaSettings],
            )
        };
        for (required, java) in [
            ("21", Some(21)),
            ("21 or later", Some(21)),
            (">=22", Some(25)),
            ("17", None),
            ("16", None),
            ("26", None),
            ("Java 1.8", None),
            ("", None),
        ] {
            let mut d = old(required);
            offer(&mut d, &setup(None));
            assert_eq!(d.fix.java_major, java, "{required}");
        }
        let mut d = old("21");
        offer(&mut d, &setup(None));
        assert_eq!(
            d.actions,
            [CrashAction::InstallJava, CrashAction::JavaSettings]
        );

        // The player's own Java that is too old: the launcher's own again.
        let mut own = setup(None);
        own.java = Some(JavaInUse {
            declared: 17,
            major: 8,
            custom: true,
        });
        let mut d = old("17");
        offer(&mut d, &own);
        assert_eq!(d.fix.java_major, Some(17));

        // Too new: the version's own, when it was not the version's own.
        let new = || diagnosis(CrashKind::JavaTooNew, &[], vec![CrashAction::JavaSettings]);
        let mut d = new();
        offer(&mut d, &setup(None));
        assert_eq!(d.fix.java_major, None);
        let mut chosen = setup(None);
        chosen.java = Some(JavaInUse {
            declared: 8,
            major: 21,
            custom: false,
        });
        let mut d = new();
        offer(&mut d, &chosen);
        assert_eq!(d.fix.java_major, Some(8));
    }

    #[test]
    fn a_graphics_crash_on_26_2_tries_the_other_backend() {
        use crate::graphics::Backend;
        let failed = |kind: CrashKind, backend: &str| {
            diagnosis(
                kind,
                &[("backend", backend)],
                vec![CrashAction::OpenGameFolder],
            )
        };
        let mut both = setup(None);
        both.graphics = true;
        let mut d = failed(CrashKind::OpenglUnsupported, "vulkan");
        offer(&mut d, &both);
        assert_eq!(d.fix.graphics, Some(Backend::Opengl));
        assert_eq!(d.actions[0], CrashAction::SwitchGraphics);
        let mut d = failed(CrashKind::GraphicsDriver, "opengl");
        offer(&mut d, &both);
        assert_eq!(d.fix.graphics, Some(Backend::Vulkan));
        // A phone with Vulkan chosen by hand.
        let mut d = failed(CrashKind::PhoneGraphics, "vulkan");
        offer(&mut d, &both);
        assert_eq!(d.fix.graphics, Some(Backend::Opengl));
        assert_eq!(d.actions[0], CrashAction::SwitchGraphics);
        // Not before 26.2, not for another kind, not for an unknown or junk backend.
        let mut d = failed(CrashKind::GraphicsDriver, "opengl");
        offer(&mut d, &setup(None));
        assert_eq!(d.fix.graphics, None);
        let mut d = failed(CrashKind::NativeCrash, "opengl");
        offer(&mut d, &both);
        assert_eq!(d.fix.graphics, None);
        for junk in ["", "metal", "opengl --demo", &"v".repeat(5000)] {
            let mut d = failed(CrashKind::OpenglUnsupported, junk);
            offer(&mut d, &both);
            assert_eq!(d.fix.graphics, None, "{junk}");
            assert!(!d.actions.contains(&CrashAction::SwitchGraphics));
        }
    }

    #[test]
    fn a_card_without_opengl_gets_the_compatibility_mode_first() {
        use crate::compat::{Driver, Record};
        let failed = |kind: CrashKind| {
            diagnosis(
                kind,
                &[("backend", "vulkan")],
                vec![CrashAction::OpenGameFolder],
            )
        };
        let mut here = setup(None);
        here.graphics = true;
        here.compat = Some(Record::default());
        let mut d = failed(CrashKind::OpenglUnsupported);
        offer(&mut d, &here);
        assert_eq!(d.actions[0], CrashAction::CompatMode);
        assert_eq!(d.actions[1], CrashAction::SwitchGraphics);
        assert_eq!(d.fix.compat, Some(Driver::Fast));
        // Turned on and started again by the launcher...
        assert!(d.fix.compat_retry);
        // ...unless the player turned the mode off themselves: then only the button.
        here.compat = Some(Record::turned_off());
        let mut d = failed(CrashKind::OpenglUnsupported);
        offer(&mut d, &here);
        assert_eq!(d.fix.compat, Some(Driver::Fast));
        assert!(!d.fix.compat_retry);
        here.compat = Some(Record::default());
        // A crash inside the driver with the mode off: a newer driver first, the mode as
        // a button after it, never started by the launcher.
        here.driver_page = true;
        let mut d = failed(CrashKind::GraphicsDriver);
        offer(&mut d, &here);
        assert_eq!(d.actions[0], CrashAction::UpdateDriver);
        assert_eq!(d.actions[1], CrashAction::CompatMode);
        assert_eq!(d.fix.compat, Some(Driver::Fast));
        assert!(!d.fix.compat_retry);
        // Where the driver comes with the system: no driver button.
        here.driver_page = false;
        let mut d = failed(CrashKind::GraphicsDriver);
        offer(&mut d, &here);
        assert!(!d.actions.contains(&CrashAction::UpdateDriver));
        let mut d = failed(CrashKind::OpenglUnsupported);
        offer(&mut d, &setup(None));
        assert!(!d.actions.contains(&CrashAction::UpdateDriver));
        // Direct3D 12 failed: LLVMpipe, started again by the launcher.
        here.compat = Some(Record::turned_on());
        for kind in [CrashKind::OpenglUnsupported, CrashKind::GraphicsDriver] {
            let mut d = failed(kind);
            offer(&mut d, &here);
            assert_eq!(d.fix.compat, Some(Driver::Software));
            assert!(d.fix.compat_retry);
        }
        // Nothing after LLVMpipe, nothing for another crash, nothing where not offered.
        here.compat = Some(Record {
            driver: Driver::Software,
            ..Record::turned_on()
        });
        let mut d = failed(CrashKind::OpenglUnsupported);
        offer(&mut d, &here);
        assert_eq!(d.fix.compat, None);
        assert!(!d.actions.contains(&CrashAction::CompatMode));
        here.compat = Some(Record::default());
        let mut d = failed(CrashKind::NativeCrash);
        offer(&mut d, &here);
        assert_eq!(d.fix.compat, None);
        let mut d = failed(CrashKind::OpenglUnsupported);
        offer(&mut d, &setup(None));
        assert_eq!(d.fix.compat, None);
    }

    /// What a game in the sandbox left in its folder never steers the crash help
    /// a linked `mods/` lists nothing, and a jar swapped for a pipe is passed
    /// over at once.
    #[cfg(unix)]
    #[test]
    fn a_linked_mods_folder_and_a_pipe_for_a_jar_are_never_read() {
        let game = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        jar(outside.path(), "away.jar", "away", &[]);
        let mods = game.path().join("mods");
        std::os::unix::fs::symlink(outside.path(), &mods).unwrap();
        assert!(jars_in(&mods).is_empty());
        assert_eq!(jar_of_mod(&mods, "away"), None);
        std::fs::remove_file(&mods).unwrap();
        std::fs::create_dir(&mods).unwrap();
        jar(&mods, "own.jar", "own", &[]);
        assert_eq!(jar_of_mod(&mods, "own").as_deref(), Some("own.jar"));
        crate::test_script::fifo(mods.join("pipe.jar"));
        let (sent, got) = std::sync::mpsc::channel();
        let path = mods.clone();
        std::thread::spawn(move || sent.send(open_jar(&path, "pipe.jar", MAX_JAR_BYTES)));
        let opened = got
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a pipe is never waited on");
        assert!(opened.is_none());
    }
}
