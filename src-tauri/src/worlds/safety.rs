//! World safety (W9): backups of a stopped hosted world, a restore with a
//! backup first, a single-player world imported as a copy, and an export as
//! zip.
//!
//! Backups use the store in a store of its own under `worlds/backups`,
//! so the installations' backups never list them. There a snapshot's
//! `instance_id` is the world's id and its scope is the save folder
//! `server/world` (`World { name: "world" }`). Every change records its kind
//! in `world.json` first; [`recover`] finishes what an interrupted one left.
//! Callers make sure the world's server is not running.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::Serialize;
use uuid::Uuid;

use super::properties::WorldSettings;
use super::tuple;
use super::world::{self, Mutation, MutationKind, WorldFile};
use crate::backup::store::{self, Origin, Reason, Scope, SnapshotInfo, Store};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::models::InstanceFile;
use crate::storage::paths::{DataRoot, InstanceId, WorldId};

/// The save folder in the server's folder (`level-name=world`).
pub const SAVE: &str = "world";
/// Automatic backups kept after hosting sessions, per world.
pub const KEEP_AFTER_PLAY: usize = 10;
/// Backups of a world kept open made while friends play: a day's
/// worth at one every 2 hours.
pub const KEEP_WHILE_PLAYING: usize = 12;
/// Room left on the disk beyond what a change needs.
const SPACE_MARGIN: u64 = 64 * 1024 * 1024;
/// Most files and bytes a world brought in or written out may have.
pub(crate) const MAX_FILES: usize = 200_000;
pub(crate) const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;
/// Names in an export.
const MANIFEST: &str = "manifest.json";
const FORMAT: &str = "launcher-world/1";

pub fn store(root: &DataRoot) -> Store {
    Store::at(root.world_backups_dir())
}

pub fn save_dir(root: &DataRoot, id: WorldId) -> PathBuf {
    root.world_server_dir(id).join(SAVE)
}

/// Whether the world has a save that is a real folder: the server may write in its
/// folder, and a link it left in place of the save is never followed.
pub fn played(root: &DataRoot, id: WorldId) -> bool {
    crate::sandbox::plain_way(&root.world_server_dir(id), &Path::new(SAVE).join("x"))
        && fs::symlink_metadata(save_dir(root, id)).is_ok_and(|m| m.is_dir())
}

fn owner(id: WorldId) -> InstanceId {
    id.to_string()
        .parse()
        .expect("a world id is a canonical UUID")
}

fn scope() -> Scope {
    Scope::World { name: SAVE.into() }
}

/// Whether `available` bytes are enough for `need` and the margin. An
/// unknown amount does not stop the change; the write fails cleanly then.
pub fn enough_space(available: Option<u64>, need: u64) -> bool {
    available.is_none_or(|free| free >= need.saturating_add(SPACE_MARGIN))
}

/// The nearest existing folder of `path`, for the free space there.
fn existing(path: &Path) -> &Path {
    path.ancestors().find(|p| p.is_dir()).unwrap_or(path)
}

pub(crate) fn ensure_space(path: &Path, need: u64) -> LauncherResult<()> {
    let free = crate::download::available_space(existing(path));
    if enough_space(free, need) {
        return Ok(());
    }
    let required = need.saturating_add(SPACE_MARGIN);
    // The numbers for "Not enough space", as a download's refusal gives them.
    let error = LauncherError::templated(
        ErrorCode::DiskFull,
        "Not enough free space: you need {need} MiB more.",
        crate::error::params([("need", (required >> 20).into())]),
    )
    .with_detail("requiredBytes", i64::try_from(required).unwrap_or(i64::MAX));
    Err(match free {
        Some(free) => error.with_detail("availableBytes", i64::try_from(free).unwrap_or(i64::MAX)),
        None => error,
    })
}

/// The files of a folder, bounded; links are left out.
pub(crate) fn files_of(dir: &Path) -> LauncherResult<(Vec<store::Found>, u64)> {
    let (files, _) = store::walk(dir)?;
    if files.len() > MAX_FILES {
        return Err(LauncherError::invalid_input(
            "This world has too many files.",
        ));
    }
    let bytes = files
        .iter()
        .try_fold(0u64, |sum, (_, _, m)| sum.checked_add(m.len()))
        .filter(|bytes| *bytes <= MAX_BYTES)
        .ok_or_else(|| LauncherError::invalid_input("This world is too big."))?;
    Ok((files, bytes))
}

