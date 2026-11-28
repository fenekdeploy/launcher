//! Jar mods (stage 5): archives laid over the game's client jar, the way mods
//! were put into `minecraft.jar` before loaders existed. Forge 1.1 to 1.5.2 is one.
//!
//! The game's jar is never changed. The launcher builds a new jar from it and the
//! archives in their order: an entry of a later archive replaces the same entry of an
//! earlier one, and every `META-INF/` is left out, since the game's signature would no
//! longer match its classes. The new jar's bytes depend only on its parts (entries
//! stored uncompressed, with one fixed time), so Repair rebuilds the same file offline
//! and checks it against the SHA-1 recorded when it was first built.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufReader, BufWriter, Read as _, Write as _};
use std::path::{Path, PathBuf};

use sha1::Digest as _;

use crate::download::resolve_managed_path;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::descriptor::validate_relative_path;
use crate::install::plan::JarModsPlan;
use crate::storage::paths::{DataRoot, Sha1};

/// Bound for the entries of one built jar.
pub const MAX_ENTRIES: usize = 65_536;
/// Bound for one entry, unpacked.
pub const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
/// Bound for all entries of one built jar, unpacked.
pub const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
/// Bound for the archives laid over one game.
pub const MAX_PARTS: usize = 64;

fn unsafe_archive() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsafeArchive,
        "A jar mod has an unsafe or very large file in it. Remove it from the installation.",
    )
}

fn storage(e: &io::Error) -> LauncherError {
    LauncherError::from_io(e, "Building the game jar with its jar mods")
}

/// Where the built jar lives: named after the SHA-1s of its parts in order, so two
/// installations with the same parts share one file.
pub fn built_path(parts: &[&Sha1], profile_id: &str) -> String {
    let mut hasher = sha1::Sha1::new();
    for sha1 in parts {
        hasher.update(sha1.as_str().as_bytes());
        hasher.update(b"\n");
    }
    format!(
        "shared/clients/jarmods/{}/{profile_id}.jar",
        hex::encode(hasher.finalize())
    )
}

/// The entry name to keep, or `None` for one that is left out (`META-INF/`). An
/// unsafe name stops the build.
pub(crate) fn kept_name(name: &str) -> LauncherResult<Option<String>> {
    let trimmed = name.strip_suffix('/').unwrap_or(name);
    validate_relative_path(trimmed).map_err(|_| unsafe_archive())?;
    let first = trimmed.split('/').next().unwrap_or_default();
    if first.eq_ignore_ascii_case("META-INF") {
        return Ok(None);
    }
    Ok(Some(name.to_owned()))
}

/// Builds `dest` from `parts` (the game's jar first) and returns its SHA-1 and size.
/// The file appears whole or not at all.
pub fn build(parts: &[PathBuf], dest: &Path) -> LauncherResult<(Sha1, u64)> {
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return Err(unsafe_archive());
    }
    let mut archives = Vec::with_capacity(parts.len());
    for part in parts {
        let file = fs::File::open(part).map_err(|e| storage(&e))?;
        archives.push(zip::ZipArchive::new(BufReader::new(file)).map_err(|_| unsafe_archive())?);
    }
    // Each name in the order it first appears, taken from the last archive that has it.
    let mut order: Vec<String> = Vec::new();
    let mut source: HashMap<String, (usize, usize)> = HashMap::new();
    for (part, archive) in archives.iter_mut().enumerate() {
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).map_err(|_| unsafe_archive())?;
            let raw = entry.name().map_err(|_| unsafe_archive())?;
            let Some(name) = kept_name(&raw)? else {
                continue;
            };
            if source.insert(name.clone(), (part, index)).is_none() {
                order.push(name);
                if order.len() > MAX_ENTRIES {
                    return Err(unsafe_archive());
                }
            }
        }
    }

    let parent = dest
        .parent()
        .ok_or_else(|| LauncherError::internal("Couldn’t write the game jar."))?;
    fs::create_dir_all(parent).map_err(|e| storage(&e))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let temp = parent.join(format!(".build-{}-{nanos}.part", std::process::id()));
    let built = match write(&mut archives, &order, &source, &temp) {
        Ok(built) => built,
        Err(error) => {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
    };
    // Another installation with the same parts may be running this very file (a
    // file in use cannot be replaced on Windows): the same bytes stay.
    if file_sha1(dest).is_ok_and(|existing| existing == built) {
        let _ = fs::remove_file(&temp);
        return Ok(built);
    }
    if let Err(e) = fs::rename(&temp, dest) {
        let _ = fs::remove_file(&temp);
        return Err(storage(&e));
    }
    Ok(built)
}

