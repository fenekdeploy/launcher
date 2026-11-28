//! Puts the launcher's NSIS package inside the installer and gives the installer its
//! Windows manifest and the app's icon.
//!
//! `SETUP_PAYLOAD` names the NSIS `*-setup.exe` that Tauri built. Without it the
//! installer is built empty: it checks and plans, but refuses to install.

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=SETUP_PAYLOAD");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo::rustc-check-cfg=cfg(payload)");
    // The launcher's version, from the file its package is built from.
    let launcher_toml = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("../../src-tauri/Cargo.toml");
    println!("cargo:rerun-if-changed={}", launcher_toml.display());
    let toml = std::fs::read_to_string(&launcher_toml)
        .unwrap_or_else(|e| panic!("{}: {e}", launcher_toml.display()));
    let version = package_version(&toml).expect("src-tauri/Cargo.toml has a package version");
    println!("cargo:rustc-env=SETUP_LAUNCHER_VERSION={version}");
    if let Some(path) = env::var_os("SETUP_PAYLOAD").filter(|p| !p.is_empty()) {
        let path = PathBuf::from(path);
        let path = path.canonicalize().unwrap_or_else(|e| {
            panic!("SETUP_PAYLOAD {}: {e}", path.display());
        });
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-env=SETUP_PAYLOAD_FILE={}", path.display());
        println!("cargo:rustc-cfg=payload");
    }
    catalogs();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
            .join("app.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        // Imported DLLs only from System32: the installer runs from Downloads, where a
        // site may have left a DLL with a system name.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
        // The app's icon on the exe itself (Downloads, the taskbar, the app list):
        // a compiled resource file made here from icon.ico, which the linker takes
        // as it is.
        let ico = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
            .join("../../src-tauri/icons/icon.ico");
        println!("cargo:rerun-if-changed={}", ico.display());
        let bytes =
            std::fs::read(&ico).unwrap_or_else(|e| panic!("the app's icon {}: {e}", ico.display()));
        let res = icon_resources(&bytes).expect("icon.ico is a valid icon file");
        let out = Path::new(&env::var_os("OUT_DIR").expect("OUT_DIR")).join("icon.res");
        std::fs::write(&out, res).expect("writing icon.res");
        println!("cargo:rustc-link-arg-bins={}", out.display());
    }
}

/// Every catalog of `texts/` (one `<tag>.json` a language) built into the installer, as
/// `CATALOGS: &[(&str, &str)]` of tag and text.
fn catalogs() {
    let dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default()).join("texts");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter_map(|p| {
            let tag = p.file_name()?.to_str()?.strip_suffix(".json")?.to_owned();
            let plain = !tag.is_empty()
                && tag.len() <= 16
                && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            plain.then_some((tag, p))
        })
        .collect();
    found.sort();
    let mut code = String::from("pub static CATALOGS: &[(&str, &str)] = &[\n");
    for (tag, path) in found {
        println!("cargo:rerun-if-changed={}", path.display());
        code.push_str(&format!(
            "    ({tag:?}, include_str!({:?})),\n",
            path.display().to_string()
        ));
    }
    code.push_str("];\n");
    let out = Path::new(&env::var_os("OUT_DIR").expect("OUT_DIR")).join("catalogs.rs");
    std::fs::write(&out, code).expect("writing catalogs.rs");
}

/// `version = "…"` in the `[package]` table.
fn package_version(toml: &str) -> Option<String> {
    let mut in_package = false;
    for line in toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package
            && let Some(rest) = line.strip_prefix("version")
            && let Some(value) = rest.trim_start().strip_prefix('=')
        {
            let value = value.trim().strip_prefix('"')?.split('"').next()?;
            let ok = !value.is_empty()
                && value.len() <= 32
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
            return ok.then(|| value.to_owned());
        }
    }
    None
}

/// A compiled resource file (.res) holding an .ico file's images as RT_ICON 1..n and
/// their directory as RT_GROUP_ICON 1, the one Windows shows for the exe.
fn icon_resources(ico: &[u8]) -> Option<Vec<u8>> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let count = u16_at(4)?;
    if count == 0 || count > 64 {
        return None;
    }
    let mut res = Vec::new();
    // A .res file opens with an empty entry.
    entry(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&count.to_le_bytes());
    for i in 0..usize::from(count) {
        let at = 6 + i * 16;
        let head = ico.get(at..at + 8)?;
        let size = u32_at(at + 8)? as usize;
        let offset = u32_at(at + 12)? as usize;
        let image = ico.get(offset..offset.checked_add(size)?)?;
        let id = u16::try_from(i + 1).ok()?;
        entry(&mut res, RT_ICON, id, 0x1010, image);
        // GRPICONDIRENTRY: the ICONDIRENTRY's first 12 bytes, then the image's id.
        group.extend_from_slice(head);
        group.extend_from_slice(&u32::try_from(size).ok()?.to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    Some(res)
}

/// One RESOURCEHEADER with a numbered type and name, then its data, padded to 4.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    let size = u32::try_from(data.len()).expect("a resource under 4 GiB");
    res.extend_from_slice(&size.to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    for ordinal in [kind, name] {
        res.extend_from_slice(&0xFFFFu16.to_le_bytes());
        res.extend_from_slice(&ordinal.to_le_bytes());
    }
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&0u16.to_le_bytes()); // language neutral
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    while !res.len().is_multiple_of(4) {
        res.push(0);
    }
}
