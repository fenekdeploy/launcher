//! Launch preparation for older versions: native jars extracted into
//! the run's natives directory, asset files laid out by name for the legacy
//! asset schemes, and the launcher's tweakers for games before 1.6. Modern
//! versions need none of them.

use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::descriptor::validate_relative_path;
use crate::install::plan::{AssetLayout, GamePlan, NativeJar};
use crate::storage::paths::{DataRoot, Sha1};

/// Bound for everything extracted from native jars of one launch.
pub const MAX_NATIVE_BYTES: u64 = 256 * 1024 * 1024;

fn storage(e: &io::Error) -> LauncherError {
    LauncherError::from_io(e, "Preparing the game files")
}

fn unsafe_jar() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsafeArchive,
        "A native library archive has an unsafe entry in it. Repair the installation.",
    )
}

/// Extracts every native jar into `dest`, skipping excluded prefixes and
/// directories. Entry names must stay inside `dest`.
pub fn extract_natives(root: &DataRoot, natives: &[NativeJar], dest: &Path) -> LauncherResult<()> {
    let mut total = 0u64;
    for jar in natives {
        let mut path = root.path().to_path_buf();
        path.extend(jar.path.split('/'));
        let file = fs::File::open(&path).map_err(|e| storage(&e))?;
        let mut archive =
            zip::ZipArchive::new(io::BufReader::new(file)).map_err(|_| unsafe_jar())?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|_| unsafe_jar())?;
            let name = entry.name().map_err(|_| unsafe_jar())?.into_owned();
            if entry.is_dir() || jar.exclude.iter().any(|prefix| name.starts_with(prefix)) {
                continue;
            }
            validate_relative_path(&name).map_err(|_| unsafe_jar())?;
            total = total.saturating_add(entry.size());
            if total > MAX_NATIVE_BYTES {
                return Err(unsafe_jar());
            }
            let mut target = dest.to_path_buf();
            target.extend(name.split('/'));
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| storage(&e))?;
            }
            let mut out = fs::File::create(&target).map_err(|e| storage(&e))?;
            io::copy(&mut (&mut entry).take(MAX_NATIVE_BYTES), &mut out)
                .map_err(|e| storage(&e))?;
        }
    }
    Ok(())
}

/// The directory `${game_assets}` names: the assets root for modern versions,
/// otherwise the by-name layout, created from the verified objects.
pub fn prepare_assets(
    root: &DataRoot,
    plan: &GamePlan,
    game_dir: &Path,
) -> LauncherResult<PathBuf> {
    let dir = match plan.asset_layout {
        AssetLayout::Modern => return Ok(root.assets_root()),
        AssetLayout::Virtual => root
            .assets_root()
            .join("virtual")
            .join(plan.asset_index.id.as_str()),
        AssetLayout::Resources => game_dir.join("resources"),
    };
    let bytes = fs::read(root.asset_index_source(&plan.asset_index.artifact.sha1))
        .map_err(|e| storage(&e))?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| repair())?;
    let objects = value
        .get("objects")
        .and_then(Value::as_object)
        .ok_or_else(repair)?;
    for (name, object) in objects {
        validate_relative_path(name).map_err(|_| repair())?;
        let hash = object
            .get("hash")
            .and_then(Value::as_str)
            .and_then(|h| Sha1::parse(h).ok())
            .ok_or_else(repair)?;
        let size = object
            .get("size")
            .and_then(Value::as_u64)
            .ok_or_else(repair)?;
        let mut target = dir.clone();
        target.extend(name.split('/'));
        if plan.asset_layout == AssetLayout::Resources {
            // `resources/` is in the game's folder, where the game may write: a link (or
            // a file) the game put in place of a folder on the way is removed, never
            // followed, as for `lib/`.
            clear_way(game_dir, &Path::new("resources").join(name)).map_err(|e| storage(&e))?;
        }
        if fs::symlink_metadata(&target).is_ok_and(|m| m.is_file() && m.len() == size) {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| storage(&e))?;
        }
        let _ = fs::remove_file(&target);
        let source = root.asset_object(&hash);
        // A hard link costs no space; copy where links are unavailable, or where the
        // sandbox cannot keep the game from writing one (`sandbox::LINKS_SHARED`).
        if !crate::sandbox::LINKS_SHARED || fs::hard_link(&source, &target).is_err() {
            fs::copy(&source, &target).map_err(|e| storage(&e))?;
        }
    }
    Ok(dir)
}

/// Removes whatever is not a real folder on the way from `base` to the folder that holds
/// `relative` (a link, a Windows junction or a file), so the folders created after it are
/// real ones inside `base`.
fn clear_way(base: &Path, relative: &Path) -> std::io::Result<()> {
    let mut at = base.to_path_buf();
    let parts: Vec<_> = relative.components().collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                fs::remove_file(&at).or_else(|_| fs::remove_dir(&at))?;
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Launchwrapper 1.5, which starts every Mojang release before 1.6.
const LAUNCHWRAPPER_1_5: &str = "net.minecraft:launchwrapper:1.5";

/// The launcher's tweaker for launchwrapper 1.5 (`java/legacy-tweaker`): Mojang's
/// own tweaker sets the game folder only at the end of `Minecraft.main`, after the
/// game thread has started, and that thread may take the system user's default
/// `.minecraft` folder for its options, saves and statistics first. This one sets
/// the folder before `main` runs.
pub const LEGACY_TWEAKER_CLASS: &str = "to.fenek.legacy.LegacyTweaker";
/// Mojang's tweaker for the oldest games, Classic to Alpha 1.0 (launchwrapper 1.5
/// and 1.6).
pub const ALPHA_VANILLA_TWEAKER: &str = "net.minecraft.launchwrapper.AlphaVanillaTweaker";
/// The launcher's tweaker in its place (`java/legacy-tweaker`): launchwrapper ends
/// these games with code 1 and without a word when the player closes their window,
/// the code a failed start ends with too; this one prints
/// [`super::crash::CLOSED_BY_PLAYER`] first.
pub const ALPHA_TWEAKER_CLASS: &str = "to.fenek.legacy.AlphaTweaker";
/// Forge's tweaker for 1.7.x (`cpw.mods.fml`; from 1.8 Forge's packages are
/// `net.minecraftforge.fml`).
pub const FORGE_1_7_TWEAKER: &str = "cpw.mods.fml.common.launcher.FMLTweaker";
/// The launcher's tweaker named after it (`java/legacy-tweaker`): Forge 1.7 sorts
/// launchwrapper's tweakers while launchwrapper walks them, which Java 8 stops with a
/// `ConcurrentModificationException` in Forge's first 1.7.2 and 1.7.10 builds; this
/// one sorts them first, the way Java 7 did. Later builds are left as they are.
pub const FORGE_SORT_TWEAKER_CLASS: &str = "to.fenek.legacy.FmlSortTweaker";
const LEGACY_TWEAKER_JAR: &[u8] = include_bytes!("../../../java/legacy-tweaker/legacy-tweaker.jar");
/// What the tweaker and the launcher expect of each other (`data/launcher-jars.json`): a
/// signed jar from the update server is used only with this number.
pub const LEGACY_TWEAKER_INTERFACE: u64 = 2;
/// The classes the launcher names, which a signed jar must hold.
const LEGACY_TWEAKER_CLASSES: &[&str] = &[
    "to/fenek/legacy/LegacyTweaker.class",
    "to/fenek/legacy/AlphaTweaker.class",
    "to/fenek/legacy/FmlSortTweaker.class",
];

/// The tweaker in use: the signed one from the update server while it holds and fits
/// this launcher, else the one built in.
fn legacy_tweaker_bytes() -> std::borrow::Cow<'static, [u8]> {
    crate::signed_data::launcher_jars::jar(
        "legacy-tweaker",
        LEGACY_TWEAKER_INTERFACE,
        LEGACY_TWEAKER_CLASSES,
    )
    .map_or(
        std::borrow::Cow::Borrowed(LEGACY_TWEAKER_JAR),
        std::borrow::Cow::Owned,
    )
}

