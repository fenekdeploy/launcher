//! Runs the managed Java once to confirm its version and architecture
//! (`-XshowSettings:properties -version`), with the sanitized child environment
//! and bounded output capture.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::{TargetArch, TargetOs};

/// Variables that could inject JVM flags, agents or classpath entries.
pub const FILTERED_ENV: &[&str] = &[
    "JDK_JAVA_OPTIONS",
    "JAVA_TOOL_OPTIONS",
    "_JAVA_OPTIONS",
    "CLASSPATH",
];
pub const MAX_CAPTURE: usize = 64 * 1024;
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// The Java executable inside an extracted Temurin package.
pub fn java_relative_path(os: TargetOs) -> &'static str {
    match os {
        TargetOs::Windows => "bin/java.exe",
        TargetOs::Mac => "Contents/Home/bin/java",
        TargetOs::Linux => "bin/java",
    }
}

#[cfg(test)]
pub fn java_path(runtime_root: &Path, os: TargetOs) -> std::path::PathBuf {
    let mut path = runtime_root.to_path_buf();
    path.extend(java_relative_path(os).split('/'));
    path
}

/// Variables the AppImage's start script sets for the launcher's own GTK, pointing into
/// its mount: the game's Java, its GTK file dialogs and the programs it starts would
/// load the AppImage's Debian 12 libraries and modules beside the system's.
pub const APPIMAGE_ENV: &[&str] = &[
    "GDK_PIXBUF_MODULE_FILE",
    "GIO_MODULE_DIR",
    "GI_TYPELIB_PATH",
    "GSETTINGS_SCHEMA_DIR",
    "GTK_DATA_PREFIX",
    "GTK_EXE_PREFIX",
    "GTK_IM_MODULE_FILE",
    "GTK_PATH",
    "GTK_THEME",
    "GSTREAMER_VERSION",
    "GST_REGISTRY_REUSE_PLUGIN_SCANNER",
];

/// Lists of folders the AppImage's start script puts its mount into.
const APPIMAGE_LISTS: &[&str] = &[
    "LD_LIBRARY_PATH",
    "XDG_DATA_DIRS",
    "PATH",
    "GST_PLUGIN_PATH",
];

/// The child environment's changes for a launcher running from an AppImage mounted at
/// `appdir` (`$APPDIR`): its GTK variables removed, and its folders taken out of the
/// lists (a list left empty is removed). `None` is a variable to remove.
pub fn appimage_cleanup(
    appdir: &Path,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(&'static str, Option<std::ffi::OsString>)> {
    let mut changes: Vec<_> = APPIMAGE_ENV
        .iter()
        .filter(|name| var(name).is_some())
        .map(|name| (*name, None))
        .collect();
    for name in APPIMAGE_LISTS {
        let Some(list) = var(name) else {
            continue;
        };
        let all: Vec<_> = std::env::split_paths(&list).collect();
        let kept: Vec<_> = all
            .iter()
            .filter(|p| !p.as_os_str().is_empty() && !p.starts_with(appdir))
            .cloned()
            .collect();
        if kept.len() == all.len() {
            continue;
        }
        let joined = std::env::join_paths(kept).ok().filter(|j| !j.is_empty());
        changes.push((name, joined));
    }
    changes
}

/// Gives `command` the environment of the system rather than the launcher's own: the
/// Java variables the launcher always clears, and in an AppImage its GTK variables and
/// folders ([`appimage_cleanup`]).
pub fn clean_env(command: &mut Command) {
    for name in FILTERED_ENV {
        command.env_remove(name);
    }
    #[cfg(target_os = "linux")]
    if let Some(appdir) = std::env::var_os("APPDIR").map(std::path::PathBuf::from)
        && appdir.is_absolute()
        && std::env::var_os("APPIMAGE").is_some()
    {
        for (name, value) in appimage_cleanup(&appdir, |name| std::env::var_os(name)) {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
    }
}

/// A command with an absolute program, no shell, the system's environment
/// ([`clean_env`]) and no console window on Windows. The rest of the environment is kept.
pub fn sanitized_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    clean_env(&mut command);
    command.stdin(Stdio::null());
    crate::lifecycle::child::no_window(&mut command);
    command
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaProbe {
    pub java_version: String,
    pub specification_version: u16,
    pub os_arch: String,
    pub vendor: Option<String>,
}

fn property<'a>(output: &'a str, name: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(" = ")?;
        (key == name).then_some(value.trim())
    })
}