/// Records `kind` in `world.json` while `work` runs, then clears it. A
/// failure of `work` clears it too, after [`recover`] tidied up.
fn with_mutation<T>(
    root: &DataRoot,
    id: WorldId,
    kind: MutationKind,
    work: impl FnOnce(&WorldFile) -> LauncherResult<T>,
) -> LauncherResult<T> {
    let mut world = world::load(root, id)?;
    if world.mutation.is_some() {
        recover(root, &mut world)?;
    }
    world.mutation = Some(Mutation {
        kind,
        operation_id: Uuid::new_v4().to_string(),
        started_at: Utc::now(),
    });
    world::save(root, &world)?;
    let result = work(&world);
    let mut after = world::load(root, id).unwrap_or(world);
    if result.is_err() {
        recover(root, &mut after)?;
    } else {
        after.mutation = None;
        world::save(root, &after)?;
    }
    result
}

/// Finishes a backup, restore or import that an exit or a crash cut short:
/// staged folders go, a world moved aside for a restore comes back when its
/// replacement never arrived, and an import that never finished is removed
/// with its world. Other changes (installing the server, hosting) are left
/// to their owners. Returns false when the world itself is gone.
pub fn recover(root: &DataRoot, world: &mut WorldFile) -> LauncherResult<bool> {
    let Some(kind) = world.mutation.as_ref().map(|m| m.kind) else {
        return Ok(true);
    };
    if kind == MutationKind::Update {
        super::update::recover(root, world)?;
        return Ok(true);
    }
    if !matches!(
        kind,
        MutationKind::Backup | MutationKind::Restore | MutationKind::Import
    ) {
        return Ok(true);
    }
    let server = root.world_server_dir(world.id);
    let save = server.join(SAVE);
    let mut moved_aside = Vec::new();
    if let Ok(entries) = fs::read_dir(&server) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{SAVE}.restoring-"))
                || name.starts_with(&format!("{SAVE}.importing-"))
            {
                let _ = fs::remove_dir_all(entry.path());
            } else if name.starts_with(&format!("{SAVE}.replaced-")) {
                moved_aside.push(entry.path());
            }
        }
    }
    if !save.exists()
        && let Some(old) = moved_aside.pop()
    {
        crate::storage::atomic::rename(&old, &save)
            .map_err(|e| LauncherError::from_io(&e, "Putting the world back"))?;
    }
    for old in moved_aside {
        let _ = fs::remove_dir_all(old);
    }
    if kind == MutationKind::Import && !save.exists() {
        fs::remove_dir_all(root.world_dir(world.id))
            .map_err(|e| LauncherError::from_io(&e, "Removing the import"))?;
        return Ok(false);
    }
    world.mutation = None;
    world::save(root, world)?;
    Ok(true)
}

/// The world's backups, newest first.
pub fn list(root: &DataRoot, id: WorldId) -> Vec<SnapshotInfo> {
    let owner = owner(id);
    store(root)
        .list()
        .into_iter()
        .filter(|s| s.info.instance_id == owner && s.info.scope == scope())
        .map(|s| s.info)
        .collect()
}

/// The IDs of the world's backups; none when a backup could not be read, so
/// nothing a backup may need is cleaned up.
pub fn list_whole(root: &DataRoot, id: WorldId) -> Option<Vec<String>> {
    let owner = owner(id);
    Some(
        store(root)
            .list_whole()?
            .into_iter()
            .filter(|s| s.info.instance_id == owner && s.info.scope == scope())
            .map(|s| s.info.id)
            .collect(),
    )
}

/// A world's name made fit for a file name: letters, digits, spaces, `-`
/// and `_`, at most 60 characters.
pub fn export_file_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    let kept = kept.trim().trim_matches('_');
    format!("{}.zip", if kept.is_empty() { "world" } else { kept })
}

