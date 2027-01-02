//! The files a stopped run left in its game folder: the crash report and the
//! JVM's fatal-error file (`hs_err_pid*.log`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::launch::redact::Redactor;
use crate::storage::{atomic, plain};

/// Only the start of a file is read; the cause is always near the top.
const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
/// A JVM error file is a few hundred kilobytes; one past this is not redacted.
const MAX_REDACT_BYTES: u64 = 16 * 1024 * 1024;
/// What the run's logs keep of such a file. The reports, reviews and exports that send the
/// copy cut a longer one to its newest part, and a phone's JVM error file ends in hundreds of
/// kilobytes of memory maps: the crash's own stack and registers were what was cut.
const KEPT_HEAD_BYTES: usize = 384 * 1024;
const KEPT_TAIL_BYTES: usize = 64 * 1024;
/// Clocks and file systems round modification times.
const CLOCK_SLACK: Duration = Duration::from_secs(2);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RunFiles {
    /// File name and redacted text.
    pub crash_report: Option<(String, String)>,
    pub jvm_error: Option<(String, String)>,
}

/// The crash reports and JVM error files in a game folder as a run starts, by
/// name and modification time. One of them still the same when the run ends is
/// an earlier run's: a crash search starts its next run within a second of the
/// last one's report, inside [`CLOCK_SLACK`].
#[derive(Debug, Default, Clone)]
pub struct Before(HashMap<OsString, SystemTime>);

impl Before {
    pub fn of(game_dir: &Path) -> Self {
        let mut seen = HashMap::new();
        for dir in [game_dir.join("crash-reports"), game_dir.to_path_buf()] {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                    seen.insert(entry.path().into_os_string(), modified);
                }
            }
        }
        Self(seen)
    }

    fn had(&self, path: &Path, modified: SystemTime) -> bool {
        self.0.get(path.as_os_str()) == Some(&modified)
    }
}

/// The crash report the game named in its output, or the newest one written
/// since `since` and not already there `before` it, and the newest such JVM
/// error file. The JVM error file repeats the command line, access token
/// included, so it is redacted on disk too.
pub fn collect(
    game_dir: &Path,
    since: SystemTime,
    before: &Before,
    output: &[String],
    redactor: &Redactor,
) -> RunFiles {
    let since = since.checked_sub(CLOCK_SLACK).unwrap_or(since);
    let reports = game_dir.join("crash-reports");
    // Quilt names its first report again when its error window fails; that
    // report has the cause, the later one only the window's failure.
    let named = output
        .iter()
        .find_map(|line| {
            line.contains("original crash report")
                .then(|| named_report(line, game_dir))
                .flatten()
        })
        .or_else(|| {
            output
                .iter()
                .rev()
                .find_map(|line| named_report(line, game_dir))
        });
    let crash_report = named
        .or_else(|| {
            newest(&reports, since, before, |name| name.ends_with(".txt"))
                .map(|name| Path::new("crash-reports").join(name))
        })
        .and_then(|relative| read(game_dir, &relative, redactor));
    let jvm_error = newest(game_dir, since, before, |name| {
        name.starts_with("hs_err_pid") && name.ends_with(".log")
    })
    .and_then(|name| {
        redact_in_place(game_dir, &name, redactor);
        read(game_dir, Path::new(&name), redactor)
    });
    RunFiles {
        crash_report,
        jvm_error,
    }
}

/// A line naming a crash report: `#@!@# Game crashed! Crash report saved to:
/// #@!@# <path>`, `This crash report has been saved to: <path>`, Quilt's
/// `The full crash report has been saved to <path>` and `please see the
/// original crash report <path>`. Only the file name is used, and only when
/// that file is in the installation's `crash-reports` folder.
fn named_report(line: &str, game_dir: &Path) -> Option<PathBuf> {
    if !line.to_lowercase().contains("crash report") {
        return None;
    }
    let path = line
        .split_whitespace()
        .rev()
        .map(|word| {
            word.trim_matches(|c: char| {
                matches!(
                    c,
                    '"' | '\'' | '[' | ']' | '(' | ')' | '<' | '>' | '#' | '!' | '@'
                )
            })
        })
        .find(|word| word.ends_with(".txt"))?;
    let candidate = Path::new("crash-reports").join(Path::new(path).file_name()?);
    plain::open(game_dir, &candidate)
        .ok()
        .flatten()
        .map(|_| candidate)
}

