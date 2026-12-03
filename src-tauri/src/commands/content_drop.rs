//! Drag-and-drop installation of individual `.jar` mods, resource packs, and shader
//! packs on a desktop computer: paths stay in the core, each file is identified
//! by its content ([`crate::opened::sniff`]), mods are checked against `mods.harmful()`,
//! and files are copied atomically without replacing existing ones.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use super::{blocking, mods};
use crate::dropped::Dropped;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::LoaderKind;
use crate::opened::{Kind, Loader, Sniffed, free_name, sniff};
use crate::state::AppState;
use crate::storage::paths::InstanceId;

/// Largest single content file accepted from a desktop drop (512 MiB).
const MAX_DROP_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// Summary returned to the Installed tab after a desktop drop.
/// Only cleaned file names cross IPC — never filesystem paths.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentDropReport {
    /// Files copied into `mods/`, `resourcepacks/`, or `shaderpacks/`.
    pub added: Vec<String>,
    /// Mods held back because the catalog marks them as harmful.
    pub blocked: Vec<String>,
    /// Mods that were still copied, but whose loader does not match the installation.
    pub wrong_loader: Vec<String>,
    /// Files skipped because they are unsupported, executable, or too large.
    pub unsupported: Vec<String>,
}

struct Classified {
    path: PathBuf,
    name: String,
    sniffed: Sniffed,
    sha1: Option<String>,
}

fn is_program(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            crate::mods::pack::PROGRAMS
                .iter()
                .any(|p| ext.eq_ignore_ascii_case(p))
        })
}

fn clean_file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| crate::file_dialog::clean_name(&n.to_string_lossy()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "file".to_owned())
}

fn classify_paths(paths: Vec<PathBuf>) -> (Vec<Classified>, Vec<String>) {
    let mut ready = Vec::new();
    let mut unsupported = Vec::new();
    for path in paths {
        let name = clean_file_name(&path);
        let Ok(meta) = std::fs::metadata(&path) else {
            unsupported.push(name);
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_DROP_FILE_BYTES || is_program(&path) {
            unsupported.push(name);
            continue;
        }
        let sniffed = sniff(&path);
        if !matches!(
            sniffed.kind,
            Kind::Mod | Kind::ResourcePack | Kind::ShaderPack
        ) {
            unsupported.push(name);
            continue;
        }
        let sha1 = if sniffed.kind == Kind::Mod {
            let Ok((sha1, _, _)) = crate::mods::pack::hashes_of(&path) else {
                unsupported.push(name);
                continue;
            };
            Some(sha1)
        } else {
            None
        };
        ready.push(Classified {
            path,
            name,
            sniffed,
            sha1,
        });
    }
    (ready, unsupported)
}

fn apply_classified(
    game: &Path,
    instance_loader: Option<LoaderKind>,
    files: &[Classified],
    mut unsupported: Vec<String>,
    harmful: &HashSet<String>,
) -> LauncherResult<ContentDropReport> {
    let mut report = ContentDropReport {
        unsupported: std::mem::take(&mut unsupported),
        ..ContentDropReport::default()
    };
    for file in files {
        if file.sniffed.kind == Kind::Mod
            && file
                .sha1
                .as_deref()
                .is_some_and(|sha| harmful.contains(sha))
        {
            report.blocked.push(file.name.clone());
            continue;
        }
        let folder = match file.sniffed.kind {
            Kind::Mod => "mods",
            Kind::ShaderPack => "shaderpacks",
            Kind::ResourcePack => "resourcepacks",
            _ => {
                report.unsupported.push(file.name.clone());
                continue;
            }
        };
        let dir = game.join(folder);
        std::fs::create_dir_all(&dir)
            .map_err(|e| LauncherError::from_io(&e, "Creating the folder for the file"))?;
        let target = free_name(&dir, &file.name).ok_or_else(|| {
            LauncherError::invalid_input("This folder has too many files with that name.")
        })?;
        let part = target.with_file_name(format!(
            ".{}.part",
            target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
        ));
        std::fs::copy(&file.path, &part)
            .and_then(|_| std::fs::rename(&part, &target))
            .map_err(|e| {
                let _ = std::fs::remove_file(&part);
                LauncherError::from_io(&e, "Adding the file to the installation")
            })?;
        let final_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.name.clone());
        if file.sniffed.kind == Kind::Mod
            && file
                .sniffed
                .loader
                .is_some_and(|l: Loader| !l.matches_instance(instance_loader))
        {
            report.wrong_loader.push(final_name.clone());
        }
        report.added.push(final_name);
    }
    Ok(report)
}

