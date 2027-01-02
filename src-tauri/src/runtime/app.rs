//! The Javas of the Android app.
//!
//! A phone gets no runtime from Mojang or Adoptium: their Linux builds need glibc. The
//! APK carries Java 25 (`android/jre`), which the game process copies out and checks
//! itself (`GameFiles.kt`). Java 8, 17 and 21 are our own builds of the same kind, which
//! the launcher downloads from the update server the first time an installation needs
//! one, checked against `shared/phone-runtimes.json` (built in), and keeps like any other
//! private runtime, under `runtimes/app/`. Every one of them is recorded in an
//! installation's lock under the provider [`PROVIDER`]; launching goes through the game
//! process, never a `java` program (Android lets an app run no file of its own folder).
//!
//! Which Java an installation gets is the computer's rule: the major its version
//! asks for, or the nearest newer one the phone has (a Java not listed yet falls to 25).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;

use super::adoptium::{ArchiveFormat, RuntimePackage};
use super::probe::JavaProbe;
use super::{InstalledRuntime, RuntimeReceipt};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::plan::RuntimeRequirement;
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::paths::{
    DataRoot, ImageType, JavaProvider, RuntimeKey, Sha256, TargetArch, TargetOs,
};

/// The provider's name in packages and locks.
pub const PROVIDER: &str = "app";
/// The Java major the APK carries.
pub const MAJOR: u16 = 25;
/// Every Java major a phone can have, the APK's own last.
pub const MAJORS: [u16; 4] = [8, 17, 21, MAJOR];
/// Where the lock says the APK's runtime comes from; never fetched.
const LOCATION: &str = "app://java/25";
/// The `java` a phone's launch names for the APK's Java: not a program, the game
/// process starts Java.
pub const JAVA: &str = "app-java";
/// The folder under `runtimes/` the downloaded ones are kept in.
pub const DIR: &str = "app";
/// The list the app carries.
const LIST: &str = include_str!("../../../shared/phone-runtimes.json");
/// The address every listed archive must have, before its release.
const BASE: &str = "https://upd.lapi.sh/phone-java/";
/// Our builds are about 45 MB; nothing larger is taken.
const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;

/// One downloadable Java of `shared/phone-runtimes.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Listed {
    pub major: u16,
    pub arch: String,
    pub release: String,
    pub java_version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    runtimes: Vec<Listed>,
}

