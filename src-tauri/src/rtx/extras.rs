//! NVIDIA's resource pack and showcase world, when the release has them and
//! the player kept them: each pinned by size and SHA-256 and kept under `rtx/`, then
//! the pack copied as it is into the game folder's `resourcepacks/` and turned on in
//! `options.txt`, and the world unpacked into `saves/` (the bounded unpack of catalog
//! maps), never over a world already there.

use std::io;
use std::path::Path;

use uuid::Uuid;

use super::{Pinned, Record, Release};
use crate::download::{
    CancelToken, Digest, DownloadRequest, Executor, ProgressSink, resolve_managed_path,
};
use crate::error::{LauncherError, LauncherResult};
use crate::net::SourcePolicy;
use crate::storage::paths::{DataRoot, Sha256 as Sha256Hex};

const OPTIONS: &str = "options.txt";
/// The most packs a list keeps.
const MAX_PACKS: usize = 256;
/// The data version of Minecraft 1.21.1, for an `options.txt` the launcher starts.
const DATA_VERSION_1_21_1: u32 = 3955;
/// NVIDIA's pack files: an older one in the list is taken out for the new one.
const MATERIALS_PREFIX: &str = "file/RTX-Remix-Materials-";

fn kept(file: &Pinned) -> String {
    format!("rtx/{}.zip", file.sha256)
}

fn request(file: &Pinned, label: String) -> LauncherResult<DownloadRequest> {
    Ok(DownloadRequest {
        source: SourcePolicy::RtxRemix,
        url: SourcePolicy::RtxRemix.check(&file.at)?,
        path: kept(file),
        size: file.size,
        digest: Digest::Sha256(Sha256Hex::parse(&file.sha256)?),
        label: Some(label),
    })
}

/// `resourcePacks` with NVIDIA's pack turned on: just above Fabric's own pack, as
/// NVIDIA's installer puts it, and an older one of theirs taken out. The whole file,
/// or `None` when it is as it should be already.
pub(super) fn with_pack(text: Option<&str>, name: &str, game: &str) -> Option<String> {
    let pack = format!("file/{name}");
    let base = || -> Vec<String> { vec!["vanilla".into(), "fabric".into()] };
    let Some(text) = text else {
        let mut packs = base();
        packs.push(pack);
        let list = serde_json::to_string(&packs).ok()?;
        return Some(if game == "1.21.1" {
            format!("version:{DATA_VERSION_1_21_1}\nresourcePacks:{list}\n")
        } else {
            format!("resourcePacks:{list}\n")
        });
    };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let at = lines.iter().position(|l| l.starts_with("resourcePacks:"));
    let read = at
        .and_then(|i| lines[i].strip_prefix("resourcePacks:"))
        .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok())
        .filter(|v| v.len() <= MAX_PACKS);
    let fresh = read.is_none();
    let mut packs = read.unwrap_or_else(base);
    let before = packs.clone();
    packs.retain(|p| p == &pack || !p.starts_with(MATERIALS_PREFIX));
    if !packs.contains(&pack) {
        let place = packs
            .iter()
            .position(|p| p == "fabric")
            .map_or(packs.len(), |i| i + 1);
        packs.insert(place, pack);
    }
    if !fresh && packs == before {
        return None;
    }
    let line = format!("resourcePacks:{}", serde_json::to_string(&packs).ok()?);
    match at {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Some(out)
}

/// `resourcePacks` without NVIDIA's pack, once the player turned it off. The whole
/// file, or `None` when it has none of NVIDIA's packs on.
pub(super) fn without_pack(text: &str) -> Option<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let at = lines.iter().position(|l| l.starts_with("resourcePacks:"))?;
    let mut packs = serde_json::from_str::<Vec<String>>(lines[at].strip_prefix("resourcePacks:")?)
        .ok()
        .filter(|v| v.len() <= MAX_PACKS)?;
    let before = packs.len();
    packs.retain(|p| !p.starts_with(MATERIALS_PREFIX));
    if packs.len() == before {
        return None;
    }
    lines[at] = format!("resourcePacks:{}", serde_json::to_string(&packs).ok()?);
    let mut out = lines.join("\n");
    out.push('\n');
    Some(out)
}

/// Turns NVIDIA's pack off in `options.txt`; the file stays in `resourcepacks/`.
pub(super) fn take_pack_out(game_dir: &Path) -> io::Result<()> {
    if let Some(out) = read_options(game_dir)?.as_deref().and_then(without_pack) {
        crate::storage::atomic::write(&game_dir.join(OPTIONS), out.as_bytes())?;
    }
    Ok(())
}

