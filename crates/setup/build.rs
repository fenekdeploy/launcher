//! Puts the launcher's NSIS package inside the installer and gives the installer its
//! Windows manifest, the app's icon and the file details Explorer shows.
//!
//! `SETUP_PAYLOAD` names the NSIS `*-setup.exe` that Tauri built. Without it the
//! installer is built empty: it checks and plans, but refuses to install.

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=SETUP_PAYLOAD");
    // The key of the launcher's updates (`repair.rs`).
    println!("cargo:rerun-if-env-changed=LAUNCHER_UPDATE_PUBKEY");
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
        // The app's icon and the file's details (Properties → Details) on the exe itself (Downloads, the taskbar, the app list):
        // a compiled resource file made here from icon.ico, which the linker takes
        // as it is.
        let ico = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
            .join("../../src-tauri/icons/icon.ico");
        println!("cargo:rerun-if-changed={}", ico.display());
        let bytes =
            std::fs::read(&ico).unwrap_or_else(|e| panic!("the app's icon {}: {e}", ico.display()));
        let mut res = icon_resources(&bytes).expect("icon.ico is a valid icon file");
        let details = file_details(&version);
        entry(
            &mut res,
            RT_VERSION,
            1,
            0x0030,
            &version_info(&version, &details),
        );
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

const RT_VERSION: u16 = 16;

/// The strings of the installer's version resource, from the files the launcher's
/// package takes them from: its name, publisher and copyright from tauri.conf.json, the
/// description from the installer's source catalog (texts/en.json), and the published
/// file's name.
fn file_details(version: &str) -> Vec<(&'static str, String)> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let conf_path = root.join("../../src-tauri/tauri.conf.json");
    let texts_path = root.join("texts/en.json");
    println!("cargo:rerun-if-changed={}", conf_path.display());
    let read = |path: &Path| -> serde_json::Value {
        let text =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let conf = read(&conf_path);
    let texts = read(&texts_path);
    let text = |value: &serde_json::Value, what: &str| -> String {
        let s = value
            .as_str()
            .unwrap_or_else(|| panic!("{what} is a string"))
            .to_owned();
        assert!(
            !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control),
            "{what} is one short line"
        );
        s
    };
    let product = text(&conf["productName"], "tauri.conf.json productName");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH")
        .unwrap_or_default()
        .as_str()
    {
        "aarch64" => "ARM",
        _ => "x64",
    };
    vec![
        (
            "CompanyName",
            text(&conf["bundle"]["publisher"], "bundle.publisher"),
        ),
        (
            "FileDescription",
            text(&texts["caption"], "texts/en.json caption"),
        ),
        ("FileVersion", version.to_owned()),
        ("InternalName", "launcher-installer".to_owned()),
        (
            "LegalCopyright",
            text(&conf["bundle"]["copyright"], "bundle.copyright"),
        ),
        (
            "OriginalFilename",
            format!("{}_{version}_Windows-{arch}.exe", product.replace(' ', "-")),
        ),
        ("ProductName", product),
        ("ProductVersion", version.to_owned()),
    ]
}

/// A VS_VERSIONINFO: the numeric version (from its leading numbers, "1.0.1-beta.2" is
/// 1.0.1.0) and one string table in the catalog's language (0409, Unicode).
fn version_info(version: &str, strings: &[(&str, String)]) -> Vec<u8> {
    let mut parts = version
        .split(|c: char| !c.is_ascii_digit())
        .take(3)
        .map(|n| n.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let ms = (u32::from(major) << 16) | u32::from(minor);
    let ls = u32::from(patch) << 16;
    let mut fixed = Vec::new();
    for word in [
        0xFEEF_04BD, // signature
        0x0001_0000, // structure version
        ms,
        ls, // file version
        ms,
        ls,          // product version
        0x3F,        // flags mask
        0,           // flags
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,
        0,
        0,
    ] {
        fixed.extend_from_slice(&u32::to_le_bytes(word));
    }
    let table: Vec<Vec<u8>> = strings
        .iter()
        .map(|(key, value)| {
            let text = utf16z(value);
            let words = u16::try_from(text.len() / 2).expect("a short string");
            node(key, 1, words, &text, &[])
        })
        .collect();
    let table = node("040904B0", 1, 0, &[], &table);
    let string_info = node("StringFileInfo", 1, 0, &[], &[table]);
    let mut translation = Vec::new();
    translation.extend_from_slice(&0x0409u16.to_le_bytes());
    translation.extend_from_slice(&1200u16.to_le_bytes());
    let var = node("Translation", 0, 4, &translation, &[]);
    let var_info = node("VarFileInfo", 1, 0, &[], &[var]);
    node("VS_VERSION_INFO", 0, 52, &fixed, &[string_info, var_info])
}

/// One version resource block: length, value length, type, key, value, children, each
/// part starting on a 4-byte boundary.
fn node(key: &str, kind: u16, value_len: u16, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend_from_slice(&value_len.to_le_bytes());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&utf16z(key));
    pad4(&mut out);
    out.extend_from_slice(value);
    for child in children {
        pad4(&mut out);
        out.extend_from_slice(child);
    }
    let len = u16::try_from(out.len()).expect("a version resource under 64 KiB");
    out[..2].copy_from_slice(&len.to_le_bytes());
    out
}

fn utf16z(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn pad4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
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
