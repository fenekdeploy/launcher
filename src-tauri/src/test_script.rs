//! Test scripts that stand in for programs (a fake `java`), and pipes that stand in
//! for files a game could leave.
//!
//! A script run right after it is written can fail with ETXTBSY ("text file
//! busy"): a process another test forks at the same moment inherits the open
//! file until it calls exec. Once one exec of the script succeeds, no copy of
//! the writing handle is left, so later runs cannot meet that error.
//!
//! [`write_unrun`] is for a script that must not run before the test runs it
//! (one that leaves a marker): `cp` writes it, so the only handle that ever
//! writes it is in a process that has ended before the test goes on.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Writes `body` to `path` as an executable script and waits until it can run.
pub fn write(path: &Path, body: &str) {
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Nothing reaches the script's input, so one that reads it ends at once.
    let mut child = crate::lifecycle::child::spawn_when_free(
        Command::new(path)
            .arg("-version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
    .unwrap_or_else(|error| panic!("the test script could not start: {error}"));
    let _ = child.kill();
    let _ = child.wait();
}

/// Writes `body` to `path` as an executable script without running it: the text
/// goes to a side file, and `cp` writes the script itself in its own process.
pub fn write_unrun(path: &Path, body: &str) {
    let mut side = path.as_os_str().to_owned();
    side.push(".source");
    std::fs::write(&side, body).unwrap();
    let copied = Command::new("cp")
        .arg(&side)
        .arg(path)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(copied.success(), "cp could not write the test script");
    std::fs::remove_file(&side).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// Makes a named pipe at `path`, as a game could leave in place of a file.
pub fn fifo(path: impl AsRef<Path>) {
    let path = path.as_ref();
    #[cfg(target_os = "linux")]
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        path,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .unwrap();
    // rustix has no `mkfifoat` on the other systems.
    #[cfg(not(target_os = "linux"))]
    {
        let made = Command::new("mkfifo")
            .arg(path)
            .stdin(Stdio::null())
            .status()
            .unwrap();
        assert!(made.success(), "mkfifo failed");
    }
}
