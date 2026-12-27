//! A snapshot of the game's threads when the player stops it (stage 2): a game
//! that froze says nothing more in its output, and the snapshot shows where each of
//! its threads waits. The run's report then names the frozen place (`game_hang`).
//!
//! - Linux and macOS: `SIGQUIT`; the JVM prints every thread to its output and goes
//!   on, then Stop ends it after [`DUMP_WAIT`].
//! - Windows: `jcmd <pid> Thread.print` when the game's Java has `jcmd` beside it (a
//!   full JDK), into the run's [`THREADS_FILE`]. Most game runtimes have none; then
//!   Stop ends the game at once, as before.
//! - Phones: none.
//!
//! Taken only for the run's own recorded process (`orphan` record: its ID, start and
//! program), and only once it has run [`MIN_RUN`].

use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use super::orphan::ActiveRunRecord;

/// The snapshot written beside the run's output when the JVM cannot print it there.
pub const THREADS_FILE: &str = "threads.txt";
/// A game stopped sooner is not frozen: it is still starting.
pub const MIN_RUN: Duration = Duration::from_secs(15);
/// Time the JVM gets to print its threads before Stop ends it.
pub const DUMP_WAIT: Duration = Duration::from_millis(1500);
/// The longest snapshot kept.
const MAX_THREADS_BYTES: u64 = 2 * 1024 * 1024;
/// What starts the JVM's snapshot in its output.
pub const DUMP_MARK: &str = "Full thread dump";
/// Frames named in a hang's signature.
const SIGNATURE_FRAMES: usize = 3;

/// Asks the game for a snapshot of its threads; true when one was taken or asked
/// for, so Stop waits [`DUMP_WAIT`] before ending it.
pub fn snapshot(record: &ActiveRunRecord, logs: &Path) -> bool {
    if !super::orphan::is_alive(record) {
        return false;
    }
    imp::snapshot(record, logs)
}

#[cfg(all(unix, not(target_os = "android")))]
mod imp {
    use std::path::Path;

    use super::ActiveRunRecord;

    pub fn snapshot(record: &ActiveRunRecord, _logs: &Path) -> bool {
        let Some(pid) = i32::try_from(record.pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        else {
            return false;
        };
        rustix::process::kill_process(pid, rustix::process::Signal::QUIT).is_ok()
    }
}

#[cfg(windows)]
mod imp {
    use std::io::Read;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use super::{ActiveRunRecord, MAX_THREADS_BYTES, THREADS_FILE};

    pub fn snapshot(record: &ActiveRunRecord, logs: &Path) -> bool {
        use std::os::windows::process::CommandExt;
        let Some(jcmd) = record
            .executable
            .parent()
            .map(|bin| bin.join("jcmd.exe"))
            .filter(|p| p.is_file())
        else {
            return false;
        };
        let Ok(mut child) = Command::new(jcmd)
            .args([record.pid.to_string().as_str(), "Thread.print"])
            .creation_flags(crate::lifecycle::child::WINDOWS_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let Some(mut stdout) = child.stdout.take() else {
            return false;
        };
        let reader = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stdout
                .by_ref()
                .take(MAX_THREADS_BYTES)
                .read_to_string(&mut text);
            text
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
        let Ok(text) = reader.join() else {
            return false;
        };
        if !text.contains("java.lang.Thread.State") {
            return false;
        }
        let _ = std::fs::create_dir_all(logs);
        // Never through a link a sandboxed server left under the name.
        crate::storage::atomic::write(&logs.join(THREADS_FILE), text.as_bytes()).is_ok()
    }
}

#[cfg(any(target_os = "android", not(any(unix, windows))))]
mod imp {
    use std::path::Path;

    use super::ActiveRunRecord;

    pub fn snapshot(_record: &ActiveRunRecord, _logs: &Path) -> bool {
        false
    }
}

/// The snapshot in `output` (the JVM's own), else in the run's [`THREADS_FILE`].
pub fn snapshot_text(output: &str, logs: &Path) -> Option<String> {
    if let Some(at) = output.rfind(DUMP_MARK) {
        return Some(output[at..].to_owned());
    }
    let file = std::fs::File::open(logs.join(THREADS_FILE)).ok()?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, MAX_THREADS_BYTES), &mut text)
        .ok()?;
    Some(text)
}