fn release_ok(release: &str) -> bool {
    (1..=32).contains(&release.len())
        && release.starts_with(|c: char| c.is_ascii_digit())
        && release
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// The entry as the app takes it: a downloadable major, a known processor, the one
/// address its release gives, a real sum and size; anything else is left out.
fn checked(entry: Listed) -> Option<(Listed, TargetArch)> {
    let arch = match entry.arch.as_str() {
        "aarch64" => TargetArch::Aarch64,
        "x64" | "x86_64" => TargetArch::X64,
        _ => return None,
    };
    let processor = match arch {
        TargetArch::Aarch64 => "arm64",
        _ => "x86_64",
    };
    let url = format!(
        "{BASE}{}/jre-{}-android-{processor}.tar.gz",
        entry.release, entry.major
    );
    let fine = MAJORS.contains(&entry.major)
        && entry.major != MAJOR
        && release_ok(&entry.release)
        && (1..=32).contains(&entry.java_version.len())
        && entry
            .java_version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
        && entry.url == url
        && Sha256::parse(&entry.sha256).is_ok()
        && (1..=MAX_ARCHIVE_BYTES).contains(&entry.size);
    fine.then_some((entry, arch))
}

/// Every listed Java for `arch`, the earlier releases of a major too.
fn releases(text: &str, arch: TargetArch) -> Vec<Listed> {
    let Ok(list) = serde_json::from_str::<List>(text) else {
        return Vec::new();
    };
    list.runtimes
        .into_iter()
        .filter_map(checked)
        .filter(|(_, entry_arch)| *entry_arch == arch)
        .map(|(entry, _)| entry)
        .collect()
}

/// The Javas a phone of `arch` gets, each major once: the first entry of a major is its
/// current release, the ones after it are what earlier installations are locked to.
pub fn parse(text: &str, arch: TargetArch) -> Vec<Listed> {
    let mut out: Vec<Listed> = Vec::new();
    for entry in releases(text, arch) {
        if !out.iter().any(|e| e.major == entry.major) {
            out.push(entry);
        }
    }
    out
}

/// The Javas this phone can download: the signed list from the update server while it
/// holds and names one, else the list built into this launcher.
pub fn listed(arch: TargetArch) -> Vec<Listed> {
    if let Some(text) = crate::signed_data::phone_runtimes::text() {
        let listed = parse(&text, arch);
        if !listed.is_empty() {
            return listed;
        }
    }
    parse(LIST, arch)
}

/// The majors a phone of `arch` can run: the listed ones and the APK's own.
pub fn available(listed: &[Listed]) -> Vec<u16> {
    let mut majors: Vec<u16> = listed.iter().map(|e| e.major).collect();
    majors.push(MAJOR);
    majors.sort_unstable();
    majors.dedup();
    majors
}

/// The computer's rule: the major a version asks for, or the nearest newer one there
/// is. None when the version asks for a newer Java than any.
pub fn choose(asks: u16, available: &[u16]) -> Option<u16> {
    available.iter().copied().filter(|m| *m >= asks).min()
}

/// The phone's Java for `requirement`: the version must not need a newer one than 25.
pub fn package(requirement: &RuntimeRequirement) -> LauncherResult<RuntimePackage> {
    package_from(requirement, &listed(requirement.arch))
}

/// The same against a given list.
pub fn package_from(
    requirement: &RuntimeRequirement,
    listed: &[Listed],
) -> LauncherResult<RuntimePackage> {
    let Some(major) = choose(requirement.major, &available(listed)) else {
        return Err(LauncherError::new(
            ErrorCode::RuntimeUnavailable,
            "This Minecraft version needs a newer Java than the one built into the app.",
        )
        .with_detail("major", requirement.major.to_string()));
    };
    match listed.iter().find(|e| e.major == major) {
        Some(entry) => downloaded(entry, requirement.arch),
        None => Ok(fixed()),
    }
}

/// A listed Java as a package to download and keep.
pub fn downloaded(entry: &Listed, arch: TargetArch) -> LauncherResult<RuntimePackage> {
    Ok(RuntimePackage {
        provider: PROVIDER.to_owned(),
        key: RuntimeKey {
            // The folder is `runtimes/app/...` ([`runtime_dir`]), never this provider's.
            provider: JavaProvider::Mojang,
            os: TargetOs::Linux,
            arch,
            major: entry.major,
            image_type: ImageType::Jre,
            archive_sha256: Sha256::parse(&entry.sha256)?,
        },
        release_name: format!("app-{}", entry.release),
        openjdk_version: entry.java_version.clone(),
        archive_name: entry.url.rsplit('/').next().unwrap_or_default().to_owned(),
        archive_url: entry.url.clone(),
        archive_size: entry.size,
        archive_format: ArchiveFormat::TarGz,
        jdk_fallback: false,
    })
}

/// The package a lock names, whichever release of its major that is; None when neither
/// list has it (a repair then takes the Java the rule gives and records it).
pub fn from_lock(url: &str, sha256: &Sha256, arch: TargetArch) -> Option<RuntimePackage> {
    let fixed = fixed();
    if url == fixed.archive_url && *sha256 == fixed.key.archive_sha256 {
        return Some(fixed);
    }
    // The signed list, then the built-in one, so a Java the launcher was built with
    // stays known after the signed list moved on.
    crate::signed_data::phone_runtimes::text()
        .map(|text| releases(&text, arch))
        .unwrap_or_default()
        .into_iter()
        .chain(releases(LIST, arch))
        .find(|e| e.url == url && e.sha256 == sha256.as_str())
        .and_then(|e| downloaded(&e, arch).ok())
}

/// The APK's own Java, as a lock rebuilds it.
pub fn fixed() -> RuntimePackage {
    RuntimePackage {
        provider: PROVIDER.to_owned(),
        key: RuntimeKey {
            // Never used for a folder: nothing of this runtime is kept in the data folder.
            provider: JavaProvider::Mojang,
            os: TargetOs::Linux,
            arch: TargetArch::Aarch64,
            major: MAJOR,
            image_type: ImageType::Jre,
            archive_sha256: identity(),
        },
        release_name: format!("app-{MAJOR}"),
        openjdk_version: MAJOR.to_string(),
        archive_name: "app".to_owned(),
        archive_url: LOCATION.to_owned(),
        archive_size: 0,
        archive_format: ArchiveFormat::App,
        jdk_fallback: false,
    }
}

/// A fixed name for the APK's Java in the lock's hash fields (SHA-256 of [`LOCATION`]).
fn identity() -> Sha256 {
    use sha2::Digest;
    let hex = hex::encode(sha2::Sha256::digest(LOCATION.as_bytes()));
    #[allow(clippy::expect_used)]
    Sha256::parse(&hex).expect("a SHA-256 in hex")
}

/// Whether `package` is one of the phone's Javas, the APK's or a downloaded one.
pub fn is_app(package: &RuntimePackage) -> bool {
    package.provider == PROVIDER
}

/// Whether `package` is the APK's own Java, with nothing to download.
pub fn is_builtin(package: &RuntimePackage) -> bool {
    package.archive_format == ArchiveFormat::App
}

/// Where a downloaded one is kept: `runtimes/app/android-<arch>/<major>/jre/<sha256>`,
/// the same depth as the computer's.
pub fn runtime_dir(root: &DataRoot, key: &RuntimeKey) -> PathBuf {
    root.runtimes_dir()
        .join(DIR)
        .join(format!("android-{}", key.arch.as_str()))
        .join(key.major.to_string())
        .join(key.image_type.as_str())
        .join(key.archive_sha256.as_str())
}

/// The `java` of a downloaded one, relative to its folder: never run, only checked.
pub const JAVA_RELATIVE: &str = "bin/java";

/// What a downloaded Java says it is, from the list rather than from running it.
pub fn probe(package: &RuntimePackage) -> JavaProbe {
    JavaProbe {
        java_version: package.openjdk_version.clone(),
        specification_version: package.key.major,
        os_arch: package.key.arch.as_str().to_owned(),
        vendor: None,
    }
}

/// The APK's runtime as an install or a launch sees it; on a computer there is none.
pub fn installed(root: &DataRoot, package: &RuntimePackage) -> LauncherResult<InstalledRuntime> {
    if !cfg!(target_os = "android") || !is_builtin(package) {
        return Err(LauncherError::new(
            ErrorCode::RuntimeUnavailable,
            "The app's built-in Java is only available on a phone.",
        ));
    }
    Ok(InstalledRuntime {
        dir: root.path().to_path_buf(),
        java: PathBuf::from(JAVA),
        receipt: RuntimeReceipt {
            schema_version: SCHEMA_VERSION,
            package: fixed(),
            tree_receipt_sha256: identity(),
            java: JAVA.to_owned(),
            probe: JavaProbe {
                java_version: MAJOR.to_string(),
                specification_version: MAJOR,
                os_arch: "aarch64".to_owned(),
                vendor: None,
            },
            installed_at: DateTime::<Utc>::UNIX_EPOCH,
        },
        reused: true,
        archive_download: None,
        left_out: 0,
    })
}

/// Whether `java` is the APK's Java, or a downloaded one's `bin/java` under
/// `runtimes/app/` of the data folder: a Java the game process starts, never a program.
pub fn is_app_java(java: &Path) -> bool {
    java == Path::new(JAVA) || home(java).is_some()
}

/// A downloaded Java's folder from its `java`: `<data>/runtimes/app/<..4 levels>/bin/java`.
pub fn home(java: &Path) -> Option<PathBuf> {
    if !java.is_absolute() || !java.ends_with(JAVA_RELATIVE) {
        return None;
    }
    // No `.` or `..`: the folder is where its names say, without a walk on the disk.
    // A Windows drive (the tests on a computer) is a prefix.
    if java.components().any(|c| {
        !matches!(
            c,
            std::path::Component::Prefix(_)
                | std::path::Component::RootDir
                | std::path::Component::Normal(_)
        )
    }) {
        return None;
    }
    let dir = java.parent()?.parent()?;
    let app = dir.ancestors().nth(4)?;
    (app.file_name()? == DIR && app.parent()?.file_name()? == "runtimes").then(|| dir.to_path_buf())
}

/// The major of the Java `java` names: 25 for the APK's, else as the folder says.
pub fn major_of(java: &Path) -> Option<u16> {
    if java == Path::new(JAVA) {
        return Some(MAJOR);
    }
    let dir = home(java)?;
    let major: u16 = dir
        .parent()?
        .parent()?
        .file_name()?
        .to_str()?
        .parse()
        .ok()?;
    MAJORS.contains(&major).then_some(major)
}

/// The processor of this phone, as the list names it; None where the app has no Java.
pub fn this_arch() -> Option<TargetArch> {
    match std::env::consts::ARCH {
        "aarch64" => Some(TargetArch::Aarch64),
        "x86_64" => Some(TargetArch::X64),
        _ => None,
    }
}

/// The folder all downloaded builds of `major` are kept in.
pub fn major_dir(root: &DataRoot, arch: TargetArch, major: u16) -> PathBuf {
    root.runtimes_dir()
        .join(DIR)
        .join(format!("android-{}", arch.as_str()))
        .join(major.to_string())
}

/// The bytes kept for a downloaded major, None when nothing is. Links are not
/// followed and count for nothing.
pub fn kept_bytes(root: &DataRoot, arch: TargetArch, major: u16) -> Option<u64> {
    fn walk(dir: &Path, depth: u8, total: &mut u64, files: &mut u64) {
        if depth > 32 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
            if meta.is_dir() {
                walk(&entry.path(), depth + 1, total, files);
            } else if meta.is_file() {
                *total = total.saturating_add(meta.len());
                *files += 1;
            }
        }
    }
    let dir = major_dir(root, arch, major);
    let (mut total, mut files) = (0, 0);
    walk(&dir, 0, &mut total, &mut files);
    (files > 0).then_some(total)
}

