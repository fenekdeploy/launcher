//! Games on desktop Linux on ARM (64-bit): Raspberry Pi OS, Asahi Linux and the
//! arm64 builds of other distributions.
//!
//! Mojang publishes no Linux ARM natives and no Java for it. The Java comes from
//! Adoptium ([`crate::runtime::adoptium`]); the natives from
//! `shared/linux-arm-natives.json`, built in and signed from the update server
//! (kind `linux-arm-natives`), written by `scripts/linux-arm-natives.mjs`:
//!
//! - `natives`: a library's Linux natives (a `natives-linux` jar, or the natives of an
//!   old-layout library) and the jars that stand in for them: LWJGL's own
//!   `natives-linux-arm64` builds of the same release, which LWJGL 3.3+ finds on the class
//!   path; for LWJGL 2 (up to 1.12.2), our own build of LWJGL 2.9.4 and OpenAL Soft
//!   (`build/lwjgl2-arm/build.sh`), unpacked into the natives folder as Mojang's are. An
//!   empty list: the game runs without them (Tracy, the narrator, controllers).
//! - `libraries`: LWJGL 3.1 and 3.2 (1.13 to 1.18) have no ARM natives; those games run
//!   with LWJGL 3.3.3, whose jar replaces theirs.
//! - `files`: every jar named, pinned by size and SHA-1 (and SHA-256, which the update
//!   server checks): LWJGL's from Maven Central under `org/lwjgl/`, ours
//!   (`to.fenek:lwjgl2-natives:<release>:natives-linux-arm64`) from the update server
//!   under `/linux-arm/<release>/`.
//!
//! A library with Linux natives the list does not name leaves the version unsupported
//! here.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::Value;

use super::descriptor::{Download, LibraryArtifact};
use super::rules::{MetaOs, RuleContext};
use crate::storage::paths::Sha1;

/// The list the launcher is built with.
const BUILT_IN: &str = include_str!("../../../shared/linux-arm-natives.json");
/// Where every listed file is.
pub const MAVEN: &str = "https://repo.maven.apache.org/maven2/";
/// Only LWJGL's own files.
const GROUP_PATH: &str = "org/lwjgl/";
/// Our LWJGL 2 build: `<OWN_NATIVES><release>:natives-linux-arm64`.
const OWN_NATIVES: &str = "to.fenek:lwjgl2-natives:";
/// Where the update server keeps it (`services/upd/src/linux_arm.rs`).
const OWN_URL: &str = "https://upd.lapi.sh/linux-arm/";
const OWN_FILE: &str = "lwjgl2-natives-linux-arm64.jar";
pub const MAX_FILES: usize = 256;
pub const MAX_ENTRIES: usize = 1024;
pub const MAX_STAND_INS: usize = 4;
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// The natives and libraries a game on Linux ARM runs with.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct List {
    files: BTreeMap<String, LibraryArtifact>,
    natives: BTreeMap<String, Vec<String>>,
    libraries: BTreeMap<String, String>,
}

impl List {
    /// The jars that stand in for a library's Linux natives, by their names; `None`
    /// when the list does not know the library.
    pub fn natives(&self, library: &str) -> Option<Vec<(&str, &LibraryArtifact)>> {
        let names = self.natives.get(library)?;
        Some(
            names
                .iter()
                .filter_map(|n| self.files.get_key_value(n))
                .map(|(n, jar)| (n.as_str(), jar))
                .collect(),
        )
    }

    /// The stand-ins for a library a mod loader brings in its own build (Legacy
    /// Fabric's and Babric's LWJGL 2, `…:2.9.4+legacyfabric.17:natives-linux`): those of
    /// the library itself, else those every version of the same `group:artifact` in the
    /// list shares; `None` when the list does not know it or its versions differ.
    pub fn natives_of_build(&self, library: &str) -> Option<Vec<(&str, &LibraryArtifact)>> {
        if let Some(found) = self.natives(library) {
            return Some(found);
        }
        let mut parts = library.split(':');
        let prefix = format!("{}:{}:", parts.next()?, parts.next()?);
        let mut shared: Option<&Vec<String>> = None;
        for (_, jars) in self
            .natives
            .range(prefix.clone()..)
            .take_while(|(name, _)| name.starts_with(&prefix))
        {
            match shared {
                Some(seen) if seen != jars => return None,
                _ => shared = Some(jars),
            }
        }
        Some(
            shared?
                .iter()
                .filter_map(|n| self.files.get_key_value(n))
                .map(|(n, jar)| (n.as_str(), jar))
                .collect(),
        )
    }

    /// The jar that replaces a library's own, with its name.
    pub fn library(&self, library: &str) -> Option<(&str, &LibraryArtifact)> {
        let name = self.libraries.get(library)?;
        self.files
            .get_key_value(name)
            .map(|(n, jar)| (n.as_str(), jar))
    }
}

/// Whether a stand-in is unpacked into the natives folder (our LWJGL 2 build) rather
/// than put on the class path (LWJGL 3's jars, which unpack themselves).
pub fn unpacked(name: &str) -> bool {
    name.starts_with(OWN_NATIVES)
}