use crate::game_settings::read_options;

/// Copies the kept pack into `resourcepacks/` when it is not there as it is, and
/// turns it on.
pub(super) fn place_pack(kept: &Path, game_dir: &Path, name: &str, game: &str) -> io::Result<()> {
    let packs = game_dir.join("resourcepacks");
    if std::fs::symlink_metadata(&packs).is_ok_and(|m| !m.is_dir()) {
        return Err(io::Error::other("resourcepacks is not a folder"));
    }
    std::fs::create_dir_all(&packs)?;
    let target = packs.join(name);
    let size = std::fs::metadata(kept)?.len();
    let there = std::fs::symlink_metadata(&target);
    let same = there.as_ref().is_ok_and(|m| m.is_file() && m.len() == size);
    if !same {
        if there.is_ok_and(|m| m.file_type().is_symlink() || m.is_dir()) {
            return Err(io::Error::other("the pack's place is taken"));
        }
        // A new name each time, made only where nothing is: whatever the game left at a
        // name (a link to a file of the player's) is never opened.
        let part = packs.join(format!(".{name}.{}.part", uuid::Uuid::new_v4().simple()));
        let copied = (|| {
            let mut from = std::fs::File::open(kept)?;
            let mut to = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&part)?;
            io::copy(&mut from, &mut to)?;
            to.sync_all()?;
            drop(to);
            crate::storage::atomic::rename(&part, &target)
        })();
        if copied.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        copied?;
    }
    if let Some(out) = with_pack(read_options(game_dir)?.as_deref(), name, game) {
        crate::storage::atomic::write(&game_dir.join(OPTIONS), out.as_bytes())?;
    }
    Ok(())
}

/// The pack and the world the record keeps, downloaded when they are not kept yet
/// and put in the game folder. A world already there under its folder is left as it
/// is: it may hold the player's progress. A pack the player turned off is turned off
/// in `options.txt`; a world is never taken out.
pub async fn ensure_extras(
    root: &DataRoot,
    executor: &Executor,
    release: &Release,
    record: &Record,
    game_dir: &Path,
    cancel: &CancelToken,
    sink: &dyn ProgressSink,
) -> LauncherResult<()> {
    let materials = release
        .materials
        .as_ref()
        .zip(release.materials_name())
        .filter(|_| record.materials);
    let world = release
        .world
        .as_ref()
        .filter(|(_, folder)| record.world && !game_dir.join("saves").join(folder).exists());
    let mut requests = Vec::new();
    if let Some((file, _)) = materials {
        requests.push(request(
            file,
            format!("RTX Remix Materials {}", release.version),
        )?);
    }
    if let Some((file, _)) = world {
        requests.push(request(
            file,
            format!("RTX Remix Showcase World {}", release.version),
        )?);
    }
    if !record.materials && game_dir.join(OPTIONS).exists() {
        let dir = game_dir.to_path_buf();
        tokio::task::spawn_blocking(move || take_pack_out(&dir))
            .await
            .map_err(|_| {
                LauncherError::internal(
                    "Adding the RTX Remix materials and world stopped unexpectedly.",
                )
            })?
            .map_err(|e| LauncherError::from_io(&e, "Turning RTX Remix Materials off"))?;
    }
    if requests.is_empty() {
        return Ok(());
    }
    executor.run(Uuid::new_v4(), requests, cancel, sink).await?;
    let materials = match materials {
        Some((file, name)) => Some((resolve_managed_path(root, &kept(file))?, name.to_owned())),
        None => None,
    };
    let world = match world {
        Some((file, folder)) => Some((resolve_managed_path(root, &kept(file))?, folder.clone())),
        None => None,
    };
    let (game_dir, game, cancel) = (game_dir.to_path_buf(), release.game.clone(), cancel.clone());
    tokio::task::spawn_blocking(move || -> LauncherResult<()> {
        if let Some((kept, name)) = materials {
            place_pack(&kept, &game_dir, &name, &game)
                .map_err(|e| LauncherError::from_io(&e, "Adding RTX Remix materials"))?;
        }
        if let Some((kept, folder)) = world {
            crate::mods::world::unpack(&kept, &game_dir.join("saves"), &folder, &cancel)?;
        }
        Ok(())
    })
    .await
    .map_err(|_| {
        LauncherError::internal("Adding the RTX Remix materials and world stopped unexpectedly.")
    })?
}