/// Removes every downloaded build of `major` (8, 17 or 21; never the APK's).
pub fn remove_kept(root: &DataRoot, arch: TargetArch, major: u16) -> LauncherResult<()> {
    if major == MAJOR || !MAJORS.contains(&major) {
        return Err(LauncherError::invalid_input(
            "The app doesn’t have this Java, so it can’t be removed.",
        ));
    }
    let dir = major_dir(root, arch, major);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(LauncherError::from_io(&e, "Removing a downloaded Java")),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn need(major: u16) -> RuntimeRequirement {
        RuntimeRequirement {
            major,
            os: TargetOs::Linux,
            arch: TargetArch::Aarch64,
            component: Some("java-runtime-delta".to_owned()),
        }
    }

    fn entry(major: u16, release: &str) -> serde_json::Value {
        serde_json::json!({
            "major": major,
            "arch": "aarch64",
            "release": release,
            "javaVersion": "1.8.0_482",
            "url": format!("https://upd.lapi.sh/phone-java/{release}/jre-{major}-android-arm64.tar.gz"),
            "sha256": "ab".repeat(32),
            "size": 45_000_000,
        })
    }

    fn list(entries: &[serde_json::Value]) -> String {
        serde_json::json!({ "runtimes": entries }).to_string()
    }

    #[test]
    fn the_built_in_list_reads() {
        let text: serde_json::Value = serde_json::from_str(LIST).unwrap();
        let count = text["runtimes"].as_array().unwrap().len();
        assert_eq!(releases(LIST, TargetArch::Aarch64).len(), count);
    }

    /// Every release a published launcher gave an installation stays in the list: without
    /// it that installation neither starts nor downloads its Java again.
    #[test]
    fn every_release_an_installation_can_be_locked_to_is_known() {
        let published = [
            (
                "8u492-2",
                8,
                "d721624be7452a12fbce1fa4651c2611dfe31d1bc87505b1576e1fd70beeef50",
            ),
            (
                "8u492-3",
                8,
                "98b444b44fe43d5d5cc009a344a069cb75728f38e02591eb446349434d1a2817",
            ),
            (
                "17.0.21-1",
                17,
                "7eefb2c871250f3f5f8bddcfcd5ffc416dda815eef650e8bdcf95307ed9794a3",
            ),
            (
                "17.0.21-2",
                17,
                "302a1c21861a517973c63d8841c81c395257d181cbb6cb203508f80448bf4b4f",
            ),
            (
                "21.0.13-1",
                21,
                "caa6b5379431852387bad01d89b35529613c6b084814ea2c4b7b4d92b27351f2",
            ),
            (
                "21.0.13-2",
                21,
                "04a9b682dc1094c231f797ed7a234bcccd32340fcd027bbd8843e8aefddaf069",
            ),
        ];
        for (release, major, sha256) in published {
            let url = format!(
                "https://upd.lapi.sh/phone-java/{release}/jre-{major}-android-arm64.tar.gz"
            );
            let sum = Sha256::parse(sha256).unwrap();
            let package = from_lock(&url, &sum, TargetArch::Aarch64).unwrap();
            assert_eq!(package.key.major, major, "{release}");
            assert_eq!(package.release_name, format!("app-{release}"));
        }
        // A new installation gets the newest of each major.
        for (major, release) in [(8, "8u492-3"), (17, "17.0.21-2"), (21, "21.0.13-2")] {
            let listed = parse(LIST, TargetArch::Aarch64);
            let package = package_from(&need(major), &listed).unwrap();
            assert_eq!(package.release_name, format!("app-{release}"));
        }
    }

    #[test]
    fn the_rule_is_the_computers_exact_or_the_nearest_newer() {
        let all = [8, 17, 21, 25];
        for (asks, gets) in [
            (5, 8),
            (8, 8),
            (16, 17),
            (17, 17),
            (21, 21),
            (22, 25),
            (25, 25),
        ] {
            assert_eq!(choose(asks, &all), Some(gets), "{asks}");
        }
        assert_eq!(choose(26, &all), None);
        // Without the downloads, everything runs on 25, as before.
        assert_eq!(choose(8, &[25]), Some(25));
        assert_eq!(choose(17, &[8, 25]), Some(25));
    }

    #[test]
    fn every_java_without_a_listed_one_is_the_apks_and_a_newer_one_is_refused() {
        for major in [8, 17, 21, 25] {
            let package = package_from(&need(major), &[]).unwrap();
            assert!(is_builtin(&package) && is_app(&package));
            assert_eq!(package.key.major, MAJOR);
        }
        let error = package_from(&need(26), &[]).err().map(|e| e.code);
        assert_eq!(error, Some(ErrorCode::RuntimeUnavailable));
    }

    #[test]
    fn a_listed_java_is_downloaded_from_its_one_address() {
        let listed = parse(
            &list(&[entry(8, "8u482-1"), entry(17, "17.0.21-1")]),
            TargetArch::Aarch64,
        );
        assert_eq!(listed.len(), 2);
        let package = package_from(&need(8), &listed).unwrap();
        assert!(is_app(&package) && !is_builtin(&package));
        assert_eq!(package.key.major, 8);
        assert_eq!(package.archive_format, ArchiveFormat::TarGz);
        assert_eq!(package.archive_name, "jre-8-android-arm64.tar.gz");
        assert!(
            crate::net::SourcePolicy::PhoneJava
                .check(&package.archive_url)
                .is_ok()
        );
        // 1.17 asks for 16: the listed 17. 1.20.5 asks for 21, which is not listed: 25.
        assert_eq!(package_from(&need(16), &listed).unwrap().key.major, 17);
        assert!(is_builtin(&package_from(&need(21), &listed).unwrap()));
        // Another processor's phone takes none of them.
        assert!(parse(&list(&[entry(8, "8u482-1")]), TargetArch::X64).is_empty());
    }

    #[test]
    fn a_list_entry_that_is_not_right_is_left_out() {
        let mut bad = Vec::new();
        let mut other_host = entry(8, "8u482-1");
        other_host["url"] =
            "https://example.com/phone-java/8u482-1/jre-8-android-arm64.tar.gz".into();
        bad.push(other_host);
        let mut other_name = entry(8, "8u482-1");
        other_name["url"] = "https://upd.lapi.sh/phone-java/8u482-1/../jre-8.tar.gz".into();
        bad.push(other_name);
        bad.push(entry(25, "25.0.5-1"));
        bad.push(entry(11, "11.0.1-1"));
        bad.push(entry(8, "../x"));
        let mut no_sum = entry(17, "17.0.21-1");
        no_sum["sha256"] = "xyz".into();
        bad.push(no_sum);
        let mut huge = entry(21, "21.0.13-1");
        huge["size"] = serde_json::json!(MAX_ARCHIVE_BYTES + 1);
        bad.push(huge);
        let mut empty = entry(21, "21.0.13-1");
        empty["size"] = serde_json::json!(0);
        bad.push(empty);
        let mut odd_version = entry(17, "17.0.21-1");
        odd_version["javaVersion"] = "17\n; rm".into();
        bad.push(odd_version);
        assert!(parse(&list(&bad), TargetArch::Aarch64).is_empty());
        // Unknown fields and junk refuse the whole list.
        let mut extra = entry(8, "8u482-1");
        extra["mirror"] = "https://example.com".into();
        assert!(parse(&list(&[extra]), TargetArch::Aarch64).is_empty());
        for junk in ["", "[]", "{\"runtimes\":{}}", "\u{0}", "{\"runtimes\":[1]}"] {
            assert!(parse(junk, TargetArch::Aarch64).is_empty(), "{junk:?}");
        }
        // The first entry of a major wins.
        let twice = parse(
            &list(&[entry(8, "8u482-1"), entry(8, "8u482-2")]),
            TargetArch::Aarch64,
        );
        assert_eq!(twice.len(), 1);
        assert_eq!(twice[0].release, "8u482-1");
    }

    #[test]
    fn a_kept_java_is_counted_and_removed_but_never_the_apks() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let arch = TargetArch::Aarch64;
        assert_eq!(kept_bytes(&root, arch, 8), None);
        let java = major_dir(&root, arch, 8).join("jre/abc/bin");
        std::fs::create_dir_all(&java).unwrap();
        std::fs::write(java.join("java"), [0u8; 10]).unwrap();
        std::fs::write(java.join("../release"), [0u8; 5]).unwrap();
        // Another major's files and a link out count for nothing.
        let other = major_dir(&root, arch, 17);
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("x"), [0u8; 99]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path(), java.join("out")).unwrap();
        assert_eq!(kept_bytes(&root, arch, 8), Some(15));
        assert_eq!(kept_bytes(&root, TargetArch::X64, 8), None);
        remove_kept(&root, arch, 8).unwrap();
        assert_eq!(kept_bytes(&root, arch, 8), None);
        assert!(dir.path().exists());
        assert_eq!(kept_bytes(&root, arch, 17), Some(99));
        remove_kept(&root, arch, 8).unwrap();
        for major in [MAJOR, 11, 0, 9999] {
            assert!(remove_kept(&root, arch, major).is_err(), "{major}");
        }
    }

    #[test]
    fn a_downloaded_java_is_known_by_its_folder_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let listed = parse(&list(&[entry(8, "8u482-1")]), TargetArch::Aarch64);
        let package = downloaded(&listed[0], TargetArch::Aarch64).unwrap();
        let home_dir = runtime_dir(&root, &package.key);
        let java = home_dir.join("bin").join("java");
        assert!(is_app_java(&java));
        assert_eq!(home(&java).as_deref(), Some(home_dir.as_path()));
        assert_eq!(major_of(&java), Some(8));
        assert_eq!(major_of(Path::new(JAVA)), Some(25));
        for other in [
            root.runtimes_dir()
                .join("mojang/linux-aarch64/8/jre/ab/bin/java"),
            root.runtimes_dir().join("app/bin/java"),
            PathBuf::from("runtimes/app/android-aarch64/8/jre/ab/bin/java"),
            PathBuf::from("/usr/bin/java"),
            home_dir.join("bin").join("javaw"),
        ] {
            assert!(!is_app_java(&other), "{}", other.display());
        }
    }

    #[test]
    fn a_computer_has_no_app_java() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            installed(&root, &fixed()).is_ok(),
            cfg!(target_os = "android")
        );
        assert!(is_app_java(Path::new(JAVA)));
        assert!(!is_app_java(Path::new("/usr/bin/java")));
    }

    #[test]
    fn a_lock_finds_its_java_or_nothing() {
        let fixed = fixed();
        assert_eq!(
            from_lock(
                &fixed.archive_url,
                &fixed.key.archive_sha256,
                TargetArch::Aarch64
            ),
            Some(fixed)
        );
        let other = Sha256::parse(&"cd".repeat(32)).unwrap();
        assert_eq!(
            from_lock(
                "https://upd.lapi.sh/phone-java/8u1-1/jre-8-android-arm64.tar.gz",
                &other,
                TargetArch::Aarch64
            ),
            None
        );
    }
}