/// Most final copies of deleted rooms' worlds kept side by side under one
/// name and day.
const SAME_NAME: usize = 100;

/// Writes the world as a zip in [`DataRoot::deleted_worlds_dir`] before its
/// room goes: `<name> <date>.zip`, a number added when that file exists.
/// None when the world was never played, as there is nothing to keep.
pub fn keep_final(root: &DataRoot, id: WorldId) -> LauncherResult<Option<PathBuf>> {
    let world = world::load(root, id)?;
    if !played(root, id) {
        return Ok(None);
    }
    let folder = root.deleted_worlds_dir();
    fs::create_dir_all(&folder).map_err(|e| LauncherError::from_io(&e, "Saving the world"))?;
    let base = export_file_name(&world.name);
    let base = base.strip_suffix(".zip").unwrap_or(&base);
    let day = Utc::now().format("%Y-%m-%d");
    let destination = (1..=SAME_NAME)
        .map(|n| match n {
            1 => folder.join(format!("{base} {day}.zip")),
            n => folder.join(format!("{base} {day} ({n}).zip")),
        })
        .find(|path| !path.exists())
        .ok_or_else(|| {
            LauncherError::invalid_input("You’ve saved too many copies of this world today.")
        })?;
    export(root, id, &destination)?;
    Ok(Some(destination))
}

/// Removes a world and its backups for good (its room was deleted). The
/// world goes first: a world without backups is a world, backups without one
/// are found by nothing.
pub fn forget(root: &DataRoot, id: WorldId) -> LauncherResult<()> {
    let dir = root.world_dir(id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| LauncherError::from_io(&e, "Removing the world"))?;
    }
    let store = store(root);
    for backup in list(root, id) {
        let _ = store.delete(&backup.id);
    }
    store.collect();
    Ok(())
}

/// Backs up the stopped world. After a hosting session an unchanged world
/// makes no backup (None) and the oldest automatic ones beyond
/// [`KEEP_AFTER_PLAY`] go.
pub fn backup(
    root: &DataRoot,
    id: WorldId,
    reason: Reason,
) -> LauncherResult<Option<SnapshotInfo>> {
    if !played(root, id) {
        return Err(LauncherError::invalid_input(
            "This world hasn’t been played yet, so there’s nothing to back up.",
        ));
    }
    with_mutation(root, id, MutationKind::Backup, |world| {
        backup_locked(root, world, reason, false)
    })
}

/// Backs up the world while its server runs with saves held (a world kept
/// open): an unchanged world makes none, the newest
/// [`KEEP_WHILE_PLAYING`] of these are kept apart from the backups after
/// play, and what the server keeps locked stays out ([`store::held_while_running`]). The
/// world's own record of
/// hosting is left as it is.
pub fn backup_while_hosting(root: &DataRoot, id: WorldId) -> LauncherResult<Option<SnapshotInfo>> {
    let world = world::load(root, id)?;
    if !played(root, id) {
        return Ok(None);
    }
    backup_locked(root, &world, Reason::WhilePlaying, true)
}

/// [`backup`] inside a change already recorded (a restore's backup first).
fn backup_locked(
    root: &DataRoot,
    world: &WorldFile,
    reason: Reason,
    running: bool,
) -> LauncherResult<Option<SnapshotInfo>> {
    let save = save_dir(root, world.id);
    let store = store(root);
    let previous = store.latest(owner(world.id), &scope());
    let leave_out = |path: &str| running && store::held_while_running(path);
    if matches!(reason, Reason::AfterPlay | Reason::WhilePlaying)
        && let Some(previous) = &previous
        && Store::unchanged_leaving_out(&save, previous, &leave_out)
    {
        return Ok(None);
    }
    let (files, _) = files_of(&save)?;
    let bytes = files
        .iter()
        .filter(|(path, _, _)| !leave_out(path))
        .map(|(_, _, meta)| meta.len())
        .sum::<u64>();
    ensure_space(&root.world_backups_dir(), bytes)?;
    let origin = Origin {
        instance_id: owner(world.id),
        instance_name: world.name.clone(),
        version_label: format!("Minecraft {}", world.minecraft),
        version_id: world.minecraft.clone(),
        loader: None,
        scope: scope(),
        reason,
    };
    let (snapshot, _) = store.create_leaving_out(&save, origin, previous.as_ref(), &leave_out)?;
    if reason == Reason::AfterPlay {
        store.prune(owner(world.id), &scope(), KEEP_AFTER_PLAY);
        store.collect();
    } else if reason == Reason::WhilePlaying {
        store.prune_made_for(owner(world.id), &scope(), reason, KEEP_WHILE_PLAYING);
        store.collect();
    }
    // Who played its player files comes back with it too.
    super::players::keep_with_backup(
        root,
        world.id,
        &snapshot.info.id,
        list_whole(root, world.id).as_deref(),
    );
    // The generation of its mods comes back with it. Generations of pruned
    // backups go after a session; an update may be staging one otherwise.
    if world.pack.is_some() {
        let mut now = world::load(root, world.id)?;
        super::update::record_backup(&mut now, &snapshot.info.id);
        if reason == Reason::AfterPlay {
            super::update::tidy(root, &mut now);
        }
        world::save(root, &now)?;
    }
    Ok(Some(snapshot.info))
}

