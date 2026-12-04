//! Rosetta 2 detection and guidance on Apple silicon (`macOS arm64`).
//!
//! Minecraft versions prior to 1.19 (and Java 8 world servers) ship native
//! libraries and/or Java runtimes only for `x86_64` on macOS. On Apple silicon
//! they run transparently with `mac-os` (`x86_64`) Java through Rosetta 2,
//! mirroring Windows on ARM's x64 emulation.

use std::path::Path;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::{TargetArch, TargetOs};

/// System paths present once Apple's Rosetta 2 runtime is installed.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const MARKERS: &[&str] = &[
    "/Library/Apple/usr/libexec/oah/libRosettaRuntime",
    "/Library/Apple/usr/share/rosetta/rosetta",
];

/// macOS `errno` for `EBADARCH` ("Bad CPU type in executable") when spawning
/// an `x86_64` binary on Apple silicon without Rosetta 2.
pub const MACOS_EBADARCH: i32 = 86;

/// Safe error detail value identifying a missing Rosetta 2 runtime so the UI
/// can open the Rosetta 2 setup dialog.
pub const REASON: &str = "rosetta_required";

/// Pure architecture check (separated for cross-platform unit tests).
pub fn needed_on(host_os: &str, host_arch: &str, os: TargetOs, arch: TargetArch) -> bool {
    host_os == "macos" && host_arch == "aarch64" && os == TargetOs::Mac && arch == TargetArch::X64
}

/// Whether this host needs Rosetta 2 to run a `(os, arch)` Java runtime.
pub fn needed(os: TargetOs, arch: TargetArch) -> bool {
    needed_on(std::env::consts::OS, std::env::consts::ARCH, os, arch)
}

fn installed_in(paths: &[&Path]) -> bool {
    paths.iter().any(|p| p.exists())
}

/// Fast, zero-subprocess check for whether Rosetta 2 is installed on this Mac.
pub fn installed() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        let paths: Vec<&Path> = MARKERS.iter().map(Path::new).collect();
        installed_in(&paths)
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = installed_in;
        true
    }
}

/// Returns `true` when `error` is macOS `EBADARCH` (trying to run an `x86_64`
/// binary on Apple silicon without Rosetta 2).
pub fn is_bad_arch(error: &std::io::Error) -> bool {
    cfg!(target_os = "macos") && error.raw_os_error() == Some(MACOS_EBADARCH)
}

/// User-facing error telling an Apple silicon player how to install Rosetta 2.
pub fn required_error() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedPlatform,
        "This Minecraft version needs Rosetta 2 on Apple silicon. Open Terminal and run: softwareupdate --install-rosetta, then try again.",
    )
    .with_detail("reason", REASON.to_owned())
}

/// Fails fast before downloading or launching an `x86_64` runtime on Apple
/// silicon when Rosetta 2 is not installed.
pub fn ensure_available(os: TargetOs, arch: TargetArch) -> LauncherResult<()> {
    if needed(os, arch) && !installed() {
        return Err(required_error());
    }
    Ok(())
}

/// Opens Apple's Terminal app on macOS so the player can paste and run
/// `softwareupdate --install-rosetta`. No user input is ever passed to `open`.
pub fn open_terminal() -> LauncherResult<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .args(["-a", "Terminal"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| LauncherError::from_io(&e, "Opening Terminal"))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(LauncherError::new(
            ErrorCode::UnsupportedPlatform,
            "Opening Terminal is only available on macOS.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needed_only_for_x64_on_macos_aarch64() {
        assert!(needed_on(
            "macos",
            "aarch64",
            TargetOs::Mac,
            TargetArch::X64
        ));
        assert!(!needed_on(
            "macos",
            "aarch64",
            TargetOs::Mac,
            TargetArch::Aarch64
        ));
        assert!(!needed_on(
            "macos",
            "x86_64",
            TargetOs::Mac,
            TargetArch::X64
        ));
        assert!(!needed_on(
            "windows",
            "aarch64",
            TargetOs::Windows,
            TargetArch::X64
        ));
        assert!(!needed_on(
            "linux",
            "x86_64",
            TargetOs::Linux,
            TargetArch::X64
        ));
    }

    #[test]
    fn installed_in_detects_any_existing_marker() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("missing-a");
        let b = dir.path().join("missing-b");
        assert!(!installed_in(&[a.as_path(), b.as_path()]));
        std::fs::write(&b, b"oah").unwrap();
        assert!(installed_in(&[a.as_path(), b.as_path()]));
    }

    #[test]
    fn required_error_carries_reason_and_command() {
        let err = required_error();
        assert_eq!(err.code, ErrorCode::UnsupportedPlatform);
        assert!(err.message.contains("softwareupdate --install-rosetta"));
        assert_eq!(
            err.safe_details.as_ref().and_then(|d| d.get("reason")),
            Some(&crate::error::SafeValue::Text(REASON.to_owned()))
        );
    }
}