/// Our build's release in its name, `2.9.4-1`, as the update server names it.
fn own_release(name: &str) -> Option<&str> {
    let release = name
        .strip_prefix(OWN_NATIVES)?
        .strip_suffix(":natives-linux-arm64")?;
    let (lwjgl, ours) = release.split_once('-')?;
    let digits = |p: &str, max: usize| {
        !p.is_empty() && p.len() <= max && p.bytes().all(|b| b.is_ascii_digit())
    };
    let parts: Vec<&str> = lwjgl.split('.').collect();
    (parts.len() == 3 && parts.iter().all(|p| digits(p, 3)) && digits(ours, 6)).then_some(release)
}

/// Whether games here need the list: Linux on ARM, but not a phone, whose app brings
/// its own natives.
pub fn applies(ctx: &RuleContext) -> bool {
    !crate::smooth::PHONE && ctx.os == MetaOs::Linux && ctx.arch == "arm64"
}

/// The list in use: the signed one when valid and current, else the built-in one.
pub fn current() -> List {
    if let Some(data) = crate::signed_data::current(crate::signed_data::LINUX_ARM_NATIVES)
        && let Some(list) = parse(&data)
    {
        return list;
    }
    static LIST: LazyLock<List> = LazyLock::new(|| {
        serde_json::from_str(BUILT_IN)
            .ok()
            .and_then(|v| parse(&v))
            .unwrap_or_default()
    });
    LIST.clone()
}

/// One part of a Maven name: letters, digits, `.`, `-` and `_`, not starting with a dot.
fn part_ok(part: &str) -> bool {
    (1..=64).contains(&part.len())
        && !part.starts_with('.')
        && !part.contains("..")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// A Maven name of 3 or 4 parts.
fn name_ok(name: &str) -> bool {
    let parts: Vec<&str> = name.split(':').collect();
    (3..=4).contains(&parts.len()) && parts.iter().all(|p| part_ok(p))
}

/// `group:artifact:version[:classifier]` as its path in a Maven tree.
pub fn maven_path(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split(':').collect();
    let (group, artifact, version, classifier) = match parts.as_slice() {
        [g, a, v] => (*g, *a, *v, None),
        [g, a, v, c] => (*g, *a, *v, Some(*c)),
        _ => return None,
    };
    let file = match classifier {
        Some(c) => format!("{artifact}-{version}-{c}.jar"),
        None => format!("{artifact}-{version}.jar"),
    };
    Some(format!(
        "{}/{artifact}/{version}/{file}",
        group.replace('.', "/")
    ))
}

fn hex_ok(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && !text.bytes().all(|b| b == b'0')
}

/// Reads a list strictly: anything unexpected refuses the whole list.
pub fn parse(value: &Value) -> Option<List> {
    let object = value.as_object()?;
    if object
        .keys()
        .any(|k| !["_comment", "files", "natives", "libraries"].contains(&k.as_str()))
    {
        return None;
    }
    let raw_files = object.get("files")?.as_object()?;
    let raw_natives = object.get("natives")?.as_object()?;
    let raw_libraries = object.get("libraries")?.as_object()?;
    if raw_files.is_empty()
        || raw_files.len() > MAX_FILES
        || raw_natives.len() > MAX_ENTRIES
        || raw_libraries.len() > MAX_ENTRIES
    {
        return None;
    }
    let mut files = BTreeMap::new();
    for (name, entry) in raw_files {
        let entry = entry.as_object()?;
        if entry.len() != 3 || !name_ok(name) {
            return None;
        }
        let size = entry.get("size")?.as_u64()?;
        let sha1 = entry.get("sha1")?.as_str()?;
        let sha256 = entry.get("sha256")?.as_str()?;
        let path = maven_path(name)?;
        let url = match own_release(name) {
            Some(release) => format!("{OWN_URL}{release}/{OWN_FILE}"),
            None if path.starts_with(GROUP_PATH) => format!("{MAVEN}{path}"),
            None => return None,
        };
        if !(1..=MAX_FILE_BYTES).contains(&size) || !hex_ok(sha1, 40) || !hex_ok(sha256, 64) {
            return None;
        }
        let download = Download {
            url,
            sha1: Sha1::parse(sha1).ok()?,
            size,
        };
        files.insert(name.clone(), LibraryArtifact { path, download });
    }
    let mut natives = BTreeMap::new();
    for (library, jars) in raw_natives {
        let jars = jars.as_array()?;
        if !name_ok(library) || jars.len() > MAX_STAND_INS {
            return None;
        }
        let mut names = Vec::with_capacity(jars.len());
        for jar in jars {
            let jar = jar.as_str()?;
            if !files.contains_key(jar) || names.iter().any(|n| n == jar) {
                return None;
            }
            names.push(jar.to_owned());
        }
        natives.insert(library.clone(), names);
    }
    let mut libraries = BTreeMap::new();
    for (library, jar) in raw_libraries {
        let jar = jar.as_str()?;
        // Only LWJGL's jars are replaced, by LWJGL's.
        if !name_ok(library) || !library.starts_with("org.lwjgl:") || !files.contains_key(jar) {
            return None;
        }
        libraries.insert(library.clone(), jar.to_owned());
    }
    Some(List {
        files,
        natives,
        libraries,
    })
}

#[cfg(test)]
mod tests;