/// What the launcher's tweaker does for a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyTweaker {
    /// Launchwrapper 1.5 with Mojang's default tweaker: [`LEGACY_TWEAKER_CLASS`] is
    /// named with `--tweakClass`.
    GameFolder,
    /// Mojang's [`ALPHA_VANILLA_TWEAKER`]: [`ALPHA_TWEAKER_CLASS`] takes its place.
    WindowClose,
    /// Forge 1.7's [`FORGE_1_7_TWEAKER`]: [`FORGE_SORT_TWEAKER_CLASS`] is named after
    /// it.
    ForgeSort,
}

/// The launcher's tweaker a game started by launchwrapper takes, if any: a vanilla
/// game, or Forge 1.7. A vanilla descriptor that names a tweaker of its own keeps
/// it.
pub fn legacy_tweaker(plan: &GamePlan) -> Option<LegacyTweaker> {
    if plan.main_class != super::service::LAUNCHWRAPPER_MAIN_CLASS {
        return None;
    }
    let named: Vec<&str> = plan
        .game_arguments
        .windows(2)
        .filter(|pair| pair[0] == "--tweakClass")
        .map(|pair| pair[1].as_str())
        .collect();
    // A jar mod (Forge before 1.6) starts as the vanilla game does.
    if let Some(loader) = plan.loader.as_ref().filter(|_| plan.jar_mods.is_none()) {
        // LaunchWrapper before 1.8 (Forge 1.6.1 and 1.6.2) takes one tweaker only,
        // and those builds have no sorting tweaker to fix.
        let several_tweakers = plan.libraries.iter().any(|l| {
            l.provenance
                .as_deref()
                .and_then(|name| name.strip_prefix("net.minecraft:launchwrapper:"))
                .and_then(|version| version.split_once('.'))
                .and_then(|(major, minor)| {
                    Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?))
                })
                .is_some_and(|version| version >= (1, 8))
        });
        return (loader.kind == crate::loader::LoaderKind::Forge
            && named == [FORGE_1_7_TWEAKER]
            && several_tweakers)
            .then_some(LegacyTweaker::ForgeSort);
    }
    match named.as_slice() {
        [] if plan
            .libraries
            .iter()
            .any(|l| l.provenance.as_deref() == Some(LAUNCHWRAPPER_1_5)) =>
        {
            Some(LegacyTweaker::GameFolder)
        }
        [ALPHA_VANILLA_TWEAKER] => Some(LegacyTweaker::WindowClose),
        _ => None,
    }
}

/// Writes the tweaker jar into the shared files, named by its content so a game
/// still running with an older one keeps it, and returns its path.
pub fn legacy_tweaker_jar(root: &DataRoot) -> LauncherResult<PathBuf> {
    let jar = legacy_tweaker_bytes();
    let digest = hex::encode(Sha256::digest(&*jar));
    let path = root.legacy_tweaker(&digest[..16]);
    if fs::read(&path).is_ok_and(|bytes| bytes == *jar) {
        return Ok(path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| storage(&e))?;
    }
    crate::storage::atomic::write(&path, &jar).map_err(|e| storage(&e))?;
    Ok(path)
}