pub(crate) fn file_sha1(path: &Path) -> io::Result<(Sha1, u64)> {
    let mut file = fs::File::open(path)?;
    let mut hasher = sha1::Sha1::new();
    let mut buffer = vec![0u8; 1 << 16];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    let sha1 =
        Sha1::parse(&hex::encode(hasher.finalize())).map_err(|_| io::Error::other("sha1"))?;
    Ok((sha1, size))
}

/// Builds a plan's jar from its downloaded parts and returns it as the file the
/// install lock records (Repair rebuilds it and compares).
pub fn build_planned(
    root: &DataRoot,
    plan: &JarModsPlan,
) -> LauncherResult<crate::storage::models::LockedArtifact> {
    let parts = plan
        .parts
        .iter()
        .map(|part| resolve_managed_path(root, part))
        .collect::<LauncherResult<Vec<_>>>()?;
    let dest = resolve_managed_path(root, &plan.path)?;
    let (sha1, size) = build(&parts, &dest)?;
    Ok(crate::storage::models::LockedArtifact {
        role: crate::storage::models::ArtifactRole::Client,
        path: plan.path.clone(),
        size,
        algorithm: crate::storage::models::HashAlgorithm::Sha1,
        digest: sha1.to_string(),
        url: String::new(),
        provenance: Some("game jar with jar mods".to_owned()),
    })
}

