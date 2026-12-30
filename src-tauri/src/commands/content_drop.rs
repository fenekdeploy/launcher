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
use crate::mods::Catalog as _;
use crate::mods::safety::{
    SafetyFileReport, SafetyLevel, SafetyPrompt, StagedBatch, StagedDropFile, evaluate_file,
};
use crate::opened::{Kind, Loader, Sniffed, sniff};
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
    /// Present when one or more dropped files require safety confirmation (or were blocked)
    /// via the unified `ModSafetyDialog`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<SafetyPrompt>,
}

struct Classified {
    path: PathBuf,
    name: String,
    bytes: u64,
    sniffed: Sniffed,
    sha1: String,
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
        let Ok((sha1, _, _)) = crate::mods::pack::hashes_of(&path) else {
            unsupported.push(name);
            continue;
        };
        ready.push(Classified {
            path,
            name,
            bytes: meta.len(),
            sniffed,
            sha1,
        });
    }
    (ready, unsupported)
}

fn copy_one(
    game: &Path,
    instance_loader: Option<LoaderKind>,
    path: &Path,
    name: &str,
    sniffed: Sniffed,
    report: &mut ContentDropReport,
) -> LauncherResult<()> {
    let folder = match sniffed.kind {
        Kind::Mod => "mods",
        Kind::ShaderPack => "shaderpacks",
        Kind::ResourcePack => "resourcepacks",
        _ => {
            report.unsupported.push(name.to_owned());
            return Ok(());
        }
    };
    let target = crate::opened::put_in_game(game, folder, path, name)?;
    let final_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_owned());
    if sniffed.kind == Kind::Mod
        && sniffed
            .loader
            .is_some_and(|l: Loader| !l.matches_instance(instance_loader))
    {
        report.wrong_loader.push(final_name.clone());
    }
    report.added.push(final_name);
    Ok(())
}

/// Commits previously staged dropped files after the player confirms `ModSafetyDialog`.
pub(crate) fn apply_staged_drop(
    game: &Path,
    instance_loader: Option<LoaderKind>,
    files: &[StagedDropFile],
    mut report: ContentDropReport,
) -> LauncherResult<ContentDropReport> {
    report.pending = None;
    for file in files {
        copy_one(
            game,
            instance_loader,
            &file.path,
            &file.name,
            file.sniffed,
            &mut report,
        )?;
    }
    Ok(report)
}

#[cfg(test)]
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
        if file.sniffed.kind == Kind::Mod && harmful.contains(&file.sha1) {
            report.blocked.push(file.name.clone());
            continue;
        }
        copy_one(
            game,
            instance_loader,
            &file.path,
            &file.name,
            file.sniffed,
            &mut report,
        )?;
    }
    Ok(report)
}