/// Copies the files a loader checks in the game folder (FML's `lib/` before 1.6)
///there from the verified downloads, unless the same bytes are there.
pub fn place_game_files(
    root: &DataRoot,
    files: &[crate::install::plan::GameFilePlan],
    game_dir: &Path,
    placed: &Path,
) -> LauncherResult<()> {
    let mut before = read_placed(placed);
    // What the installation no longer asks for goes first: another release's copy of a
    // mod would stand beside the new one, or be taken for the player's own.
    let (kept, unused): (Vec<Placed>, Vec<Placed>) = before.into_iter().partition(|p| {
        files
            .iter()
            .any(|f| f.name.strip_prefix("mods/") == Some(&p.name))
    });
    remove_placed(game_dir, &unused.iter().collect::<Vec<_>>())?;
    before = kept;
    let mut record = Vec::new();
    for file in files {
        crate::loader::manifest::validate_game_file(&file.name).map_err(|_| repair_files())?;
        if let Some(name) = file.name.strip_prefix("mods/") {
            let ours = before
                .iter()
                .any(|p| p.name == name && p.sha1 == file.sha1.as_str());
            let in_place = match crate::loader::lwjgl3ify::family_of(name) {
                Some(family) => companion_in_place(game_dir, name, family, file, ours)?,
                None => mod_jar_in_place(game_dir, name, file)?,
            };
            match in_place {
                InPlace::Yes => {}
                InPlace::No => {
                    // Recorded before it is written: a start cut short here must not
                    // leave a jar nobody knows to be the launcher's.
                    let mut known: Vec<Placed> = before.clone();
                    known.extend(record.iter().cloned());
                    known.push(Placed {
                        name: name.to_owned(),
                        sha1: file.sha1.as_str().to_owned(),
                    });
                    known.dedup();
                    write_placed(placed, &known)?;
                    write_game_file(root, file, &game_dir.join("mods").join(name))?;
                }
                InPlace::Theirs => continue,
            }
            // Recorded when the launcher wrote it, or still the copy it wrote.
            if in_place == InPlace::No || ours {
                record.push(Placed {
                    name: name.to_owned(),
                    sha1: file.sha1.as_str().to_owned(),
                });
            }
            continue;
        }
        // A link in place of a folder on the way (`lib/`, the folder GTNH Lib's
        // dependency loader reads, LabyMod's) is replaced by a real folder,
        // never followed.
        clear_way(game_dir, Path::new(&file.name)).map_err(|e| storage(&e))?;
        let mut target = game_dir.to_path_buf();
        target.extend(file.name.split('/'));
        let wanted = |bytes: &[u8]| {
            bytes.len() as u64 == file.size
                && hex::encode(sha1::Sha1::digest(bytes)) == file.sha1.as_str()
        };
        let library = file
            .name
            .strip_prefix(crate::loader::lwjgl3ify::LIBRARY_FOLDER)
            .and_then(|rest| rest.strip_prefix('/'))
            .and_then(|name| {
                crate::loader::lwjgl3ify::loader_libraries()
                    .into_iter()
                    .find(|l| l.file == name)
            });
        let in_place = match fs::symlink_metadata(&target) {
            Ok(m) if m.is_file() && m.len() == file.size => {
                fs::read(&target).is_ok_and(|bytes| wanted(&bytes))
            }
            Ok(m) if m.is_dir() => return Err(repair_files()),
            _ => false,
        };
        if !in_place {
            write_game_file(root, file, &target)?;
        }
        if let Some(library) = library {
            dependency_loader_sums(&target, &library.sha256)?;
        }
    }
    // GTNH Lib's dependency loader finds its libraries above and downloads nothing,
    // nor adds trust roots of its own.
    if files.iter().any(|f| {
        f.name
            .starts_with(&format!("{}/", crate::loader::lwjgl3ify::LIBRARY_FOLDER))
    }) {
        dependency_loader_off(game_dir)?;
    }
    // What the launcher put there before and the installation no longer uses goes,
    // as long as it is still the launcher's own bytes.
    let gone: Vec<&Placed> = before
        .iter()
        .filter(|p| !record.iter().any(|r| r.name == p.name))
        .collect();
    remove_placed(game_dir, &gone)?;
    write_placed(placed, &record)
}

/// The largest file read to compare it with a download.
const MAX_COMPARED: u64 = 64 * 1024 * 1024;

/// Whether `path` is a plain file (not a link) of that size, or of a bounded one
/// when none is given, with that SHA-1 (lowercase); its length is looked at before
/// anything is read.
fn same_file(path: &Path, size: Option<u64>, sha1: &str) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    meta.is_file()
        && size.map_or(meta.len() <= MAX_COMPARED, |size| meta.len() == size)
        && fs::read(path).is_ok_and(|bytes| {
            size.is_none_or(|size| bytes.len() as u64 == size)
                && hex::encode(sha1::Sha1::digest(&bytes)) == sha1
        })
}

/// Bound for the entries of the record of placed mods.
const MAX_PLACED: usize = 64;

/// A mod the launcher put into `mods/` itself: its exact name and SHA-1.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Placed {
    name: String,
    sha1: String,
}

/// The record of placed mods; a missing, linked, oversized or junk one is empty, and
/// an entry in another shape is left out.
fn read_placed(path: &Path) -> Vec<Placed> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return Vec::new();
    }
    let Ok(list) = fs::read(path).map(|b| serde_json::from_slice::<Vec<Value>>(&b)) else {
        return Vec::new();
    };
    list.unwrap_or_default()
        .into_iter()
        .take(MAX_PLACED)
        .filter_map(|v| serde_json::from_value::<Placed>(v).ok())
        .filter(|p| {
            p.name.len() <= 128
                && p.name.ends_with(".jar")
                && p.name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
                && !p.name.starts_with('.')
                && p.sha1.len() == 40
                && p.sha1
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .collect()
}

/// The names of the mods the launcher itself put into an installation's `mods/`.
pub fn placed_names(root: &DataRoot, id: crate::storage::paths::InstanceId) -> Vec<String> {
    read_placed(&root.placed_mods(id))
        .into_iter()
        .map(|p| p.name)
        .collect()
}

fn write_placed(path: &Path, record: &[Placed]) -> LauncherResult<()> {
    if record.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(storage(&e)),
            _ => Ok(()),
        };
    }
    let bytes = serde_json::to_vec_pretty(record).map_err(|_| {
        LauncherError::internal("Couldn’t save the list of mods the launcher added.")
    })?;
    let _ = fs::remove_file(path);
    crate::storage::atomic::write(path, &bytes).map_err(|e| storage(&e))
}

/// Removes the placed mods named, each only by its exact name, as a plain file, and
/// with the bytes the launcher wrote; a linked mods folder is left alone.
fn remove_placed(game_dir: &Path, gone: &[&Placed]) -> LauncherResult<()> {
    if gone.is_empty() {
        return Ok(());
    }
    let mods = game_dir.join("mods");
    if !fs::symlink_metadata(&mods).is_ok_and(|m| m.is_dir()) {
        return Ok(());
    }
    for entry in fs::read_dir(&mods)
        .map_err(|e| storage(&e))?
        .take(MAX_MOD_ENTRIES)
    {
        let entry = entry.map_err(|e| storage(&e))?;
        let Some(file) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // A file replaced half-way has two entries: the old bytes and the new.
        if gone
            .iter()
            .any(|p| p.name == file && same_file(&entry.path(), None, &p.sha1))
        {
            fs::remove_file(entry.path()).map_err(|e| storage(&e))?;
        }
    }
    Ok(())
}

/// Whether a file for `mods/` is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InPlace {
    /// The launcher's own name with the download's bytes.
    Yes,
    /// To be written.
    No,
    /// The installation's own copy of the mod, named otherwise.
    Theirs,
}