/// Puts `backup` in place of the world's save. The current save is backed
/// up first; the backup is written beside it and checked before the swap,
/// so a damaged backup or a full disk keeps the world as it was. A world
/// with mods gets back the generation the backup was made with.
pub fn restore(root: &DataRoot, id: WorldId, backup: &str) -> LauncherResult<()> {
    let store = store(root);
    let snapshot = store.load(backup)?;
    if snapshot.info.instance_id != owner(id) || snapshot.info.scope != scope() {
        return Err(LauncherError::invalid_input(
            "This backup belongs to another world.",
        ));
    }
    let save = save_dir(root, id);
    // Never through a link the server left in place of its save or on the way.
    if !crate::sandbox::plain_way(&root.world_server_dir(id), &Path::new(SAVE).join("x")) {
        return Err(LauncherError::invalid_input(
            "This world's folder is not a plain folder.",
        ));
    }
    ensure_space(&save, snapshot.info.total_bytes)?;
    with_mutation(root, id, MutationKind::Restore, |world| {
        if save.is_dir() {
            backup_locked(root, world, Reason::BeforeRestore, false)?;
            store.restore_replacing(&snapshot, &save)?;
        } else {
            store.restore_into(&snapshot, &save)?;
        }
        super::players::bring_back_with_backup(root, id, backup)?;
        let mut now = world::load(root, id)?;
        super::update::bring_back(root, &mut now, backup);
        world::save(root, &now)
    })
}

/// A single-player world an installation can bring into worlds with friends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Importable {
    pub instance_id: InstanceId,
    pub instance_name: String,
    pub minecraft: String,
    /// The mod loader, whose mods the world takes (W12).
    pub loader: Option<crate::loader::LoaderChoice>,
    pub saves: Vec<String>,
    /// The bytes of each save, in the order of `saves`; none for one that
    /// could not be read or holds too many files to count.
    pub sizes: Vec<Option<u64>>,
    /// Each save's `icon.png` as a `data:` URL, in the order of `saves`; none
    /// for one without a small PNG icon (see [`save_icon`]).
    pub icons: Vec<Option<String>>,
}

/// The largest `icon.png` read; the game writes a 64×64 one of a few KiB.
const ICON_BYTES: u64 = 256 * 1024;
/// The longest side of an icon shown.
const ICON_SIDE: u32 = 256;

/// A save's `icon.png` as a `data:image/png` URL for the list: decoded and
/// written again as plain RGBA, so only the pixels of a small PNG reach the
/// page. None when it is missing, a link, too big or not such a PNG.
pub(crate) fn save_icon(dir: &Path) -> Option<String> {
    // Opened once, through no link and never waiting on a pipe.
    let file = super::saves::open_in(dir, Path::new("icon.png")).ok()??;
    if file.metadata().ok()?.len() > ICON_BYTES {
        return None;
    }
    let bytes = crate::storage::plain::read_start(file, ICON_BYTES + 1).ok()?;
    if bytes.len() as u64 > ICON_BYTES {
        return None;
    }
    clean_png_icon(bytes)
}