/// Copies regular files from the last desktop drop into the installation's
/// `mods/`, `resourcepacks/`, or `shaderpacks/` folder based on their content.
/// Safe files are copied immediately; unverified or structurally risky files are staged
/// and returned in `report.pending` for confirmation via `ModSafetyDialog`.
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

    let mods_state = mods(&app);
    let needs_harmful = classified.iter().any(|c| c.sniffed.kind == Kind::Mod);
    let harmful = if needs_harmful {
        mods_state.harmful().await.map_err(|_| {
            LauncherError::new(
                ErrorCode::ServiceUnavailable,
                "Couldn’t check the catalog to see if this mod is safe. Try again when you’re online.",
            )
        })?
    } else {
        std::sync::Arc::new(HashSet::new())
    };

    // Best-effort catalog lookup so clean catalog mods skip the "Not from catalog" prompt.
    let mod_hashes: Vec<String> = classified
        .iter()
        .filter(|c| c.sniffed.kind == Kind::Mod)
        .map(|c| c.sha1.clone())
        .collect();
    let known_in_catalog: HashSet<String> = if !mod_hashes.is_empty() {
        mods_state
            .client
            .lookup(&mod_hashes)
            .await
            .ok()
            .into_iter()
            .flatten()
            .filter(crate::mods::Found::vouched)
            .map(|found| found.hash)
            .collect()
    } else {
        HashSet::new()
    };
    let unseen = mod_hashes
        .iter()
        .filter(|h| !known_in_catalog.contains(*h) && !harmful.contains(*h))
        .cloned();
    crate::mods::look_for(&mods_state.client, unseen).await;

    let sandbox_on = {
        let state = app.state::<AppState>();
        let instance = state.require_instance(instance_id)?;
        state.activity().ensure_instance_idle(instance_id)?;
        // Switched on where it cannot close anything in counts as off: the question
        // "Not from catalog" stays.
        instance.sandbox.on && crate::sandbox::support() != crate::sandbox::Support::None
    };

    // Evaluate all dropped files through the unified safety gate off the async runtime.
    let harmful_for_eval = std::sync::Arc::clone(&harmful);
    let evaluated: Vec<(Classified, SafetyFileReport)> =
        tauri::async_runtime::spawn_blocking(move || {
            classified
                .into_iter()
                .map(|item| {
                    let is_mod = item.sniffed.kind == Kind::Mod;
                    let in_catalog = is_mod && known_in_catalog.contains(&item.sha1);
                    let verdict = evaluate_file(
                        &item.path,
                        &item.name,
                        item.bytes,
                        &item.sha1,
                        is_mod,
                        &harmful_for_eval,
                        in_catalog,
                        sandbox_on,
                    );
                    (item, verdict)
                })
                .collect()
        })
        .await
        .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?;

    let mut safe_items = Vec::new();
    let mut staged_items = Vec::new();
    let mut staged_reports = Vec::new();
    let mut blocked_reports = Vec::new();
    let mut blocked_names = Vec::new();

    for (item, verdict) in evaluated {
        match verdict.level {
            SafetyLevel::Safe => safe_items.push(item),
            SafetyLevel::Blocked => {
                blocked_names.push(item.name);
                blocked_reports.push(verdict);
            }
            SafetyLevel::Unverified | SafetyLevel::StructuralRisk => {
                staged_items.push(StagedDropFile {
                    path: item.path,
                    name: item.name,
                    sniffed: item.sniffed,
                    sha1: item.sha1,
                });
                staged_reports.push(verdict);
            }
        }
    }

    let _claim = mods_state.content.claim(instance_id)?;
    let (mut report, instance_loader) = blocking(app.clone(), move |state: &AppState| {
        let root = state.require_data_root()?;
        let instance = state.require_instance(instance_id)?;
        let instance_loader = instance.loader.as_ref().map(|l| l.kind);
        state.activity().ensure_instance_idle(instance_id)?;
        let game = root.game_dir(instance_id);
        let mut report = ContentDropReport {
            unsupported,
            blocked: blocked_names,
            ..ContentDropReport::default()
        };
        for item in &safe_items {
            copy_one(
                &game,
                instance_loader,
                &item.path,
                &item.name,
                item.sniffed,
                &mut report,
            )?;
        }
        if !report.added.is_empty() {
            state
                .console()
                .info("Dropped files: content was added to an installation");
        }
        Ok((report, instance_loader))
    })
    .await?;

    if !staged_items.is_empty() {
        let partial = report.clone();
        let token = mods_state.safety.stage(StagedBatch::ContentDrop {
            instance_id,
            instance_loader,
            files: staged_items,
            partial_report: partial,
        });
        report.pending = Some(SafetyPrompt::new(token, instance_id, staged_reports));
    } else if !blocked_reports.is_empty() && report.added.is_empty() {
        // Every dropped file was blocked: surface the unified Blocked modal as well.
        report.pending = Some(SafetyPrompt::new(
            String::new(),
            instance_id,
            blocked_reports,
        ));
    }

    Ok(report)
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