/// Whether a mod lwjgl3ify needs (UniMixins, GTNH Lib) is in the game's `mods/`:
/// the launcher's pinned copy, or the installation's own copy of the same mod (a GT
/// New Horizons pack brings both, under other names). With one of its own there,
/// the launcher's copy, when it wrote it (`ours`), goes, so that the mod is never
/// loaded twice.
fn companion_in_place(
    game_dir: &Path,
    name: &str,
    family: &str,
    plan: &crate::install::plan::GameFilePlan,
    ours: bool,
) -> LauncherResult<InPlace> {
    let Some(mods) = mods_folder(game_dir)? else {
        return Ok(InPlace::No);
    };
    let mut own = None;
    let mut theirs = false;
    for entry in fs::read_dir(&mods)
        .map_err(|e| storage(&e))?
        .take(MAX_MOD_ENTRIES)
    {
        let entry = entry.map_err(|e| storage(&e))?;
        let Some(file) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if crate::loader::lwjgl3ify::family_of(&file) != Some(family) {
            continue;
        }
        if file == name {
            let intact = same_file(&entry.path(), Some(plan.size), plan.sha1.as_str());
            own = Some((entry.path(), intact));
        } else {
            theirs = true;
        }
    }
    match own {
        // The installation has its own: the launcher's copy goes.
        Some((path, intact)) if theirs => {
            if ours && intact {
                fs::remove_file(&path).map_err(|e| storage(&e))?;
            }
            Ok(InPlace::Theirs)
        }
        None if theirs => Ok(InPlace::Theirs),
        Some((_, true)) => Ok(InPlace::Yes),
        // Changed or broken under the launcher's own name: written anew.
        Some((path, false)) => {
            if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
                return Err(repair_files());
            }
            Ok(InPlace::No)
        }
        None => Ok(InPlace::No),
    }
}

/// The game's `mods/`, when there is one; a link or a file in its place refuses the
/// start, since the player's mods folder is never changed through a link.
fn mods_folder(game_dir: &Path) -> LauncherResult<Option<PathBuf>> {
    let mods = game_dir.join("mods");
    match fs::symlink_metadata(&mods) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(storage(&e)),
        Ok(m) if !m.is_dir() => Err(LauncherError::new(
            ErrorCode::InvalidInput,
            "The installation's mods folder is a link or a file. lwjgl3ify's jar goes into the installation's own mods folder, so make it a regular folder.",
        )),
        Ok(_) => Ok(Some(mods)),
    }
}

/// The sums FalsePatternLib's dependency loader checks a library in its folder
/// with: `<jar>.sha256` with the pinned SHA-256, and no `<jar>.sha512`, which it
/// would read first. Each is a plain file written anew, never through a link.
fn dependency_loader_sums(jar: &Path, sha256: &str) -> LauncherResult<()> {
    let Some(name) = jar.file_name().and_then(|n| n.to_str()) else {
        return Err(repair_files());
    };
    let folder = jar.parent().ok_or_else(repair_files)?;
    let first = folder.join(format!("{name}.sha512"));
    match fs::symlink_metadata(&first) {
        Ok(m) if m.is_dir() => return Err(repair_files()),
        Ok(_) => fs::remove_file(&first).map_err(|e| storage(&e))?,
        Err(_) => {}
    }
    let sum = folder.join(format!("{name}.sha256"));
    match fs::symlink_metadata(&sum) {
        Ok(m) if m.is_file() && m.len() == 64 => {
            if fs::read(&sum).is_ok_and(|bytes| bytes == sha256.as_bytes()) {
                return Ok(());
            }
        }
        Ok(m) if m.is_dir() => return Err(repair_files()),
        _ => {}
    }
    let _ = fs::remove_file(&sum);
    crate::storage::atomic::write(&sum, sha256.as_bytes()).map_err(|e| storage(&e))
}

/// Writes the dependency loader's settings (`config/falsepatternlib-early.json`)
/// with its downloads and its own trust roots off. The installation's config folder
/// is never written through a link: one in its place refuses the start.
fn dependency_loader_off(game_dir: &Path) -> LauncherResult<()> {
    let config = game_dir.join("config");
    match fs::symlink_metadata(&config) {
        Ok(m) if !m.is_dir() => {
            return Err(LauncherError::new(
                ErrorCode::InvalidInput,
                "The installation's config folder is a link or a file. lwjgl3ify's settings go into the installation's own config folder, so make it a regular folder.",
            ));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(&config).map_err(|e| storage(&e))?;
        }
        Err(e) => return Err(storage(&e)),
    }
    let mut path = game_dir.to_path_buf();
    path.extend(crate::loader::lwjgl3ify::LOADER_SETTINGS.split('/'));
    let text = crate::loader::lwjgl3ify::LOADER_SETTINGS_TEXT.as_bytes();
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() == text.len() as u64 => {
            if fs::read(&path).is_ok_and(|bytes| bytes == text) {
                return Ok(());
            }
        }
        Ok(m) if m.is_dir() => return Err(repair_files()),
        _ => {}
    }
    let _ = fs::remove_file(&path);
    crate::storage::atomic::write(&path, text).map_err(|e| storage(&e))
}

/// Copies one verified download to `target`.
fn write_game_file(
    root: &DataRoot,
    file: &crate::install::plan::GameFilePlan,
    target: &Path,
) -> LauncherResult<()> {
    let source = crate::download::resolve_managed_path(root, &file.path)?;
    let bytes = fs::read(&source).map_err(|e| storage(&e))?;
    if bytes.len() as u64 != file.size
        || hex::encode(sha1::Sha1::digest(&bytes)) != file.sha1.as_str()
    {
        return Err(repair_files());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| storage(&e))?;
    }
    // A link in its place is replaced, never written through.
    let _ = fs::remove_file(target);
    crate::storage::atomic::write(target, &bytes).map_err(|e| storage(&e))
}

/// Bound for the entries of `mods/` looked through.
const MAX_MOD_ENTRIES: usize = 20_000;