/// A small PNG (at most 256 KiB and 256 px a side) decoded and written
/// again as plain RGBA, as a `data:image/png` URL: only its pixels reach the
/// page. Also for a server's icon from the catalog's address check.
pub(crate) fn clean_png_icon(bytes: Vec<u8>) -> Option<String> {
    use base64::Engine as _;
    if bytes.len() as u64 > ICON_BYTES {
        return None;
    }
    let (rgba, width, height) = png_pixels(&bytes)?;
    let out = encode_png(&rgba, width, height)?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&out)
    ))
}

/// The RGBA pixels of a PNG of at most [`ICON_SIDE`] a side, with its width
/// and height; none for anything else (an indexed PNG is normalized first).
pub(super) fn png_pixels(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let limit = (ICON_SIDE * ICON_SIDE * 4) as usize;
    let mut decoder =
        png::Decoder::new_with_limits(std::io::Cursor::new(bytes), png::Limits { bytes: limit });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = crate::icons::frame_buffer(&reader, limit)?;
    let info = reader.next_frame(&mut pixels).ok()?;
    let (width, height) = (info.width, info.height);
    if width == 0 || height == 0 || width > ICON_SIDE || height > ICON_SIDE {
        return None;
    }
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        let row = pixels.get(y * info.line_size..)?;
        for x in 0..width as usize {
            let p = row.get(x * channels..x * channels + channels)?;
            rgba.extend_from_slice(&match channels {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                3 => [p[0], p[1], p[2], 255],
                _ => [p[0], p[1], p[2], p[3]],
            });
        }
    }
    Some((rgba, width, height))
}

/// Plain RGBA pixels as a PNG.
pub(super) fn encode_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// Files and folders a save's size is counted over at most.
const SIZE_ENTRIES: usize = 100_000;

/// The bytes of the files under `dir`, its links not followed; none when it
/// cannot be read or holds more than `most` entries.
pub(super) fn save_bytes(dir: &Path, most: usize) -> Option<u64> {
    let (mut stack, mut seen, mut bytes) = (vec![dir.to_path_buf()], 0usize, 0u64);
    while let Some(folder) = stack.pop() {
        for entry in fs::read_dir(&folder).ok()? {
            let entry = entry.ok()?;
            seen += 1;
            if seen > most {
                return None;
            }
            let kind = entry.file_type().ok()?;
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                bytes = bytes.saturating_add(entry.metadata().ok()?.len());
            }
        }
    }
    Some(bytes)
}

/// Installations whose worlds can be imported: a Minecraft version worlds
/// support, a mod loader only where worlds with mods run it (W12), and at
/// least one world.
pub fn importable(root: &DataRoot, instances: &[InstanceFile]) -> Vec<Importable> {
    instances
        .iter()
        .filter(|i| i.world_room.is_none())
        .filter(|i| tuple::version(&i.version_id).is_some())
        .filter(|i| {
            i.loader
                .as_ref()
                .is_none_or(|l| super::pack::offered(l.kind, &i.version_id))
        })
        .filter_map(|i| {
            let game = root.game_dir(i.id);
            let saves = crate::backup::worlds(&game);
            (!saves.is_empty()).then(|| Importable {
                instance_id: i.id,
                instance_name: i.display_name.clone(),
                minecraft: i.version_id.clone(),
                loader: i.loader.clone(),
                sizes: saves
                    .iter()
                    .map(|save| save_bytes(&game.join("saves").join(save), SIZE_ENTRIES))
                    .collect(),
                icons: saves
                    .iter()
                    .map(|save| save_icon(&game.join("saves").join(save)))
                    .collect(),
                saves,
            })
        })
        .collect()
}