/// The name of the newest wanted file in `dir`; a link there is never one.
fn newest(
    dir: &Path,
    since: SystemTime,
    before: &Before,
    wanted: impl Fn(&str) -> bool,
) -> Option<OsString> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(&wanted))
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let modified = meta.modified().ok()?;
            (meta.is_file() && modified >= since && !before.had(&entry.path(), modified))
                .then(|| (modified, entry.file_name()))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, name)| name)
}

/// The start of a file the game wrote, opened without following a link.
fn read(game_dir: &Path, relative: &Path, redactor: &Redactor) -> Option<(String, String)> {
    let file = plain::open(game_dir, relative).ok()??;
    let bytes = plain::read_start(file, MAX_READ_BYTES).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let text: Vec<String> = text.lines().map(|l| redactor.redact(l)).collect();
    let name = relative.file_name()?.to_string_lossy().into_owned();
    Some((name, text.join("\n")))
}

/// The start and the end of a long file, whole lines only: the cause is near the top, the
/// system's facts at the end, the memory maps between.
pub fn kept(text: &str) -> Cow<'_, str> {
    if text.len() <= KEPT_HEAD_BYTES + KEPT_TAIL_BYTES {
        return Cow::Borrowed(text);
    }
    let head = &text[..text.floor_char_boundary(KEPT_HEAD_BYTES)];
    let head = head.rfind('\n').map_or(head, |end| &head[..end]);
    let tail = &text[text.ceil_char_boundary(text.len() - KEPT_TAIL_BYTES)..];
    let tail = tail.find('\n').map_or(tail, |end| &tail[end + 1..]);
    Cow::Owned(format!("{head}\n[… the middle left out]\n{tail}"))
}