/// Whether lwjgl3ify's jar `name` (`lwjgl3ify-3.1.0.jar`) is already in the
/// game's `mods/`, the player's own copy of the release included
/// (`lwjgl3ify-3.1.0-…jar` from its GitHub page). The player's mods folder is never
/// changed through a link, and another lwjgl3ify release there would load next to
/// the installation's one, so either refuses the start.
fn mod_jar_in_place(
    game_dir: &Path,
    name: &str,
    plan: &crate::install::plan::GameFilePlan,
) -> LauncherResult<InPlace> {
    let Some(mods) = mods_folder(game_dir)? else {
        return Ok(InPlace::No);
    };
    let stem = name.trim_end_matches(".jar").to_ascii_lowercase();
    // The launcher's own copy, by its exact name (in any case, as Windows and macOS
    // read it): kept only with the download's bytes, a changed or broken one is
    // written anew.
    let mut own: Option<bool> = None;
    // Copies under that name that are not the download's bytes. On a case-sensitive
    // disk one named in other letters (`LWJGL3IFY-3.1.0.jar`) stays next to the one
    // written anew, and Forge would load both: each is removed by its own path.
    let mut broken = Vec::new();
    // The player's own copy of the release, named otherwise.
    let mut players = false;
    for entry in fs::read_dir(&mods)
        .map_err(|e| storage(&e))?
        .take(MAX_MOD_ENTRIES)
    {
        let entry = entry.map_err(|e| storage(&e))?;
        let Some(file) = entry.file_name().to_str().map(str::to_ascii_lowercase) else {
            continue;
        };
        if !file.starts_with("lwjgl3ify") || !file.ends_with(".jar") {
            continue;
        }
        let regular = entry.file_type().is_ok_and(|t| t.is_file());
        if file == format!("{stem}.jar") && regular {
            // `plan.sha1` is stored in lowercase, as `hex::encode` writes it.
            let intact = same_file(&entry.path(), Some(plan.size), plan.sha1.as_str());
            if !intact {
                broken.push(entry.path());
            }
            own = Some(own.unwrap_or(false) || intact);
            continue;
        }
        if file.starts_with(&format!("{stem}-")) && regular {
            players = true;
            continue;
        }
        let version = stem.trim_start_matches("lwjgl3ify-").to_owned();
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "The mods folder has a different lwjgl3ify build, not this installation’s {version}. Remove it from the mods folder, or choose the same lwjgl3ify version in this installation’s settings.",
            crate::error::params([("version", version.into())]),
        ));
    }
    for path in broken {
        fs::remove_file(&path).map_err(|e| storage(&e))?;
    }
    Ok(match own {
        Some(true) => InPlace::Yes,
        _ if players => InPlace::Theirs,
        _ => InPlace::No,
    })
}

fn repair_files() -> LauncherError {
    LauncherError::new(
        ErrorCode::RepairRequired,
        "A check found damaged game files. Repair the installation.",
    )
}

