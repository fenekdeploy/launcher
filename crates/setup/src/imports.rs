//! The installer must start on Windows 8.1 to say that it needs Windows 10:
//! the Windows 10 functions it uses are looked up in `compat`, never imported.

/// The functions of Windows 10 that the installer could take from the windows
/// crate: written anywhere but `compat`, they would become imports again.
const WIN10_ONLY: &[&str] = &[
    "SetProcessDpiAwarenessContext",
    "SetThreadDpiAwarenessContext",
    "GetDpiForWindow",
    "GetDpiForSystem",
    "AdjustWindowRectExForDpi",
    "GetSystemMetricsForDpi",
    "SystemParametersInfoForDpi",
    "EnableNonClientDpiScaling",
    "IsWow64Process2",
    "SetProcessDpiAwareness",
    "GetDpiForMonitor",
    // std's hasher keys come from ProcessPrng, a function of Windows 10 (a HashMap
    // outside the tests imports it too: the smoke test reads the exe for that).
    "RandomState",
];

fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn win10_functions_only_here() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    assert!(files.len() > 10);
    for file in files {
        if file.ends_with("compat.rs") || file.ends_with("imports.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for name in WIN10_ONLY {
            let used = text.match_indices(name).any(|(at, _)| {
                let next = text[at + name.len()..].chars().next();
                !next.is_some_and(|c| c.is_alphanumeric() || c == '_')
            });
            assert!(!used, "{} uses {name}: use crate::compat", file.display());
        }
    }
}