/// Makes a new world from a copy of `saves/<save>` of `instance`, which
/// must not be running (the caller holds its permit). The original stays as
/// it is. The copy is written beside the new save folder and moved in whole.
/// The mods of an installation with a mod loader are the caller's to add.
pub fn import(
    root: &DataRoot,
    instance: &InstanceFile,
    save: &str,
    name: &str,
) -> LauncherResult<WorldFile> {
    // A real world folder, reached through no link the game left.
    let source = super::saves::world_dir(&root.game_dir(instance.id), save)?;
    let (files, bytes) = files_of(&source)?;
    ensure_space(&root.worlds_dir(), bytes)?;
    let mut created = world::create(root, name, &instance.version_id, WorldSettings::default())?;
    created.mutation = Some(Mutation {
        kind: MutationKind::Import,
        operation_id: Uuid::new_v4().to_string(),
        started_at: Utc::now(),
    });
    world::save(root, &created)?;
    let target = save_dir(root, created.id);
    let staged = target.with_file_name(format!("{SAVE}.importing-{}", Uuid::new_v4().simple()));
    let copied = copy_files(&files, &staged).and_then(|()| {
        crate::storage::atomic::rename(&staged, &target)
            .map_err(|e| LauncherError::from_io(&e, "Importing the world"))
    });
    if let Err(error) = copied {
        let _ = recover(root, &mut created);
        let _ = fs::remove_dir_all(root.world_dir(created.id));
        return Err(error);
    }
    created.mutation = None;
    world::save(root, &created)?;
    Ok(created)
}

/// Copies the single-player world `saves/<save>` of `from` into the saves of `to`
/// ("Play in another installation"), under the same name or, when that is
/// taken, «name (2)» and on. Neither installation may be running (the caller holds
/// a permit). The copy is a real one, never hard links: the game writes into a
/// world's region files in place, and a link would change the original too. It is
/// written beside the saves and moved in whole. The copy's folder name.
pub fn copy_save(
    root: &DataRoot,
    from: InstanceId,
    save: &str,
    to: InstanceId,
) -> LauncherResult<String> {
    if from == to {
        return Err(LauncherError::invalid_input("This world name is invalid."));
    }
    // A real world folder, reached through no link the game left.
    let source = super::saves::world_dir(&root.game_dir(from), save)?;
    let saves = root.game_dir(to).join("saves");
    if fs::symlink_metadata(&saves).is_ok_and(|m| !m.is_dir()) {
        return Err(LauncherError::invalid_input(
            "That installation’s saves folder isn’t a folder.",
        ));
    }
    let name = free_save_name(&saves, save).ok_or_else(|| {
        LauncherError::invalid_input("That installation already has too many copies of this world.")
    })?;
    let (files, bytes) = files_of(&source)?;
    fs::create_dir_all(&saves).map_err(|e| LauncherError::from_io(&e, "Copying the world"))?;
    ensure_space(&saves, bytes)?;
    let staged = super::staged::Staged::copy(&saves);
    let copied = copy_files(&files, staged.path()).and_then(|()| {
        let target = saves.join(&name);
        if target.exists() {
            return Err(LauncherError::invalid_input(
                "A world with this name has just appeared. Try again.",
            ));
        }
        crate::storage::atomic::rename(staged.path(), &target)
            .map_err(|e| LauncherError::from_io(&e, "Copying the world"))
    });
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(staged.path());
        return Err(error);
    }
    Ok(name)
}

/// `name`, or «name (2)», «name (3)»… up to 99: the first not in `saves`.
fn free_save_name(saves: &Path, name: &str) -> Option<String> {
    (1..100)
        .map(|n| {
            if n == 1 {
                name.to_owned()
            } else {
                format!("{name} ({n})")
            }
        })
        .find(|candidate| fs::symlink_metadata(saves.join(candidate)).is_err())
}

