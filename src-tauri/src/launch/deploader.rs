//! FalsePatternLib's dependency loader, which GTNH Lib carries: before a
//! lwjgl3ify installation starts, the lists it would read in the installation's mods
//! (`META-INF/<name>.json` with `"identifier": "falsepatternlib_dependencies"`) may
//! name only the libraries the launcher pinned and laid out. The game would refuse
//! anything else anyway, since the launcher turns the loader's downloads off; this
//! says so in plain words, before the game starts, instead of a Java error.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use serde_json::Value;

use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// Jars looked through in each folder.
const MAX_JARS: usize = 2_000;
/// The largest jar opened.
const MAX_JAR: u64 = 1024 * 1024 * 1024;
/// Entries of one jar looked through.
const MAX_ENTRIES: usize = 50_000;
/// The largest list read; GTNH Lib's are under 1 KB.
const MAX_LIST: u64 = 64 * 1024;
/// Lists read in one jar.
const MAX_LISTS: usize = 16;
/// Requests read in one list.
const MAX_REQUESTS: usize = 256;

/// The first request in the installation's mods that names a library the launcher
/// did not pin, as the start's error: the mod's file name and the library.
pub fn check(game_dir: &Path, java_major: u16) -> LauncherResult<()> {
    let libraries = crate::loader::lwjgl3ify::loader_libraries();
    let pinned: Vec<&str> = libraries.iter().map(|l| l.name.as_str()).collect();
    let mods = game_dir.join("mods");
    for folder in [mods.clone(), mods.join("1.7.10")] {
        if !fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten().take(MAX_JARS) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            // A plain file of a jar's size: a giant or odd one is not opened.
            if !name.to_ascii_lowercase().ends_with(".jar")
                || !entry.file_type().is_ok_and(|t| t.is_file())
                || entry.metadata().map_or(true, |m| m.len() > MAX_JAR)
            {
                continue;
            }
            if let Some(library) = requests(&entry.path(), java_major)
                .into_iter()
                .find(|r| !pinned.contains(&r.as_str()))
            {
                return Err(LauncherError::templated(
                    ErrorCode::InvalidInput,
                    "The mod {mod} needs the library {library}, which the launcher doesn’t have for lwjgl3ify. Remove {mod} from the mods folder, or turn off \"New Java 25 (lwjgl3ify)\" in the installation’s settings.",
                    crate::error::params([
                        ("mod", shown(&name).into()),
                        ("library", shown(&library).into()),
                    ]),
                ));
            }
        }
    }
    Ok(())
}