/// Copies regular files from the last desktop drop into the installation's
/// `mods/`, `resourcepacks/`, or `shaderpacks/` folder based on their content.
#[tauri::command]
pub async fn mods_content_drop<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> LauncherResult<ContentDropReport> {
    let paths = crate::dropped::take_paths(&app.state::<Dropped>())?;
    if paths.is_empty() {
        return Ok(ContentDropReport::default());
    }
    let (classified, unsupported) =
        tauri::async_runtime::spawn_blocking(move || classify_paths(paths))
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?;

    if classified.is_empty() {
        return Ok(ContentDropReport {
            unsupported,
            ..ContentDropReport::default()
        });
    }

    let needs_harmful = classified.iter().any(|c| c.sniffed.kind == Kind::Mod);
    let harmful = if needs_harmful {
        mods(&app).harmful().await.map_err(|_| {
            LauncherError::new(
                ErrorCode::ServiceUnavailable,
                "Couldn’t check the catalog to see if this mod is safe. Try again when you’re online.",
            )
        })?
    } else {
        std::sync::Arc::new(HashSet::new())
    };

    let mods_state = mods(&app);
    let _claim = mods_state.content.claim(instance_id)?;
    blocking(app, move |state: &AppState| {
        let root = state.require_data_root()?;
        let instance = state.require_instance(instance_id)?;
        let instance_loader = instance.loader.as_ref().map(|l| l.kind);
        state.activity().ensure_instance_idle(instance_id)?;
        let game = root.game_dir(instance_id);
        let report = apply_classified(&game, instance_loader, &classified, unsupported, &harmful)?;
        if !report.added.is_empty() {
            state
                .console()
                .info("Dropped files: content was added to an installation");
        }
        Ok(report)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn write_zip(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = dir.join(name);
        let mut file = std::fs::File::create(&path).unwrap();
        let mut writer = zip::ZipWriter::new(&mut file);
        for (entry, bytes) in entries {
            writer
                .start_file(*entry, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
        path
    }

    #[test]
    fn desktop_drop_routes_mods_resources_shaders_and_enforces_safety() {
        let src = tempfile::tempdir().unwrap();
        let game = tempfile::tempdir().unwrap();

        let fabric_mod = write_zip(src.path(), "sodium.jar", &[("fabric.mod.json", b"{}")]);
        let forge_mod = write_zip(
            src.path(),
            "jei-forge.jar",
            &[("META-INF/mods.toml", b"modLoader=\"javafml\"")],
        );
        let bad_mod = write_zip(
            src.path(),
            "evil.jar",
            &[("fabric.mod.json", b"{\"id\":\"bad\"}")],
        );
        let rp = write_zip(src.path(), "faithful.zip", &[("pack.mcmeta", b"{}")]);
        let shader = write_zip(
            src.path(),
            "bsl.zip",
            &[("shaders/final.fsh", b"void main(){}")],
        );
        let exe = src.path().join("setup.exe");
        std::fs::write(&exe, b"MZ\x90\0").unwrap();
        let txt = src.path().join("readme.txt");
        std::fs::write(&txt, b"hello").unwrap();

        let (bad_sha1, _, _) = crate::mods::pack::hashes_of(&bad_mod).unwrap();
        let harmful: HashSet<String> = [bad_sha1].into_iter().collect();

        // Pre-populate sodium.jar so free_name must avoid overwriting it.
        std::fs::create_dir_all(game.path().join("mods")).unwrap();
        std::fs::write(game.path().join("mods/sodium.jar"), b"existing").unwrap();

        let (classified, unsupported) =
            classify_paths(vec![fabric_mod, forge_mod, bad_mod, rp, shader, exe, txt]);
        let report = apply_classified(
            game.path(),
            Some(LoaderKind::Fabric),
            &classified,
            unsupported,
            &harmful,
        )
        .unwrap();

        assert_eq!(
            report.added,
            vec!["sodium (2).jar", "jei-forge.jar", "faithful.zip", "bsl.zip"]
        );
        assert_eq!(report.blocked, vec!["evil.jar"]);
        // Wrong-loader mod is still copied, with a warning.
        assert_eq!(report.wrong_loader, vec!["jei-forge.jar"]);
        assert_eq!(report.unsupported, vec!["setup.exe", "readme.txt"]);

        assert!(game.path().join("mods/sodium.jar").is_file());
        assert!(game.path().join("mods/sodium (2).jar").is_file());
        assert!(game.path().join("mods/jei-forge.jar").is_file());
        assert!(!game.path().join("mods/evil.jar").exists());
        assert!(game.path().join("resourcepacks/faithful.zip").is_file());
        assert!(game.path().join("shaderpacks/bsl.zip").is_file());
    }
}