/// Copies found files under `target`, flushed; the game's lock file stays
/// behind, it belongs to the running game only.
pub(crate) fn copy_files(files: &[store::Found], target: &Path) -> LauncherResult<()> {
    for (relative, full, meta) in files {
        if relative == "session.lock" {
            continue;
        }
        let destination = target.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| LauncherError::from_io(&e, "Importing the world"))?;
        }
        // One byte past the listed size tells a file that grew: no more is copied.
        let mut input = full
            .open()
            .map_err(|e| LauncherError::from_io(&e, "Reading the world"))?
            .take(meta.len().saturating_add(1));
        let mut output = fs::File::create(&destination)
            .map_err(|e| LauncherError::from_io(&e, "Importing the world"))?;
        let copied = std::io::copy(&mut input, &mut output)
            .map_err(|e| LauncherError::from_io(&e, "Importing the world"))?;
        if copied != meta.len() {
            return Err(LauncherError::new(
                ErrorCode::InvalidInput,
                "The world changed while it was being copied. Close the game and try again.",
            ));
        }
        output
            .sync_all()
            .map_err(|e| LauncherError::from_io(&e, "Importing the world"))?;
    }
    if !target.exists() {
        fs::create_dir_all(target)
            .map_err(|e| LauncherError::from_io(&e, "Importing the world"))?;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportManifest<'a> {
    format: &'static str,
    name: &'a str,
    minecraft: &'a str,
    exported_at: chrono::DateTime<Utc>,
    files: usize,
    bytes: u64,
}

/// Writes the stopped world as a zip at `destination`: `manifest.json` and
/// the save under `world/`. Nothing else of the server goes in (its
/// properties carry a console password, the whitelist names players). The
/// zip is written beside `destination` and moved there once complete.
pub fn export(root: &DataRoot, id: WorldId, destination: &Path) -> LauncherResult<u64> {
    let world = world::load(root, id)?;
    let save = save_dir(root, id);
    if !played(root, id) {
        return Err(LauncherError::invalid_input(
            "This world hasn’t been played yet, so there’s nothing to export.",
        ));
    }
    let (files, bytes) = files_of(&save)?;
    let folder = destination
        .parent()
        .filter(|p| p.is_dir())
        .ok_or_else(|| LauncherError::invalid_input("Choose a folder that exists."))?;
    ensure_space(folder, bytes)?;
    let file_name = destination
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("world.zip");
    let temp = folder.join(format!(".{file_name}.tmp-{}", Uuid::new_v4().simple()));
    let result = write_zip(&world, &files, bytes, &temp).and_then(|()| {
        crate::storage::atomic::rename(&temp, destination)
            .map_err(|e| LauncherError::from_io(&e, "Saving the export"))
    });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map(|()| fs::metadata(destination).map_or(0, |m| m.len()))
}

fn write_zip(
    world: &WorldFile,
    files: &[store::Found],
    bytes: u64,
    path: &Path,
) -> LauncherResult<()> {
    use zip::write::SimpleFileOptions;
    let file =
        fs::File::create(path).map_err(|e| LauncherError::from_io(&e, "Saving the export"))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest = ExportManifest {
        format: FORMAT,
        name: &world.name,
        minecraft: &world.minecraft,
        exported_at: Utc::now(),
        files: files.len(),
        bytes,
    };
    let zipped = |_: zip::result::ZipError| LauncherError::internal("Couldn’t save the export.");
    zip.start_file(MANIFEST, options).map_err(zipped)?;
    zip.write_all(&serde_json::to_vec_pretty(&manifest).unwrap_or_default())
        .map_err(|e| LauncherError::from_io(&e, "Saving the export"))?;
    let mut buffer = vec![0u8; 256 * 1024];
    for (relative, full, meta) in files {
        if relative == "session.lock" {
            continue;
        }
        let entry = options.large_file(meta.len() > u64::from(u32::MAX));
        zip.start_file(format!("{SAVE}/{relative}"), entry)
            .map_err(zipped)?;
        // No more than the listed size, which the zip entry was opened for.
        let mut input = full
            .open()
            .map_err(|e| LauncherError::from_io(&e, "Reading the world"))?
            .take(meta.len());
        loop {
            let n = input
                .read(&mut buffer)
                .map_err(|e| LauncherError::from_io(&e, "Reading the world"))?;
            if n == 0 {
                break;
            }
            zip.write_all(&buffer[..n])
                .map_err(|e| LauncherError::from_io(&e, "Saving the export"))?;
        }
    }
    let writer = zip.finish().map_err(zipped)?;
    let file = writer
        .into_inner()
        .map_err(|e| LauncherError::from_io(e.error(), "Saving the export"))?;
    file.sync_all()
        .map_err(|e| LauncherError::from_io(&e, "Saving the export"))
}

#[cfg(test)]
#[path = "safety_tests.rs"]
mod tests;