/// What a jar's lists ask the loader for on this Java, outside a development
/// environment: libraries and mods, as `group:artifact:version[:classifier]`. A jar
/// that cannot be read asks for nothing here (the game itself then decides).
fn requests(jar: &Path, java_major: u16) -> Vec<String> {
    let Ok(file) = fs::File::open(jar) else {
        return Vec::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut lists = 0;
    for index in 0..archive.len().min(MAX_ENTRIES) {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        let Ok(name) = entry.name().map(|n| n.into_owned()) else {
            continue;
        };
        let Some(stem) = name
            .strip_prefix("META-INF/")
            .and_then(|rest| rest.strip_suffix(".json"))
        else {
            continue;
        };
        if stem.is_empty()
            || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || entry.size() > MAX_LIST
        {
            continue;
        }
        lists += 1;
        if lists > MAX_LISTS {
            break;
        }
        let mut text = Vec::new();
        if entry
            .by_ref()
            .take(MAX_LIST + 1)
            .read_to_end(&mut text)
            .is_err()
            || text.len() as u64 > MAX_LIST
        {
            continue;
        }
        let Ok(list) = serde_json::from_slice::<Value>(&text) else {
            continue;
        };
        found.extend(list_requests(&list, java_major));
    }
    found
}

/// The requests of one list, as the loader reads it: lists for another Java are
/// skipped; `always` and `obf` scopes, client and common sides, of both
/// `dependencies` and `modDependencies`.
fn list_requests(list: &Value, java_major: u16) -> Vec<String> {
    if list["identifier"].as_str() != Some("falsepatternlib_dependencies") {
        return Vec::new();
    }
    let java = i64::from(java_major);
    if list["minJava"].as_i64().is_some_and(|min| min > java)
        || list["maxJava"].as_i64().is_some_and(|max| max < java)
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for group in ["dependencies", "modDependencies"] {
        for scope in ["always", "obf"] {
            for side in ["common", "client"] {
                for item in list[group][scope][side]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(MAX_REQUESTS)
                {
                    let artifact = item
                        .as_str()
                        .or_else(|| item["artifact"].as_str())
                        .unwrap_or("?");
                    out.push(artifact.to_owned());
                }
            }
        }
    }
    out
}

/// A name from a mod, shown in the error: printable, without direction marks or
/// invisible characters, so that two names cannot look alike, and at most 100
/// characters.
fn shown(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{00ad}'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2060}'..='\u{2069}'
                        | '\u{feff}'
                )
        })
        .take(100)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use serde_json::json;

    use super::*;

    fn jar(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    fn list(deps: Value) -> Vec<u8> {
        let mut list = json!({ "identifier": "falsepatternlib_dependencies" });
        for (key, value) in deps.as_object().unwrap() {
            list[key] = value.clone();
        }
        list.to_string().into_bytes()
    }

    #[test]
    fn gtnh_lib_s_own_lists_name_only_pinned_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        let pinned = |n: &str| json!({ "always": { "common": [n] } });
        jar(
            &mods.join("GTNHLib-0.12.4.jar"),
            &[
                (
                    "META-INF/gtnhlib_deps.json",
                    list(json!({ "dependencies": {
                        "always": { "common": [
                            "it.unimi.dsi:fastutil:8.5.18",
                            "org.joml:joml:1.10.8",
                            "com.mojang:brigadier:1.0.18",
                        ], "client": [], "server": [] }
                    }})),
                ),
                (
                    "META-INF/gtnhlib_deps17.json",
                    list(json!({ "minJava": 17, "dependencies": pinned(
                        "xyz.wagyourtail.jvmdowngrader:jvmdowngrader-java-api:1.3.5:downgraded-17"
                    )})),
                ),
                (
                    "META-INF/gtnhlib_deps8.json",
                    list(json!({ "maxJava": 16, "dependencies": pinned(
                        "xyz.wagyourtail.jvmdowngrader:jvmdowngrader-java-api:1.3.5:downgraded-8"
                    )})),
                ),
                ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n".to_vec()),
            ],
        );
        check(dir.path(), 25).unwrap();
        // On Java 8 its other list asks for a build the launcher does not keep.
        assert!(check(dir.path(), 8).is_err());
    }

    #[test]
    fn a_mod_asking_for_another_library_is_named_before_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mods/1.7.10");
        fs::create_dir_all(&folder).unwrap();
        jar(
            &folder.join("Other\u{202e}\u{200b}\u{feff}\u{ad}Mod.jar"),
            &[(
                "META-INF/other.json",
                list(json!({ "modDependencies": { "obf": { "client": [
                    { "modid": "x", "artifact": "com.example:payload:1.0" }
                ] } } })),
            )],
        );
        let error = check(dir.path(), 25).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert!(error.message.contains("OtherMod.jar"), "{}", error.message);
        assert!(error.message.contains("com.example:payload:1.0"));
        for hidden in ['\u{202e}', '\u{200b}', '\u{feff}', '\u{ad}'] {
            assert!(!error.message.contains(hidden));
        }
    }

    #[test]
    fn other_files_and_junk_ask_for_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        let other = list(json!({ "dependencies": { "always": { "common": ["a:b:1"] } } }));
        // Not the loader's list, a dev-only scope, a server side, a list in a
        // subfolder or outside META-INF, an oversized list, junk and a non-jar.
        jar(
            &mods.join("a.jar"),
            &[
                (
                    "META-INF/mods.json",
                    json!({ "identifier": "other", "dependencies": {} })
                        .to_string()
                        .into_bytes(),
                ),
                (
                    "META-INF/dev.json",
                    list(json!({ "dependencies": { "dev": { "common": ["a:b:1"] } } })),
                ),
                (
                    "META-INF/server.json",
                    list(json!({ "dependencies": { "always": { "server": ["a:b:1"] } } })),
                ),
                ("META-INF/sub/x.json", other.clone()),
                ("x.json", other.clone()),
                ("META-INF/big.json", [b' '; 70 * 1024].to_vec()),
                ("META-INF/junk.json", b"{ not json".to_vec()),
            ],
        );
        fs::write(mods.join("broken.jar"), b"not a zip").unwrap();
        fs::write(mods.join("list.json"), &other).unwrap();
        check(dir.path(), 25).unwrap();
        // A jar that is a link is not read.
        #[cfg(unix)]
        {
            let elsewhere = dir.path().join("elsewhere.jar");
            jar(&elsewhere, &[("META-INF/x.json", other)]);
            std::os::unix::fs::symlink(&elsewhere, mods.join("linked.jar")).unwrap();
            check(dir.path(), 25).unwrap();
        }
        // No mods folder at all.
        check(&dir.path().join("none"), 25).unwrap();
    }
}
