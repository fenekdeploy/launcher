//! Rosetta 2 detection and install on Apple silicon (`macOS arm64`).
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

/// Whether this launcher is the Intel build running under Rosetta 2 on Apple silicon.
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
pub fn launcher_translated() -> bool {
    static TRANSLATED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRANSLATED.get_or_init(|| {
        std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "sysctl.proc_translated"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .is_ok_and(|o| o.stdout.trim_ascii() == b"1")
    })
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

/// The fixed AppleScript that installs Rosetta 2 as an administrator: macOS shows its own
/// password window, and the player's press of Install in the launcher accepts Apple's
/// licence. Nothing from the player or the network is ever put into it.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const INSTALL_SCRIPT: &str = "do shell script \"/usr/sbin/softwareupdate --install-rosetta --agree-to-license\" with administrator privileges";

/// AppleScript's error number when the player closes the password window (`userCanceledErr`).
const USER_CANCELED: &str = "(-128)";

/// Safe error detail value: the player closed macOS's password window.
pub const CANCELLED: &str = "rosetta_cancelled";

/// Reads `osascript`'s outcome: success, the password window closed, or another failure.
fn install_outcome(success: bool, stderr: &str) -> LauncherResult<()> {
    if success {
        return Ok(());
    }
    if stderr.contains(USER_CANCELED) {
        return Err(LauncherError::new(
            ErrorCode::OperationCancelled,
            "The Rosetta 2 install was cancelled.",
        )
        .with_detail("reason", CANCELLED.to_owned()));
    }
    Err(LauncherError::new(
        ErrorCode::UnsupportedPlatform,
        "Rosetta 2 could not be installed.",
    )
    .with_detail("reason", REASON.to_owned()))
}

/// Installs Apple's Rosetta 2 through macOS's own administrator password window and
/// waits for it. Blocks for as long as the player takes and the download lasts.
pub fn install() -> LauncherResult<()> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        if installed() {
            return Ok(());
        }
        let output = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", INSTALL_SCRIPT])
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| LauncherError::from_io(&e, "Installing Rosetta 2"))?;
        // Only a bounded tail of the error is read, for AppleScript's error number.
        let tail = &output.stderr[output.stderr.len().saturating_sub(512)..];
        install_outcome(output.status.success(), &String::from_utf8_lossy(tail))?;
        if installed() {
            Ok(())
        } else {
            install_outcome(false, "")
        }
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = install_outcome;
        Ok(())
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
    fn install_outcome_tells_a_closed_password_window_from_a_failure() {
        assert!(install_outcome(true, "").is_ok());
        let closed = install_outcome(false, "0:120: execution error: User canceled. (-128)")
            .expect_err("closed");
        assert_eq!(closed.code, ErrorCode::OperationCancelled);
        assert_eq!(
            closed.safe_details.as_ref().and_then(|d| d.get("reason")),
            Some(&crate::error::SafeValue::Text(CANCELLED.to_owned()))
        );
        let failed = install_outcome(false, "softwareupdate: no network").expect_err("failed");
        assert_eq!(failed.code, ErrorCode::UnsupportedPlatform);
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