fn repair() -> LauncherError {
    LauncherError::new(
        ErrorCode::RepairRequired,
        "A verified asset index is damaged. Repair the installation.",
    )
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    /// Old games' `resources/` is in the game's folder: a link the game put on the way is
    /// removed, so the asset files land in real folders and nothing outside changes.
    #[cfg(unix)]
    #[test]
    fn a_link_on_the_way_to_resources_is_removed_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        let elsewhere = dir.path().join("elsewhere");
        fs::create_dir_all(game.join("resources")).unwrap();
        fs::create_dir_all(elsewhere.join("random")).unwrap();
        fs::write(elsewhere.join("random/click.ogg"), b"theirs").unwrap();
        // Deeper down: resources/sound3 is a link.
        std::os::unix::fs::symlink(&elsewhere, game.join("resources/sound3")).unwrap();
        let name = Path::new("resources/sound3/random/click.ogg");
        clear_way(&game, name).unwrap();
        assert!(!game.join("resources/sound3").exists());
        assert_eq!(
            fs::read(elsewhere.join("random/click.ogg")).unwrap(),
            b"theirs"
        );
        // The whole of resources/ as a link.
        fs::remove_dir_all(game.join("resources")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, game.join("resources")).unwrap();
        clear_way(&game, Path::new("resources/random/click.ogg")).unwrap();
        assert!(fs::symlink_metadata(game.join("resources")).is_err());
        assert!(elsewhere.join("random/click.ogg").exists());
        // Real folders stay.
        fs::create_dir_all(game.join("resources/newmusic")).unwrap();
        clear_way(&game, Path::new("resources/newmusic/hal1.ogg")).unwrap();
        assert!(game.join("resources/newmusic").is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn fml_libraries_are_copied_into_lib_and_a_linked_lib_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("root")).unwrap();
        let body = b"pinned library".to_vec();
        let sha1 = Sha1::parse(&hex::encode(sha1::Sha1::digest(&body))).unwrap();
        let path = format!("shared/game-files/{sha1}/argo-2.25.jar");
        let source = root.path().join(&path);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, &body).unwrap();
        let files = [crate::install::plan::GameFilePlan {
            name: "lib/argo-2.25.jar".into(),
            path,
            sha1,
            size: body.len() as u64,
        }];
        let game = dir.path().join("game");
        let record = dir.path().join("placed-mods.json");
        let elsewhere = dir.path().join("elsewhere");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, game.join("lib")).unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert!(
            !fs::symlink_metadata(game.join("lib"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(game.join("lib/argo-2.25.jar")).unwrap(), body);
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
        // Other bytes in its place are replaced; a damaged download is refused.
        fs::write(game.join("lib/argo-2.25.jar"), b"other").unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(fs::read(game.join("lib/argo-2.25.jar")).unwrap(), body);
        fs::write(&source, b"damaged!!!!!!").unwrap();
        fs::remove_file(game.join("lib/argo-2.25.jar")).unwrap();
        assert_eq!(
            place_game_files(&root, &files, &game, &record)
                .unwrap_err()
                .code,
            ErrorCode::RepairRequired
        );
    }

    #[cfg(unix)]
    #[test]
    fn labymods_files_never_go_through_a_folder_the_game_linked() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("root")).unwrap();
        let body = b"pinned addon".to_vec();
        let sha1 = Sha1::parse(&hex::encode(sha1::Sha1::digest(&body))).unwrap();
        let path = format!("shared/game-files/{sha1}/keystrokes.jar");
        let source = root.path().join(&path);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, &body).unwrap();
        let files = [crate::install::plan::GameFilePlan {
            name: "labymod-neo/addons/bundled/keystrokes.jar".into(),
            path,
            sha1,
            size: body.len() as u64,
        }];
        let game = dir.path().join("game");
        let record = dir.path().join("placed-mods.json");
        let outside = dir.path().join("outside");
        fs::create_dir_all(game.join("labymod-neo")).unwrap();
        fs::create_dir_all(outside.join("bundled")).unwrap();
        fs::write(outside.join("bundled/keystrokes.jar"), b"theirs").unwrap();
        // A link deeper on the way, then in place of the top folder.
        std::os::unix::fs::symlink(&outside, game.join("labymod-neo/addons")).unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(
            fs::read(outside.join("bundled/keystrokes.jar")).unwrap(),
            b"theirs"
        );
        assert!(game.join("labymod-neo/addons").is_dir());
        assert!(!game.join("labymod-neo/addons").is_symlink());
        fs::remove_dir_all(game.join("labymod-neo")).unwrap();
        std::os::unix::fs::symlink(&outside, game.join("labymod-neo")).unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(
            fs::read(outside.join("bundled/keystrokes.jar")).unwrap(),
            b"theirs"
        );
        assert!(!game.join("labymod-neo").is_symlink());
        assert_eq!(
            fs::read(game.join("labymod-neo/addons/bundled/keystrokes.jar")).unwrap(),
            body
        );
    }

    #[cfg(unix)]
    #[test]
    fn lwjgl3ifys_jar_goes_into_mods_once_and_never_through_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("root")).unwrap();
        let body = b"lwjgl3ify release".to_vec();
        let sha1 = Sha1::parse(&hex::encode(sha1::Sha1::digest(&body))).unwrap();
        let path = format!("shared/game-files/{sha1}/lwjgl3ify-3.1.0.jar");
        let source = root.path().join(&path);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, &body).unwrap();
        let files = [crate::install::plan::GameFilePlan {
            name: "mods/lwjgl3ify-3.1.0.jar".into(),
            path,
            sha1,
            size: body.len() as u64,
        }];
        let game = dir.path().join("game");
        let record = dir.path().join("placed-mods.json");
        fs::create_dir_all(&game).unwrap();
        // Placed in a new mods folder, and left as it is once there.
        place_game_files(&root, &files, &game, &record).unwrap();
        let placed = game.join("mods/lwjgl3ify-3.1.0.jar");
        assert_eq!(fs::read(&placed).unwrap(), body);
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(fs::read(&placed).unwrap(), body);
        // A changed or broken copy under the launcher's own name is written anew.
        fs::write(&placed, b"changed").unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(fs::read(&placed).unwrap(), body);
        // One named in other letters is removed, not left to load next to ours.
        fs::remove_file(&placed).unwrap();
        let other_case = game.join("mods/LWJGL3IFY-3.1.0.jar");
        fs::write(&other_case, b"changed").unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        let names: Vec<_> = fs::read_dir(game.join("mods"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["lwjgl3ify-3.1.0.jar"]);
        assert_eq!(fs::read(&placed).unwrap(), body);
        // A sum written in upper case matches the copy in place: it is not rewritten.
        use std::os::unix::fs::MetadataExt;
        let before = fs::metadata(&placed).unwrap().ino();
        let upper = [crate::install::plan::GameFilePlan {
            sha1: Sha1::parse(&files[0].sha1.as_str().to_ascii_uppercase()).unwrap(),
            ..files[0].clone()
        }];
        place_game_files(&root, &upper, &game, &record).unwrap();
        assert_eq!(fs::metadata(&placed).unwrap().ino(), before);
        // The player's own copy of the release stays the only one.
        fs::remove_file(&placed).unwrap();
        fs::write(game.join("mods/LWJGL3ify-3.1.0-github.jar"), b"theirs").unwrap();
        fs::write(game.join("mods/other-mod.jar"), b"mod").unwrap();
        fs::write(game.join("mods/lwjgl3ify-3.0.42.jar.disabled"), b"off").unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert!(!placed.exists());
        // Another release would load twice: the start is refused and nothing changes.
        fs::write(game.join("mods/lwjgl3ify-3.0.42.jar"), b"old").unwrap();
        let error = place_game_files(&root, &files, &game, &record).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert!(error.message.contains("3.1.0"), "{}", error.message);
        assert!(!placed.exists());
        // A linked mods folder is never written through.
        let elsewhere = dir.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::remove_dir_all(game.join("mods")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, game.join("mods")).unwrap();
        assert!(place_game_files(&root, &files, &game, &record).is_err());
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
        assert!(game.join("mods").is_symlink());
    }

    /// A verified download of `name` for the game folder.
    #[cfg(unix)]
    fn download(root: &DataRoot, name: &str, body: &[u8]) -> crate::install::plan::GameFilePlan {
        let sha1 = Sha1::parse(&hex::encode(sha1::Sha1::digest(body))).unwrap();
        let file = name.rsplit('/').next().unwrap();
        let path = format!("shared/game-files/{sha1}/{file}");
        let source = root.path().join(&path);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, body).unwrap();
        crate::install::plan::GameFilePlan {
            name: name.into(),
            path,
            sha1,
            size: body.len() as u64,
        }
    }

    #[cfg(unix)]
    fn listed(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn the_mods_lwjgl3ify_needs_are_placed_and_go_when_it_is_turned_off() {
        let companions = crate::loader::lwjgl3ify::companions();
        let (mixins, lib) = (&companions[0], &companions[1]);
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("root")).unwrap();
        let files = [
            download(&root, "mods/lwjgl3ify-3.1.0.jar", b"lwjgl3ify"),
            download(&root, &format!("mods/{}", mixins.file), b"unimixins"),
            download(&root, &format!("mods/{}", lib.file), b"gtnhlib"),
        ];
        let game = dir.path().join("game");
        let mods = game.join("mods");
        let record = dir.path().join("placed-mods.json");
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("other-mod.jar"), b"mod").unwrap();
        // All three go into mods/ and are recorded as the launcher's.
        place_game_files(&root, &files, &game, &record).unwrap();
        let mut all = vec![
            "lwjgl3ify-3.1.0.jar".to_owned(),
            lib.file.clone(),
            "other-mod.jar".to_owned(),
            mixins.file.clone(),
        ];
        all.sort();
        assert_eq!(listed(&mods), all);
        assert_eq!(read_placed(&record).len(), 3);
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(listed(&mods), all);
        assert_eq!(read_placed(&record).len(), 3);

        // A pack's own UniMixins, under another name: the launcher's copy goes, so
        // that it never loads twice, and is not put back.
        let pack = mods.join("+unimixins-all-1.7.10-0.1.17.jar");
        fs::write(&pack, b"pack's").unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert!(!mods.join(&mixins.file).exists());
        assert_eq!(fs::read(&pack).unwrap(), b"pack's");
        assert_eq!(read_placed(&record).len(), 2);
        place_game_files(&root, &files, &game, &record).unwrap();
        assert!(!mods.join(&mixins.file).exists());
        // Gone again, and the launcher's copy comes back.
        fs::remove_file(&pack).unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(fs::read(mods.join(&mixins.file)).unwrap(), b"unimixins");

        // The player's own copy under the launcher's name is never recorded, so it
        // stays when lwjgl3ify is turned off; a copy of the launcher's the player
        // changed stays too.
        let other = tempfile::tempdir().unwrap();
        let theirs = other.path().join("record.json");
        let (game2, mods2) = (other.path().join("game"), other.path().join("game/mods"));
        fs::create_dir_all(&mods2).unwrap();
        fs::write(mods2.join(&lib.file), b"gtnhlib").unwrap();
        place_game_files(&root, &files, &game2, &theirs).unwrap();
        assert!(
            !read_placed(&theirs).iter().any(|p| p.name == lib.file),
            "{:?}",
            read_placed(&theirs)
        );
        fs::write(mods2.join("lwjgl3ify-3.1.0.jar"), b"changed by the player").unwrap();
        place_game_files(&root, &[], &game2, &theirs).unwrap();
        assert_eq!(fs::read(mods2.join(&lib.file)).unwrap(), b"gtnhlib");
        assert_eq!(
            fs::read(mods2.join("lwjgl3ify-3.1.0.jar")).unwrap(),
            b"changed by the player"
        );
        assert!(!mods2.join(&mixins.file).exists());
        assert!(!theirs.exists());

        // Turned off: everything the launcher placed goes, the rest stays; where
        // the file system tells letters apart (not macOS's), a file of the same
        // name in other letters is not the launcher's.
        assert_eq!(read_placed(&record).len(), 3);
        let upper = mods.join(lib.file.to_ascii_uppercase());
        let cased = !upper.exists();
        let mut left = vec!["other-mod.jar".to_owned()];
        if cased {
            fs::write(&upper, b"gtnhlib").unwrap();
            left.insert(0, lib.file.to_ascii_uppercase());
        }
        place_game_files(&root, &[], &game, &record).unwrap();
        assert_eq!(listed(&mods), left);
        assert!(!record.exists());
        // Nothing is recorded: nothing more goes.
        place_game_files(&root, &[], &game, &record).unwrap();
        assert_eq!(listed(&mods).len(), left.len());
    }

    #[cfg(unix)]
    #[test]
    fn another_release_or_a_start_cut_short_leaves_no_second_copy() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("root")).unwrap();
        let game = dir.path().join("game");
        let mods = game.join("mods");
        let record = dir.path().join("placed-mods.json");
        let lib = crate::loader::lwjgl3ify::companions().remove(1);
        // Placed by an earlier launcher, whose list named another gtnhlib.
        fs::create_dir_all(&mods).unwrap();
        let mut old = Vec::new();
        for name in ["lwjgl3ify-3.0.0.jar", "gtnhlib-0.0.1.jar"] {
            fs::write(mods.join(name), name).unwrap();
            old.push(Placed {
                name: name.to_owned(),
                sha1: hex::encode(sha1::Sha1::digest(name)),
            });
        }
        assert!(crate::loader::lwjgl3ify::family_of("gtnhlib-0.0.1.jar").is_some());
        write_placed(&record, &old).unwrap();
        // Another release: its files stand alone, the old ones are not the player's.
        let new = [
            download(&root, "mods/lwjgl3ify-3.1.0.jar", b"lwjgl3ify"),
            download(&root, &format!("mods/{}", lib.file), b"gtnhlib"),
        ];
        place_game_files(&root, &new, &game, &record).unwrap();
        let mut all = vec!["lwjgl3ify-3.1.0.jar".to_owned(), lib.file.clone()];
        all.sort();
        assert_eq!(listed(&mods), all);
        assert_eq!(read_placed(&record).len(), 2);

        // Cut short after the first file (the second is not downloaded): what stands
        // there is known to be the launcher's and goes with the rest.
        let other = tempfile::tempdir().unwrap();
        let (game, record) = (other.path().join("game"), other.path().join("record.json"));
        let mut broken = new.clone();
        broken[1].sha1 = download(&root, "mods/none.jar", b"never").sha1;
        let missing = place_game_files(&root, &broken, &game, &record);
        assert!(missing.is_err());
        assert_eq!(listed(&game.join("mods")), ["lwjgl3ify-3.1.0.jar"]);
        place_game_files(&root, &[], &game, &record).unwrap();
        assert!(listed(&game.join("mods")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn gtnh_lib_s_loader_finds_its_libraries_and_downloads_nothing() {
        let libraries = crate::loader::lwjgl3ify::loader_libraries();
        let library = &libraries[1];
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("root")).unwrap();
        let body = b"joml";
        let mut file = download(&root, &format!("falsepattern/{}", library.file), body);
        // The test's bytes stand for the pinned ones; the sum file names the pin.
        file.size = body.len() as u64;
        let files = [file];
        let game = dir.path().join("game");
        fs::create_dir_all(&game).unwrap();
        let record = dir.path().join("placed-mods.json");
        // A link in place of the folder is replaced, never followed.
        let elsewhere = dir.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, game.join("falsepattern")).unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
        let folder = game.join("falsepattern");
        assert!(!folder.is_symlink());
        assert_eq!(fs::read(folder.join(&library.file)).unwrap(), body);
        let sum = folder.join(format!("{}.sha256", library.file));
        assert_eq!(fs::read_to_string(&sum).unwrap(), library.sha256);
        let settings = game.join("config/falsepatternlib-early.json");
        let text: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
        assert_eq!(
            text,
            serde_json::json!({ "enableLibraryDownloads": false, "enableLetsEncryptRoot": false })
        );
        // Changed settings and sums are written again; a SHA-512 the loader would
        // read first goes; a linked sum file is replaced, not written through.
        fs::write(&settings, br#"{"enableLibraryDownloads": true}"#).unwrap();
        fs::write(folder.join(format!("{}.sha512", library.file)), b"x").unwrap();
        let outside = dir.path().join("outside.txt");
        fs::write(&outside, b"keep").unwrap();
        fs::remove_file(&sum).unwrap();
        std::os::unix::fs::symlink(&outside, &sum).unwrap();
        place_game_files(&root, &files, &game, &record).unwrap();
        assert_eq!(
            fs::read(&settings).unwrap(),
            crate::loader::lwjgl3ify::LOADER_SETTINGS_TEXT.as_bytes()
        );
        assert!(!folder.join(format!("{}.sha512", library.file)).exists());
        assert!(!sum.is_symlink());
        assert_eq!(fs::read_to_string(&sum).unwrap(), library.sha256);
        assert_eq!(fs::read(&outside).unwrap(), b"keep");
        // A linked config folder is never written through: the start is refused.
        fs::remove_dir_all(game.join("config")).unwrap();
        let configs = dir.path().join("configs");
        fs::create_dir_all(&configs).unwrap();
        std::os::unix::fs::symlink(&configs, game.join("config")).unwrap();
        let error = place_game_files(&root, &files, &game, &record).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(fs::read_dir(&configs).unwrap().count(), 0);
        // Without lwjgl3ify nothing of this is written.
        let plain = dir.path().join("plain");
        fs::create_dir_all(&plain).unwrap();
        place_game_files(&root, &[], &plain, &record).unwrap();
        assert!(!plain.join("config").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_record_of_placed_mods_is_bounded_and_never_names_another_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("root")).unwrap();
        let game = dir.path().join("game");
        let mods = game.join("mods");
        fs::create_dir_all(&mods).unwrap();
        let record = dir.path().join("placed-mods.json");
        let sha1 = hex::encode(sha1::Sha1::digest(b"x"));
        fs::write(dir.path().join("outside.jar"), b"x").unwrap();
        fs::write(mods.join("kept.jar"), b"x").unwrap();
        let entries = serde_json::json!([
            { "name": "../outside.jar", "sha1": sha1 },
            { "name": "/etc/passwd", "sha1": sha1 },
            { "name": ".hidden.jar", "sha1": sha1 },
            { "name": "kept.zip", "sha1": sha1 },
            { "name": "kept.jar", "sha1": sha1.to_ascii_uppercase() },
            { "name": "kept.jar", "sha1": 7 },
            { "name": "kept.jar" },
            "kept.jar",
        ]);
        fs::write(&record, entries.to_string()).unwrap();
        assert!(read_placed(&record).is_empty());
        place_game_files(&root, &[], &game, &record).unwrap();
        assert!(dir.path().join("outside.jar").exists());
        assert!(mods.join("kept.jar").exists());
        // Junk, a huge file and a link read as nothing.
        for junk in [b"not json".to_vec(), vec![b' '; 70 * 1024]] {
            fs::write(&record, junk).unwrap();
            assert!(read_placed(&record).is_empty());
        }
        let real = dir.path().join("real.json");
        fs::write(
            &real,
            serde_json::json!([{ "name": "kept.jar", "sha1": sha1 }]).to_string(),
        )
        .unwrap();
        assert_eq!(read_placed(&real).len(), 1);
        fs::remove_file(&record).unwrap();
        std::os::unix::fs::symlink(&real, &record).unwrap();
        assert!(read_placed(&record).is_empty());
        // At most a bounded number of entries are read.
        let many: Vec<_> = (0..200)
            .map(|i| serde_json::json!({ "name": format!("m{i}.jar"), "sha1": sha1 }))
            .collect();
        fs::write(&real, serde_json::Value::from(many).to_string()).unwrap();
        assert_eq!(read_placed(&real).len(), MAX_PLACED);
        // A recorded mod in a linked mods folder is left alone.
        let elsewhere = dir.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("kept.jar"), b"x").unwrap();
        fs::remove_dir_all(&mods).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &mods).unwrap();
        let linked = dir.path().join("linked.json");
        fs::write(
            &linked,
            serde_json::json!([{ "name": "kept.jar", "sha1": sha1 }]).to_string(),
        )
        .unwrap();
        place_game_files(&root, &[], &game, &linked).unwrap();
        assert!(elsewhere.join("kept.jar").exists());
    }

    fn jar(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn natives_are_extracted_without_excluded_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        fs::create_dir_all(dir.path().join("shared/libraries/a")).unwrap();
        jar(
            &dir.path().join("shared/libraries/a/artifact.jar"),
            &[
                ("liblwjgl64.so", b"so"),
                ("META-INF/MANIFEST.MF", b"m"),
                ("sub/openal.so", b"al"),
            ],
        );
        let natives = [NativeJar {
            path: "shared/libraries/a/artifact.jar".into(),
            sha1: Sha1::parse("0000000000000000000000000000000000000001").unwrap(),
            exclude: vec!["META-INF/".into()],
        }];
        let dest = dir.path().join("natives");
        extract_natives(&root, &natives, &dest).unwrap();
        assert_eq!(fs::read(dest.join("liblwjgl64.so")).unwrap(), b"so");
        assert_eq!(fs::read(dest.join("sub/openal.so")).unwrap(), b"al");
        assert!(!dest.join("META-INF").exists());
    }

    #[test]
    fn the_legacy_tweaker_is_written_once_by_its_content() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let path = legacy_tweaker_jar(&root).unwrap();
        assert!(path.starts_with(dir.path().join("shared").join("launcher")));
        assert_eq!(fs::read(&path).unwrap(), LEGACY_TWEAKER_JAR);
        let archive = zip::ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
        for tweaker in [LEGACY_TWEAKER_CLASS, ALPHA_TWEAKER_CLASS] {
            let class = format!("{}.class", tweaker.replace('.', "/"));
            assert!(archive.file_names().any(|name| name.unwrap() == class));
        }
        // A damaged copy is replaced; the name stays.
        fs::write(&path, b"broken").unwrap();
        assert_eq!(legacy_tweaker_jar(&root).unwrap(), path);
        assert_eq!(fs::read(&path).unwrap(), LEGACY_TWEAKER_JAR);
    }

    #[test]
    fn entries_escaping_the_natives_directory_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        fs::create_dir_all(dir.path().join("shared/libraries/b")).unwrap();
        jar(
            &dir.path().join("shared/libraries/b/artifact.jar"),
            &[("../evil.so", b"x")],
        );
        let natives = [NativeJar {
            path: "shared/libraries/b/artifact.jar".into(),
            sha1: Sha1::parse("0000000000000000000000000000000000000002").unwrap(),
            exclude: Vec::new(),
        }];
        let error = extract_natives(&root, &natives, &dir.path().join("natives")).unwrap_err();
        assert_eq!(error.code, ErrorCode::UnsafeArchive);
        assert!(!dir.path().join("evil.so").exists());
    }
}
