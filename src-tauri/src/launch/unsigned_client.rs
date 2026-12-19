//! The game's jar without Mojang's signature, for Java's class cache on a phone
//! (`GameCds.kt`). Java leaves the classes of a signed jar
//! out of a class archive, and Mojang signs the client jar, so most of what the game loads
//! would never be cached. The copy keeps every entry byte for byte (copied raw, not packed
//! again) except the signature's files and the manifest's entry digests, beside the jar in its own `shared/clients/<sha1>`
//! folder, which goes with it.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

/// The copy's name in the client's folder. A new name when what the copy holds
/// changes, so a copy made the old way is made again.
pub const FILE: &str = "unsigned-2.jar";
/// The copy before its manifest was cut (beta builds only, never a stable one): removed
/// when the new copy is made. Goes in the release after 1.2.4.
const OLD_FILE: &str = "unsigned.jar";
/// More entries than any client jar has: a jar past it is not copied.
const MAX_ENTRIES: usize = 200_000;

/// Puts the unsigned copy of the client jar in `classpath` in its place: the jar in a
/// folder of `clients` (`<data>/shared/clients`) named by a SHA-1, made the first time.
/// Says whether it did; a jar with no signature stays as it is.
pub fn swap(classpath: &mut [String], clients: &Path) -> io::Result<bool> {
    for entry in classpath.iter_mut() {
        let jar = Path::new(entry.as_str());
        let Some(folder) = jar.parent() else { continue };
        let named = folder
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.len() == 40 && n.bytes().all(|b| b.is_ascii_hexdigit()));
        if jar.file_name() != Some("client.jar".as_ref())
            || folder.parent() != Some(clients)
            || !named
        {
            continue;
        }
        let copy = folder.join(FILE);
        if !copy.is_file() {
            let _ = std::fs::remove_file(folder.join(OLD_FILE));
            if !unsigned_copy(jar, &copy)? {
                return Ok(false);
            }
        }
        *entry = copy.to_string_lossy().into_owned();
        return Ok(true);
    }
    Ok(false)
}

/// A signature's file: `META-INF/<name>.SF`, `.RSA`, `.DSA` or `.EC`.
fn signature_file(name: &str) -> bool {
    let Some(file) = name.strip_prefix("META-INF/") else {
        return false;
    };
    let upper = file.to_ascii_uppercase();
    !file.contains('/')
        && [".SF", ".RSA", ".DSA", ".EC"]
            .iter()
            .any(|end| upper.ends_with(end))
}

/// The jar's manifest: Mojang's names every entry with its digest (1.8 MB for 1.21.4),
/// and Java reads the whole of it again for each class path entry of a dump in a way that
/// took a phone four minutes. The copy keeps only its main section.
const MANIFEST: &str = "META-INF/MANIFEST.MF";
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;

/// A manifest's main section: up to its first empty line, which ends it.
fn main_section(text: &[u8]) -> &[u8] {
    let mut at = 0;
    for line in text.split_inclusive(|b| *b == b'\n') {
        if line == b"\n" || line == b"\r\n" {
            return &text[..at + line.len()];
        }
        at += line.len();
    }
    text
}