/// Takes the secrets out of a JVM error file in the game folder. The file is read
/// through one handle that follows no link, and the redacted text replaces the file's
/// name by a rename, so a link swapped in meanwhile is replaced, never written through
/// A file too big for that is left as it is.
fn redact_in_place(game_dir: &Path, name: &OsString, redactor: &Redactor) {
    let Ok(Some(file)) = plain::open(game_dir, Path::new(name)) else {
        return;
    };
    let Ok(bytes) = plain::read_start(file, MAX_REDACT_BYTES + 1) else {
        return;
    };
    if bytes.len() as u64 > MAX_REDACT_BYTES {
        return;
    }
    let text = String::from_utf8_lossy(&bytes);
    let redacted: String = text
        .split_inclusive('\n')
        .map(|line| {
            let end = line.len() - line.trim_end_matches(['\r', '\n']).len();
            let (body, newline) = line.split_at(line.len() - end);
            format!("{}{newline}", redactor.redact(body))
        })
        .collect();
    if redacted != text {
        let _ = atomic::write(&game_dir.join(name), redacted.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redactor() -> Redactor {
        Redactor::new(&["SECRET-TOKEN-1234".to_owned()])
    }

    #[test]
    fn finds_named_report_and_redacts_the_jvm_error_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path();
        fs::create_dir_all(game.join("crash-reports")).expect("dir");
        fs::write(game.join("crash-reports/crash-old.txt"), "Description: old").expect("old");
        fs::write(game.join("crash-reports/crash-new.txt"), "Description: new").expect("new");
        fs::write(
            game.join("hs_err_pid42.log"),
            "# SIGSEGV\njava_command: Main --accessToken SECRET-TOKEN-1234\n",
        )
        .expect("hs_err");
        let output = vec![
            "#@!@# Game crashed! Crash report saved to: #@!@# /elsewhere/crash-reports/crash-old.txt"
                .to_owned(),
        ];
        let files = collect(
            game,
            SystemTime::now(),
            &Before::default(),
            &output,
            &redactor(),
        );
        assert_eq!(
            files.crash_report,
            Some(("crash-old.txt".to_owned(), "Description: old".to_owned()))
        );
        let (name, text) = files.jvm_error.expect("jvm error");
        assert_eq!(name, "hs_err_pid42.log");
        assert!(!text.contains("SECRET-TOKEN"));
        let on_disk = fs::read_to_string(game.join("hs_err_pid42.log")).expect("read");
        assert!(!on_disk.contains("SECRET-TOKEN"), "{on_disk}");
        assert!(on_disk.ends_with('\n'));
    }

    #[test]
    fn quilt_names_its_reports_without_a_colon() {
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path();
        fs::create_dir_all(game.join("crash-reports")).expect("dir");
        for name in ["crash-1-quilt_loader.txt", "crash-2-quilt_loader.txt"] {
            fs::write(game.join("crash-reports").join(name), name).expect("report");
        }
        let saved = vec![
            "Crashed! The full crash report has been saved to /x/crash-reports/crash-2-quilt_loader.txt"
                .to_owned(),
        ];
        let files = collect(
            game,
            SystemTime::now(),
            &Before::default(),
            &saved,
            &redactor(),
        );
        assert_eq!(
            files.crash_report.map(|(n, _)| n).as_deref(),
            Some("crash-2-quilt_loader.txt")
        );
        // The error window failed: the first report has the cause.
        let failed = vec![
            "java.lang.Error: Failed to open the error gui - please see the original crash report /x/crash-reports/crash-1-quilt_loader.txt".to_owned(),
            "Crashed! The full crash report has been saved to /x/crash-reports/crash-2-quilt_loader.txt".to_owned(),
        ];
        let files = collect(
            game,
            SystemTime::now(),
            &Before::default(),
            &failed,
            &redactor(),
        );
        assert_eq!(
            files.crash_report.map(|(n, _)| n).as_deref(),
            Some("crash-1-quilt_loader.txt")
        );
    }

    #[test]
    fn older_files_belong_to_earlier_runs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path();
        fs::create_dir_all(game.join("crash-reports")).expect("dir");
        fs::write(game.join("crash-reports/crash-old.txt"), "Description: old").expect("old");
        fs::write(game.join("hs_err_pid1.log"), "# old").expect("hs_err");
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(
            collect(game, later, &Before::default(), &[], &redactor()),
            RunFiles::default()
        );
        // Without a named report the newest recent one is taken.
        let files = collect(
            game,
            SystemTime::now(),
            &Before::default(),
            &[],
            &redactor(),
        );
        assert_eq!(
            files.crash_report.map(|(n, _)| n).as_deref(),
            Some("crash-old.txt")
        );
    }

    #[test]
    fn a_report_already_there_at_the_start_is_not_this_runs() {
        // A crash search's next run starts within a second of the last report.
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path();
        fs::create_dir_all(game.join("crash-reports")).expect("dir");
        fs::write(
            game.join("crash-reports/crash-last.txt"),
            "Description: last",
        )
        .expect("last");
        fs::write(game.join("hs_err_pid1.log"), "# last").expect("hs_err");
        let before = Before::of(game);
        let started = SystemTime::now();
        assert_eq!(
            collect(game, started, &before, &[], &redactor()),
            RunFiles::default()
        );
        // A report this run wrote is found, a rewritten one too.
        fs::write(
            game.join("crash-reports/crash-this.txt"),
            "Description: this",
        )
        .expect("this");
        let files = collect(game, started, &before, &[], &redactor());
        assert_eq!(
            files.crash_report.map(|(n, _)| n).as_deref(),
            Some("crash-this.txt")
        );
        std::thread::sleep(Duration::from_millis(20));
        fs::write(game.join("hs_err_pid1.log"), "# again").expect("hs_err again");
        let files = collect(game, started, &before, &[], &redactor());
        assert_eq!(
            files.jvm_error.map(|(n, _)| n).as_deref(),
            Some("hs_err_pid1.log")
        );
        // A report the run names is its own, whenever it was written.
        let named =
            vec!["This crash report has been saved to: /x/crash-reports/crash-last.txt".to_owned()];
        let files = collect(game, started, &before, &named, &redactor());
        assert_eq!(
            files.crash_report.map(|(n, _)| n).as_deref(),
            Some("crash-last.txt")
        );
    }
    #[cfg(unix)]
    #[test]
    fn links_the_game_left_are_not_read_or_written_through() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        fs::write(outside.join("pwn.txt"), "PRIVATE-FILE-CONTENT").expect("private");
        let secret = "# SIGSEGV --accessToken SECRET-TOKEN-1234\n";
        fs::write(outside.join("bashrc"), secret).expect("bashrc");
        let game = dir.path().join("game");
        fs::create_dir_all(game.join("crash-reports")).expect("reports");
        symlink(outside.join("pwn.txt"), game.join("crash-reports/pwn.txt")).expect("link");
        symlink(outside.join("bashrc"), game.join("hs_err_pid1.log")).expect("link");
        let named = vec!["Crash report saved to: /x/crash-reports/pwn.txt".to_owned()];
        let files = collect(
            &game,
            SystemTime::UNIX_EPOCH,
            &Before::default(),
            &named,
            &redactor(),
        );
        assert_eq!(files, RunFiles::default());
        assert_eq!(
            fs::read_to_string(outside.join("bashrc")).expect("read"),
            secret
        );
        // A linked crash-reports folder is not read either.
        fs::remove_dir_all(game.join("crash-reports")).expect("remove");
        symlink(&outside, game.join("crash-reports")).expect("folder link");
        let files = collect(
            &game,
            SystemTime::UNIX_EPOCH,
            &Before::default(),
            &named,
            &redactor(),
        );
        assert_eq!(files.crash_report, None);
    }

    // Sparse files take no disk on Unix only.

    #[test]
    fn a_long_error_file_keeps_its_stack_and_its_end() {
        let short = "# SIGSEGV\nStack: [0x1,0x2]";
        assert_eq!(kept(short), short);
        let maps = "7000000000-7000001000 rw-p \u{448}\n".repeat(40_000);
        let long = format!("# SIGSEGV\nStack: [0x1,0x2]\n{maps}OS:\nMemTotal: 5 kB");
        let cut = kept(&long);
        assert!(cut.len() <= KEPT_HEAD_BYTES + KEPT_TAIL_BYTES + 64);
        assert!(cut.starts_with("# SIGSEGV\nStack: [0x1,0x2]\n"));
        assert!(cut.ends_with("OS:\nMemTotal: 5 kB"));
        assert_eq!(cut.matches("left out").count(), 1);
        assert!(
            cut.lines()
                .all(|l| l.contains("left out") || long.contains(l)),
            "whole lines only"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_huge_file_is_read_only_at_its_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path();
        let path = game.join("hs_err_pid7.log");
        let file = fs::File::create(&path).expect("create");
        std::io::Write::write_all(&mut &file, b"# SIGSEGV SECRET-TOKEN-1234\n").expect("head");
        // Sparse: no disk is used for the rest.
        file.set_len(3 << 30).expect("grow");
        drop(file);
        let files = collect(
            game,
            SystemTime::UNIX_EPOCH,
            &Before::default(),
            &[],
            &redactor(),
        );
        let (_, text) = files.jvm_error.expect("jvm error");
        assert!(text.len() as u64 <= MAX_READ_BYTES);
        assert!(!text.contains("SECRET-TOKEN"));
        assert_eq!(
            fs::metadata(&path).expect("meta").len(),
            3 << 30,
            "left as it is"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_swapped_in_during_redaction_is_never_written_through() {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("authorized_keys");
        fs::write(&outside, "KEEP").expect("outside");
        let game = dir.path().join("game");
        fs::create_dir(&game).expect("game");
        let file = game.join("hs_err_pid1.log");
        let swap = game.join("swap");
        std::os::unix::fs::symlink(&outside, &swap).expect("link");
        fs::write(&file, "SECRET-TOKEN-1234\n").expect("hs_err");
        let stop = Arc::new(AtomicBool::new(false));
        let swapper = {
            let (stop, file, swap) = (stop.clone(), file.clone(), swap.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let _ = renameat_with(CWD, &file, CWD, &swap, RenameFlags::EXCHANGE);
                }
            })
        };
        for _ in 0..300 {
            // A fresh plain file with the secret and a fresh link, both put in by a
            // rename, which never writes through a link.
            let _ = atomic::write(&file, b"SECRET-TOKEN-1234\n");
            let fresh = game.join("fresh");
            let _ = fs::remove_file(&fresh);
            std::os::unix::fs::symlink(&outside, &fresh).expect("link");
            let _ = fs::rename(&fresh, &swap);
            collect(
                &game,
                SystemTime::UNIX_EPOCH,
                &Before::default(),
                &[],
                &redactor(),
            );
        }
        stop.store(true, Ordering::Relaxed);
        swapper.join().expect("swapper");
        assert_eq!(fs::read_to_string(&outside).expect("read"), "KEEP");
    }
}