fn write(
    archives: &mut [zip::ZipArchive<BufReader<fs::File>>],
    order: &[String],
    source: &HashMap<String, (usize, usize)>,
    temp: &Path,
) -> LauncherResult<(Sha1, u64)> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temp)
        .map_err(|e| storage(&e))?;
    let mut writer = zip::ZipWriter::new(BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default())
        .system(zip::System::Unix);
    let mut total = 0u64;
    let mut buffer = Vec::new();
    for name in order {
        let (part, index) = source[name];
        let mut entry = archives[part]
            .by_index(index)
            .map_err(|_| unsafe_archive())?;
        if entry.is_dir() {
            writer
                .add_directory(name.trim_end_matches('/'), options.unix_permissions(0o755))
                .map_err(|_| LauncherError::internal("Couldn’t write the game jar."))?;
            continue;
        }
        buffer.clear();
        let read = (&mut entry)
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut buffer)
            .map_err(|_| unsafe_archive())? as u64;
        total = total.saturating_add(read);
        if read > MAX_ENTRY_BYTES || total > MAX_TOTAL_BYTES {
            return Err(unsafe_archive());
        }
        writer
            .start_file(name.as_str(), options.unix_permissions(0o644))
            .map_err(|_| LauncherError::internal("Couldn’t write the game jar."))?;
        writer.write_all(&buffer).map_err(|e| storage(&e))?;
    }
    let mut out = writer
        .finish()
        .map_err(|_| LauncherError::internal("Couldn’t write the game jar."))?;
    out.flush().map_err(|e| storage(&e))?;
    let file = out.into_inner().map_err(|e| storage(e.error()))?;
    file.sync_all().map_err(|e| storage(&e))?;
    drop(file);
    file_sha1(temp).map_err(|e| storage(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = dir.join(name);
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (entry, body) in entries {
            if entry.ends_with('/') {
                zip.add_directory(*entry, zip::write::SimpleFileOptions::default())
                    .unwrap();
            } else {
                zip.start_file(*entry, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(body).unwrap();
            }
        }
        zip.finish().unwrap();
        path
    }

    fn entries(path: &Path) -> Vec<(String, Vec<u8>)> {
        let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index(i).unwrap();
                let mut body = Vec::new();
                entry.read_to_end(&mut body).unwrap();
                (entry.name().unwrap().into_owned(), body)
            })
            .collect()
    }

    #[test]
    fn later_archives_replace_entries_and_meta_inf_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let game = archive(
            dir.path(),
            "game.jar",
            &[
                ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n"),
                ("META-INF/MOJANG_C.SF", b"signature"),
                ("net/", b""),
                ("a.class", b"game a"),
                ("b.class", b"game b"),
            ],
        );
        let forge = archive(
            dir.path(),
            "forge.zip",
            &[
                ("b.class", b"forge b"),
                ("meta-inf/forge.sf", b"other signature"),
                ("cpw/fml.class", b"fml"),
            ],
        );
        let dest = dir.path().join("out").join("built.jar");
        let (sha1, size) = build(&[game.clone(), forge.clone()], &dest).unwrap();
        assert_eq!(
            entries(&dest),
            vec![
                ("net/".to_owned(), Vec::new()),
                ("a.class".to_owned(), b"game a".to_vec()),
                ("b.class".to_owned(), b"forge b".to_vec()),
                ("cpw/fml.class".to_owned(), b"fml".to_vec()),
            ]
        );
        assert_eq!(fs::metadata(&dest).unwrap().len(), size);
        // The same parts give the same bytes, on every system (Repair checks them).
        let again = dir.path().join("again.jar");
        assert_eq!(build(&[game, forge], &again).unwrap(), (sha1.clone(), size));
        assert_eq!(fs::read(&dest).unwrap(), fs::read(&again).unwrap());
        assert_eq!(sha1.as_str(), "8c9b0c97477de96c14ba73c7b3474239fa7592d2");
        // Nothing is left beside the jar.
        assert_eq!(fs::read_dir(dest.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn unsafe_entries_stop_the_build() {
        let dir = tempfile::tempdir().unwrap();
        let game = archive(dir.path(), "game.jar", &[("a.class", b"a")]);
        for bad in [
            "../evil.class",
            "/abs.class",
            "a\\b.class",
            "c:/x.class",
            "a//b",
        ] {
            let mut zip =
                zip::ZipWriter::new(fs::File::create(dir.path().join("bad.zip")).unwrap());
            zip.start_file(bad, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"x").unwrap();
            zip.finish().unwrap();
            let dest = dir.path().join("out.jar");
            let error = build(&[game.clone(), dir.path().join("bad.zip")], &dest).unwrap_err();
            assert_eq!(error.code, ErrorCode::UnsafeArchive, "{bad}");
            assert!(!dest.exists());
        }
        // Junk instead of an archive, and no parts at all.
        fs::write(dir.path().join("junk.zip"), b"not a zip").unwrap();
        let dest = dir.path().join("out.jar");
        assert_eq!(
            build(&[game, dir.path().join("junk.zip")], &dest)
                .unwrap_err()
                .code,
            ErrorCode::UnsafeArchive
        );
        assert_eq!(
            build(&[], &dest).unwrap_err().code,
            ErrorCode::UnsafeArchive
        );
        assert!(!dest.exists());
    }

    #[test]
    fn an_entry_too_large_stops_the_build() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        zip.start_file(
            "big.bin",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        let chunk = vec![0u8; 1024 * 1024];
        for _ in 0..=MAX_ENTRY_BYTES / (1024 * 1024) {
            zip.write_all(&chunk).unwrap();
        }
        zip.finish().unwrap();
        let dest = dir.path().join("out.jar");
        assert_eq!(
            build(&[path], &dest).unwrap_err().code,
            ErrorCode::UnsafeArchive
        );
        assert!(!dest.exists());
    }

    #[test]
    fn the_built_jar_is_named_after_its_parts_in_order() {
        let a = Sha1::parse(&"a".repeat(40)).unwrap();
        let b = Sha1::parse(&"b".repeat(40)).unwrap();
        let ab = built_path(&[&a, &b], "1.5.2-Forge7.8.1.738");
        assert!(ab.starts_with("shared/clients/jarmods/"));
        assert!(ab.ends_with("/1.5.2-Forge7.8.1.738.jar"));
        assert_ne!(ab, built_path(&[&b, &a], "1.5.2-Forge7.8.1.738"));
        assert_eq!(ab, built_path(&[&a, &b], "1.5.2-Forge7.8.1.738"));
    }
}