/// Writes `jar` without its signature's files and its entries' digests to `copy`, through a `.part` file; false
/// when `jar` carries no signature (nothing written).
fn unsigned_copy(jar: &Path, copy: &Path) -> io::Result<bool> {
    let bad = |_| io::Error::new(io::ErrorKind::InvalidData, "not a jar");
    let mut archive = zip::ZipArchive::new(BufReader::new(File::open(jar)?)).map_err(bad)?;
    if archive.len() > MAX_ENTRIES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "too many entries",
        ));
    }
    if !archive
        .file_names()
        .filter_map(Result::ok)
        .any(|name| signature_file(&name))
    {
        return Ok(false);
    }
    let part = copy.with_extension("jar.part");
    let written = (|| {
        let mut out = zip::ZipWriter::new(BufWriter::new(File::create(&part)?));
        for i in 0..archive.len() {
            let name = archive
                .by_index_raw(i)
                .map_err(bad)?
                .name()
                .map_err(bad)?
                .into_owned();
            if signature_file(&name) {
                continue;
            }
            if name == MANIFEST {
                let mut file = archive.by_index(i).map_err(bad)?;
                if file.size() > MAX_MANIFEST {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "manifest too long",
                    ));
                }
                let mut text = Vec::new();
                file.read_to_end(&mut text)?;
                out.start_file(MANIFEST, zip::write::SimpleFileOptions::default())
                    .map_err(bad)?;
                out.write_all(main_section(&text))?;
                continue;
            }
            out.raw_copy_file(archive.by_index_raw(i).map_err(bad)?)
                .map_err(bad)?;
        }
        let mut file = out.finish().map_err(bad)?;
        file.flush()?;
        file.get_ref().sync_all()
    })();
    match written.and_then(|()| std::fs::rename(&part, copy)) {
        Ok(()) => Ok(true),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use zip::write::SimpleFileOptions;

    const SIGNED_MANIFEST: &str = "Manifest-Version: 1.0\r\nMain-Class: net.minecraft.client.main.Main\r\n\r\nName: a.class\r\nSHA-256-Digest: AAAA\r\n\r\n";

    fn jar(path: &Path, names: &[&str]) {
        let mut out = zip::ZipWriter::new(File::create(path).unwrap());
        for name in names {
            out.start_file(*name, SimpleFileOptions::default()).unwrap();
            if *name == MANIFEST {
                out.write_all(SIGNED_MANIFEST.as_bytes()).unwrap();
            } else {
                out.write_all(format!("bytes of {name}").as_bytes())
                    .unwrap();
            }
        }
        out.finish().unwrap();
    }

    fn names(path: &Path) -> Vec<String> {
        let archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
        archive
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect()
    }

    const SHA1: &str = "30c73b1c5da787909b2f73340419fdf13b9def88";

    #[test]
    fn the_signed_client_jar_gives_way_to_its_unsigned_copy() {
        let temp = tempfile::tempdir().unwrap();
        let clients = temp.path().join("shared/clients");
        let folder = clients.join(SHA1);
        std::fs::create_dir_all(&folder).unwrap();
        let client = folder.join("client.jar");
        jar(
            &client,
            &[
                "META-INF/MANIFEST.MF",
                "META-INF/MOJANGCS.SF",
                "META-INF/MOJANGCS.RSA",
                "META-INF/services/x.Provider",
                "net/minecraft/client/main/Main.class",
            ],
        );
        let library = temp.path().join("lib.jar");
        let mut classpath = vec![
            library.to_string_lossy().into_owned(),
            client.to_string_lossy().into_owned(),
        ];
        assert!(swap(&mut classpath, &clients).unwrap());
        let copy = folder.join(FILE);
        assert_eq!(classpath[1], copy.to_string_lossy());
        assert_eq!(classpath[0], library.to_string_lossy());
        assert_eq!(
            names(&copy),
            [
                "META-INF/MANIFEST.MF",
                "META-INF/services/x.Provider",
                "net/minecraft/client/main/Main.class"
            ]
        );
        let mut text = String::new();
        zip::ZipArchive::new(File::open(&copy).unwrap())
            .unwrap()
            .by_name("net/minecraft/client/main/Main.class")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "bytes of net/minecraft/client/main/Main.class");
        let mut manifest = String::new();
        zip::ZipArchive::new(File::open(&copy).unwrap())
            .unwrap()
            .by_name(MANIFEST)
            .unwrap()
            .read_to_string(&mut manifest)
            .unwrap();
        assert_eq!(
            manifest,
            "Manifest-Version: 1.0\r\nMain-Class: net.minecraft.client.main.Main\r\n\r\n"
        );
        assert!(!folder.join(format!("{FILE}.part")).exists());
        // The next game takes the copy already made, as it is.
        let made = std::fs::metadata(&copy).unwrap().modified().unwrap();
        let mut again = vec![client.to_string_lossy().into_owned()];
        assert!(swap(&mut again, &clients).unwrap());
        assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), made);
    }

    #[test]
    fn an_unsigned_jar_or_one_elsewhere_stays() {
        let temp = tempfile::tempdir().unwrap();
        let clients = temp.path().join("shared/clients");
        let folder = clients.join(SHA1);
        std::fs::create_dir_all(&folder).unwrap();
        let client = folder.join("client.jar");
        jar(&client, &["META-INF/MANIFEST.MF", "a.class"]);
        let mut classpath = vec![client.to_string_lossy().into_owned()];
        assert!(!swap(&mut classpath, &clients).unwrap());
        assert_eq!(classpath[0], client.to_string_lossy());
        assert!(!folder.join(FILE).exists());
        // A signed jar outside a client's folder, or under another name.
        let other = clients.join("jarmods");
        std::fs::create_dir_all(&other).unwrap();
        for path in [other.join("client.jar"), folder.join("other.jar")] {
            jar(&path, &["META-INF/A.SF", "a.class"]);
            let mut classpath = vec![path.to_string_lossy().into_owned()];
            assert!(!swap(&mut classpath, &clients).unwrap());
            assert_eq!(classpath[0], path.to_string_lossy());
        }
    }

    #[test]
    fn the_manifest_keeps_its_main_section() {
        assert_eq!(main_section(b"A: 1\nB: 2\n\nName: x\n"), b"A: 1\nB: 2\n\n");
        assert_eq!(main_section(b"A: 1\r\n"), b"A: 1\r\n");
        assert_eq!(main_section(b""), b"");
    }

    #[test]
    fn only_the_signature_s_own_files_go() {
        assert!(signature_file("META-INF/MOJANGCS.SF"));
        assert!(signature_file("META-INF/a.rsa"));
        assert!(signature_file("META-INF/X.EC"));
        assert!(!signature_file("META-INF/MANIFEST.MF"));
        assert!(!signature_file("META-INF/versions/9/A.SF"));
        assert!(!signature_file("A.SF"));
    }
}