/// Parses `-XshowSettings:properties` output.
pub fn parse(output: &str) -> Option<JavaProbe> {
    // Java 8 and older report `1.8`; later releases report the plain major.
    let specification = property(output, "java.specification.version")?;
    let specification_version = specification
        .strip_prefix("1.")
        .unwrap_or(specification)
        .parse()
        .ok()?;
    Some(JavaProbe {
        java_version: property(output, "java.version")?.to_owned(),
        specification_version,
        os_arch: property(output, "os.arch")?.to_owned(),
        vendor: property(output, "java.vendor").map(str::to_owned),
    })
}

fn arch_matches(reported: &str, arch: TargetArch) -> bool {
    match arch {
        TargetArch::X64 => matches!(reported, "amd64" | "x86_64"),
        TargetArch::Aarch64 => matches!(reported, "aarch64" | "arm64"),
    }
}

/// Rejects a runtime that is not the required major or architecture.
pub fn check(probe: &JavaProbe, major: u16, arch: TargetArch) -> LauncherResult<()> {
    if probe.specification_version != major || !arch_matches(&probe.os_arch, arch) {
        return Err(LauncherError::new(
            ErrorCode::RuntimeMismatch,
            "The installed Java isn’t the version or architecture this game needs.",
        )
        .with_detail("expectedMajor", i64::from(major))
        .with_detail("reportedMajor", i64::from(probe.specification_version))
        .with_detail("expectedArch", arch.as_str())
        .with_detail("reportedArch", probe.os_arch.clone()));
    }
    Ok(())
}

fn capture(mut stream: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buffer = [0u8; 8192];
        // Keeps draining after the cap so the child never blocks on a full pipe.
        while let Ok(n) = stream.read(&mut buffer) {
            if n == 0 {
                break;
            }
            let room = MAX_CAPTURE.saturating_sub(kept.len());
            kept.extend_from_slice(&buffer[..n.min(room)]);
        }
        kept
    })
}

fn probe_failed(reason: &str) -> LauncherError {
    LauncherError::new(
        ErrorCode::RuntimeMismatch,
        "Couldn’t start Java to check it.",
    )
    .with_detail("reason", reason.to_owned())
}