/// Whether the run's output holds a snapshot.
pub fn has_snapshot(lines: &[String]) -> bool {
    lines.iter().any(|l| l.starts_with(DUMP_MARK))
}

/// The game's own thread in a snapshot: where it waited, as a signature
/// (`game_hang:` and its first frames outside Java's own classes).
pub fn signature(snapshot: &str) -> String {
    static FRAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s+at ([\w$.]+)\(").expect("valid"));
    // The game draws and ticks on these, newest names first.
    const GAME_THREADS: [&str; 4] = [
        "\"Render thread\"",
        "\"Client thread\"",
        "\"Server thread\"",
        "\"main\"",
    ];
    // Each thread starts with its quoted name.
    let mut threads: Vec<Vec<&str>> = Vec::new();
    for line in snapshot.lines() {
        if line.starts_with('"') {
            threads.push(vec![line]);
        } else if let Some(thread) = threads.last_mut() {
            thread.push(line);
        }
    }
    let game = GAME_THREADS
        .iter()
        .find_map(|name| threads.iter().find(|t| t[0].starts_with(name)));
    let frames: Vec<String> = game
        .map(|thread| {
            thread
                .iter()
                .filter_map(|line| FRAME.captures(line).map(|c| c[1].to_owned()))
                .filter(|f| {
                    !["java.", "jdk.", "sun."]
                        .iter()
                        .any(|own| f.starts_with(own))
                })
                .take(SIGNATURE_FRAMES)
                .collect()
        })
        .unwrap_or_default();
    format!("game_hang:{}", frames.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = "2026-11-13 10:00:00\nFull thread dump OpenJDK 64-Bit Server VM (21.0.5+11-LTS mixed mode):\n\n\
\"Reference Handler\" #9 [1234] daemon prio=10 os_prio=0 cpu=0.10ms elapsed=60.00s tid=0x1 nid=1234 waiting on condition\n   java.lang.Thread.State: RUNNABLE\n\tat java.lang.ref.Reference.waitForReferencePendingList(java.base@21.0.5/Native Method)\n\n\
\"Render thread\" #1 [1200] prio=5 os_prio=0 cpu=50000ms elapsed=60.00s tid=0x2 nid=1200 runnable\n   java.lang.Thread.State: RUNNABLE\n\tat java.lang.Object.wait0(java.base@21.0.5/Native Method)\n\tat org.lwjgl.opengl.GL11C.nglFinish(Native Method)\n\tat net.minecraft.client.renderer.GameRenderer.render(GameRenderer.java:812)\n\tat net.minecraft.client.Minecraft.runTick(Minecraft.java:1200)\n\tat net.minecraft.client.Minecraft.run(Minecraft.java:800)\n\n\
\"Server thread\" #40 prio=5 tid=0x3 nid=1300 waiting\n   java.lang.Thread.State: WAITING\n\tat jdk.internal.misc.Unsafe.park(java.base@21.0.5/Native Method)\n";

    #[test]
    fn a_hang_is_named_by_the_game_threads_own_frames() {
        assert_eq!(
            signature(DUMP),
            "game_hang:org.lwjgl.opengl.GL11C.nglFinish,net.minecraft.client.renderer.GameRenderer.render,net.minecraft.client.Minecraft.runTick"
        );
        // An old game's thread, and a snapshot without one.
        assert_eq!(
            signature("\"Client thread\" prio=5\n\tat bao.a(SourceFile:12)\n"),
            "game_hang:bao.a"
        );
        assert_eq!(signature("junk"), "game_hang:");
    }

    #[test]
    fn the_snapshot_is_found_in_the_output_or_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let output = format!("[10:00] [Render thread/INFO]: hi\n{DUMP}");
        assert!(
            snapshot_text(&output, dir.path())
                .unwrap()
                .starts_with(DUMP_MARK)
        );
        assert!(has_snapshot(
            &output.lines().map(str::to_owned).collect::<Vec<_>>()
        ));
        assert_eq!(snapshot_text("no snapshot", dir.path()), None);
        std::fs::write(dir.path().join(THREADS_FILE), "1234:\n\"main\" #1\n").unwrap();
        assert!(
            snapshot_text("no snapshot", dir.path())
                .unwrap()
                .contains("\"main\"")
        );
    }
}