/// Blocking: runs `java <extra> -XshowSettings:properties -version` with the
/// sanitized environment and returns its raw, bounded output (stderr first).
pub fn settings_output(
    java: &Path,
    extra: &[String],
    timeout: Duration,
) -> LauncherResult<Vec<u8>> {
    let mut command = sanitized_command(java);
    command
        .args(extra)
        .args(["-XshowSettings:properties", "-version"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = crate::lifecycle::child::spawn_when_free(&mut command)
        .map_err(|e| crate::error::java_blocked(&e).unwrap_or_else(|| probe_failed("spawn")))?;
    let stdout = capture(child.stdout.take().ok_or_else(|| probe_failed("pipe"))?);
    let stderr = capture(child.stderr.take().ok_or_else(|| probe_failed("pipe"))?);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(probe_failed("timeout"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => return Err(probe_failed("wait")),
        }
    };
    let mut output = stderr.join().unwrap_or_default();
    output.extend(stdout.join().unwrap_or_default());
    if !status.success() {
        return Err(probe_failed("exit status"));
    }
    Ok(output)
}

/// Blocking: runs Java and parses its settings. Kills it after `timeout`.
pub fn run(java: &Path, timeout: Duration) -> LauncherResult<JavaProbe> {
    let output = settings_output(java, &[], timeout)?;
    parse(&String::from_utf8_lossy(&output)).ok_or_else(|| probe_failed("unrecognized output"))
}

#[cfg(test)]
mod tests {
    // Folder lists split on `:` here, as on Linux, where AppImages run.
    #[cfg(unix)]
    #[test]
    fn an_appimage_leaves_its_variables_and_folders_behind() {
        use std::ffi::OsString;
        let vars = |name: &str| -> Option<OsString> {
            match name {
                "GTK_PATH" => Some("/tmp/.mount_x/usr/lib/gtk-3.0".into()),
                "GIO_MODULE_DIR" => Some("/tmp/.mount_x/usr/lib/gio".into()),
                "XDG_DATA_DIRS" => {
                    Some("/tmp/.mount_x/usr/share:/usr/share:/usr/local/share".into())
                }
                "LD_LIBRARY_PATH" => Some("/tmp/.mount_x/usr/lib".into()),
                "PATH" => Some("/usr/bin:/bin".into()),
                _ => None,
            }
        };
        let changes = super::appimage_cleanup(Path::new("/tmp/.mount_x"), vars);
        assert_eq!(
            changes,
            [
                ("GIO_MODULE_DIR", None),
                ("GTK_PATH", None),
                ("LD_LIBRARY_PATH", None),
                (
                    "XDG_DATA_DIRS",
                    Some(OsString::from("/usr/share:/usr/local/share"))
                ),
            ]
        );
    }

    use super::*;

    const SAMPLE: &str = "Property settings:\n    file.encoding = UTF-8\n    java.specification.version = 21\n    java.vendor = Eclipse Adoptium\n    java.version = 21.0.12\n    os.arch = amd64\n\nopenjdk version \"21.0.12\" 2026-07-21 LTS\n";

    #[test]
    fn parses_and_checks_properties() {
        let probe = parse(SAMPLE).unwrap();
        assert_eq!(probe.java_version, "21.0.12");
        assert_eq!(probe.vendor.as_deref(), Some("Eclipse Adoptium"));
        assert!(check(&probe, 21, TargetArch::X64).is_ok());
        assert_eq!(
            check(&probe, 25, TargetArch::X64).unwrap_err().code,
            ErrorCode::RuntimeMismatch
        );
        assert_eq!(
            check(&probe, 21, TargetArch::Aarch64).unwrap_err().code,
            ErrorCode::RuntimeMismatch
        );
        assert!(parse("garbage").is_none());
        let arm = SAMPLE.replace("amd64", "aarch64");
        assert!(check(&parse(&arm).unwrap(), 21, TargetArch::Aarch64).is_ok());
        // Java 8 reports its specification version as 1.8.
        let java8 = SAMPLE
            .replace(
                "java.specification.version = 21",
                "java.specification.version = 1.8",
            )
            .replace("java.version = 21.0.12", "java.version = 1.8.0_504");
        let probe = parse(&java8).unwrap();
        assert_eq!(probe.specification_version, 8);
        assert!(check(&probe, 8, TargetArch::X64).is_ok());
    }

    #[test]
    fn java_locations_per_os() {
        assert_eq!(java_relative_path(TargetOs::Mac), "Contents/Home/bin/java");
        assert!(java_path(Path::new("r"), TargetOs::Windows).ends_with("bin/java.exe"));
    }

    #[test]
    fn java_variables_are_removed_from_the_child_environment() {
        let command = sanitized_command(Path::new("java"));
        let removed: Vec<String> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        for name in FILTERED_ENV {
            assert!(removed.iter().any(|r| r == name), "{name}");
        }
        assert_eq!(
            command.get_envs().count(),
            FILTERED_ENV.len(),
            "nothing else changed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn output_capture_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("java");
        crate::test_script::write(
            &script,
            "#!/bin/sh\nhead -c 200000 /dev/zero | tr '\\0' 'x' >&2\n\
             printf '\\n    java.specification.version = 25\\n    java.version = 25.0.4\\n    os.arch = x86_64\\n' >&2\n",
        );
        // The process finishes (its pipe is drained) but output past the cap is
        // dropped, so the properties are not seen.
        let error = run(&script, Duration::from_secs(10)).unwrap_err();
        assert_eq!(
            error.safe_details.unwrap()["reason"],
            crate::error::SafeValue::Text("unrecognized output".into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn hung_probe_is_killed() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("java");
        crate::test_script::write(&script, "#!/bin/sh\nexec sleep 30\n");
        let started = Instant::now();
        let error = run(&script, Duration::from_millis(300)).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(error.code, ErrorCode::RuntimeMismatch);
    }
}
