//! Removing the launcher on Windows (stage 4); the rules are in `remove`.
//!
//! The order: wait for a running game (the window asks the player to leave it), then
//! the NSIS package's own uninstaller silently in place (`_?=`: it closes the
//! launcher, removes the program, the shortcuts and the app list's entry; where it is
//! gone or does not run, this program removes them itself), then, when asked, the games,
//! mods and worlds and the sign-ins. This program is in the folder it removes, so a `cmd`
//! that waits for it to end removes it and the folder last.
#![allow(unsafe_code)]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use windows::Win32::Security::Credentials::{
    CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredEnumerateW, CredFree,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::core::HSTRING;

use crate::engine::{self, Disk};
use crate::health::{self, Program};
use crate::help::{self, Look, Reply};
use crate::plan::{Env, LAUNCHER_EXE};
use crate::reason;
use crate::remove::{self, NSIS_UNINSTALLER};
use crate::ui::layout::Code;
use crate::{moved, sys};

const ACCOUNT_SUFFIX: &str = ".to.fenek.launcher";

/// What stopped a removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No launcher in this program's folder.
    NotInstalled,
    /// `launcher.exe` could not be removed: how the package's own uninstaller ended
    /// ([`Ran::letter`]) and Windows' number, when it gave one.
    Stayed(Option<Code>),
}

/// How the NSIS package's own uninstaller ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ran {
    Well,
    /// Its exit code: 2 when it could not close the launcher.
    Error(Option<i32>),
    /// Windows did not start it, with its number: an antivirus or a policy blocks it. No
    /// number: it is damaged.
    Blocked(Option<u32>),
    /// Its file is gone.
    Missing,
}

impl Ran {
    /// The letter of the code the player sees (`E-32`).
    fn letter(self) -> char {
        match self {
            Ran::Well => 'E',
            Ran::Error(_) => 'X',
            Ran::Blocked(_) => 'B',
            Ran::Missing => 'N',
        }
    }
}

/// The launcher this program removes.
#[derive(Debug, Clone)]
pub struct Target {
    pub env: Env,
    /// The program's folder: where this uninstaller is.
    pub program: String,
    /// Games, mods and worlds now.
    pub data: String,
    /// The data is beside the launcher.
    pub portable: bool,
    /// "Why are you uninstalling?" may be asked: the launcher's statistics are on.
    /// Read before anything is erased.
    pub asks: bool,
    /// The launcher's version that last ran, for the answer.
    pub version: String,
    /// The channel its updates come from: a broken launcher is mended from it.
    pub channel: &'static str,
    /// The network share the launcher keeps its data in, which `data` (the default
    /// folder) is not ([`remove::network_data`]): nothing is erased, nothing asked,
    /// and a game started from there is waited for.
    pub network: Option<String>,
}

impl Target {
    pub fn find() -> Option<Self> {
        let env = engine::environment()?;
        let exe = std::env::current_exe().ok()?;
        let program = exe.parent()?.to_str()?.to_owned();
        let portable = Path::new(&program).join(remove::PORTABLE_MARKER).is_file();
        let data = data_of(&env, &program);
        let network = network_of(&env, &program);
        let saved = reason::Saved::read(
            Path::new(&data),
            &crate::choices::places(&program, &env.config_dir()),
        );
        Some(Self {
            asks: network.is_none() && reason::asks(&saved),
            network,
            version: reason::version(saved.settings.text()),
            channel: crate::repair::channel(saved.settings.text()),
            env,
            program,
            data,
            portable,
        })
    }

    pub fn installed(&self) -> bool {
        removable(&self.program).is_ok()
    }

    /// The folder with the games, mods and worlds, as the window names it.
    pub fn shown_data(&self) -> &str {
        self.network.as_deref().unwrap_or(&self.data)
    }

    /// Whether the games, mods and worlds may be erased: the box is offered only then.
    pub fn data_erasable(&self) -> bool {
        self.network.is_none() && remove::erasable_data(&self.env, &self.data, &Disk)
    }

    /// What "Remove everything" erases.
    pub fn erase_list(&self) -> Vec<String> {
        if self.network.is_some() {
            return Vec::new();
        }
        remove::erase_list(&self.env, &self.data, self.portable, &Disk)
    }
}

/// Where the launcher installed in `program` keeps its games, mods and worlds.
pub fn data_of(env: &Env, program: &str) -> String {
    let portable = Path::new(program).join(remove::PORTABLE_MARKER).is_file();
    let pointer = remove::small_file(Path::new(&remove::pointer_file(env)));
    remove::data_dir(env, program, portable, pointer.as_deref())
}

/// The network share the launcher installed in `program` keeps its data in, if it does.
pub fn network_of(env: &Env, program: &str) -> Option<String> {
    if Path::new(program).join(remove::PORTABLE_MARKER).is_file() {
        return None;
    }
    let pointer = remove::small_file(Path::new(&remove::pointer_file(env)));
    remove::network_data(pointer.as_deref())
}

/// Whether the game the launcher started still runs: the process its run record
/// names, with the same program.
pub fn game_running(data: &str) -> bool {
    let record = remove::small_file(Path::new(&remove::active_run_file(data)));
    record
        .as_deref()
        .and_then(remove::active_run)
        .is_some_and(|run| {
            sys::process_image(run.pid).is_some_and(|image| {
                // The same file however its path was written (a short name, a
                // `\\?\` prefix): canonical paths, as `sys::running` compares.
                image.eq_ignore_ascii_case(&run.executable)
                    || std::fs::canonicalize(&image)
                        .ok()
                        .zip(std::fs::canonicalize(&run.executable).ok())
                        .is_some_and(|(a, b)| a == b)
            })
        })
}

/// Whether the game runs from any folder the launcher in `target` may keep its
/// games in: where it says now, and the default folder too (a pointer it would not
/// take leaves it there).
pub fn game_running_for(target: &Target) -> bool {
    let default = target.env.default_data_dir();
    game_running(&target.data)
        || target.network.as_deref().is_some_and(game_running)
        || (!target.portable
            && !crate::winpath::same(&default, &target.data)
            && game_running(&default))
}

/// Whether this program has a launcher to remove. Our own uninstaller beside the package's
/// or beside `launcher.exe` says so, or Windows' app list: both names alone may be another
/// program's. Asked before anything else goes.
pub fn removable(program: &str) -> Result<(), Failure> {
    let dir = Path::new(program);
    let both = [NSIS_UNINSTALLER, moved::UNINSTALLER];
    let there = both.iter().all(|name| dir.join(name).is_file())
        || moved::is_ours(dir, sys::installed_dir().as_deref())
        || sys::listed(program);
    if there {
        Ok(())
    } else {
        Err(Failure::NotInstalled)
    }
}

/// How long a file another program holds is tried: a launcher still closing, an antivirus
/// that looks at it.
const HELD_WAIT: Duration = Duration::from_secs(10);

/// Removes the program, its shortcuts and its entry in Windows' app list: the package's
/// own uninstaller does it, silently and in place, and this program what it did not.
pub fn remove_program(program: &str) -> Result<(), Failure> {
    removable(program)?;
    let entry = sys::listed(program).then(sys::app_entry);
    let result = finish(program, run_package(program), HELD_WAIT);
    // The package takes the entry away even when `launcher.exe` stays: without it the
    // player could not start the removal again.
    if let (Err(_), Some(entry)) = (&result, entry) {
        sys::put_back_entry(&entry);
    }
    result
}

/// The NSIS package's uninstaller, silently and in place.
fn run_package(program: &str) -> Ran {
    let nsis = Path::new(program).join(NSIS_UNINSTALLER);
    match health::program(&nsis) {
        Program::Missing => return Ran::Missing,
        // Not started: Windows would show a box of its own about it and wait for an answer.
        Program::Damaged => return Ran::Blocked(None),
        Program::Whole | Program::Unknown => {}
    }
    let status = Command::new(&nsis)
        .arg("/S")
        // NSIS takes the folder unquoted, as the last argument.
        .raw_arg(format!("_?={program}"))
        .status();
    match status {
        Ok(status) if status.success() => Ran::Well,
        Ok(status) => Ran::Error(status.code()),
        Err(e) => Ran::Blocked(moved::number(&e)),
    }
}

/// What is left to do after the package's uninstaller, which `ran` so: it tries
/// `launcher.exe` once and passes silently over one that is held.
fn finish(program: &str, ran: Ran, wait: Duration) -> Result<(), Failure> {
    let dir = Path::new(program);
    let exe = dir.join(LAUNCHER_EXE);
    let stayed = remove_held(&exe, wait, || sys::stop_program(&exe)).err();
    let number = stayed.as_ref().and_then(moved::number);
    // A program that runs cannot be removed, but can be renamed: with the shortcuts and
    // the entry gone already, `clean_up_later` takes the renamed one.
    let aside = stayed.is_some()
        && ran == Ran::Well
        && std::fs::rename(&exe, dir.join(remove::LAUNCHER_OLD)).is_ok();
    crate::log::line(&format!(
        "remove package={ran:?} launcher={} number={number:?}",
        match (stayed.is_some(), aside) {
            (false, _) => "gone",
            (true, true) => "renamed",
            (true, false) => "stayed",
        }
    ));
    if stayed.is_some() && !aside {
        return Err(Failure::Stayed(number.map(|n| Code(ran.letter(), n))));
    }
    if ran != Ran::Well {
        remove_rest(program, &exe);
    }
    // The NSIS stub may still be closing, or the antivirus may still hold it, when its
    // exit is seen: on the ARM laptop its file was left (Package run, 2026-11-17).
    let _ = remove_held(&dir.join(NSIS_UNINSTALLER), wait, || ());
    // A mending that waited for a restart has nothing left to mend.
    sys::forget_mend_after_restart();
    Ok(())
}

/// Removes the file, trying again while another program holds it, `between` the tries.
fn remove_held(path: &Path, wait: Duration, between: impl Fn()) -> std::io::Result<()> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            // Also where Windows refuses even to look at the file: it is not known gone.
            Err(e) => {
                if std::time::Instant::now() >= deadline {
                    return Err(e);
                }
            }
        }
        between();
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// What the package's uninstaller takes besides the program, when it did not run to its
/// end: what an install cut short left, the shortcuts that lead here, and in the registry
/// only what names this launcher.
fn remove_rest(program: &str, exe: &Path) {
    let dir = Path::new(program);
    for name in remove::LEFTOVERS {
        let _ = std::fs::remove_file(dir.join(name));
    }
    if let Some(exe) = exe.to_str() {
        for shortcut in sys::own_shortcut_folders()
            .iter()
            .flat_map(|folder| health::leading_here(folder, exe))
        {
            let _ = std::fs::remove_file(shortcut);
        }
    }
    sys::forget_launcher(program);
}

/// How long the launcher's own run may take before it is stopped.
const LEAVE_WAIT: Duration = Duration::from_secs(60);
/// The same when it may ask for an administrator (the mod sandbox's accounts): Windows
/// keeps that question open for two minutes, and the administrator's run takes up to 40
/// seconds more. Stopped sooner, what stayed would never be said.
const LEAVE_WAIT_ASKING: Duration = Duration::from_secs(60 + 120 + 40);

/// How long the launcher may take to gather its logs: the removal waits for it.
const LOGS_WAIT: Duration = Duration::from_secs(15);

/// Runs the launcher once as `launcher.exe --leave-computer` before the program
/// goes: it takes away its start with Windows, its graphics card choices, its shortcuts
/// and its Steam tiles, in every mode. What it says stayed; nothing for a launcher that
/// is not there or does not answer in time.
pub fn leave_computer(program: &str, quiet: bool) -> remove::Left {
    let (args, wait): (&[&str], _) = if quiet {
        (&[remove::LEAVE_ARG, remove::LEAVE_QUIET_ARG], LEAVE_WAIT)
    } else {
        (&[remove::LEAVE_ARG], LEAVE_WAIT_ASKING)
    };
    let text = ask_launcher(program, args, "", wait, remove::MAX_REPORT, never);
    remove::left_report(&text.unwrap_or_default())
}

/// What the launcher gathers for "Send logs" before it and its data go: scrubbed
/// by it, kept in memory, sent only on "Done" with the box ticked. Empty for a launcher
/// that does not start any more, or is older than this uninstaller: it does not know the
/// question and would open its window.
pub fn last_logs(program: &str) -> String {
    if answers_less(program) {
        return String::new();
    }
    let args = [crate::report::LOGS_ARG];
    let text = ask_launcher(
        program,
        &args,
        "",
        LOGS_WAIT,
        crate::report::MAX_LOGS,
        never,
    );
    text.filter(|t| t.len() <= crate::report::MAX_LOGS)
        .unwrap_or_default()
}

/// How long the launcher may take to say what its last game and sign-in were: the look
/// at it before the question waits no longer than [`crate::win`]'s own limit.
const LOOK_WAIT: Duration = Duration::from_secs(10);

/// Held while the launcher is asked for that, and set once its answer is not needed.
static LOOKING: Mutex<()> = Mutex::new(());
static LOOKED_ENOUGH: AtomicBool = AtomicBool::new(false);

/// Ends the look at the last game, and the question to Fenek, before the launcher is
/// removed: a program that still runs keeps its own file on the disk.
pub fn end_look() {
    LOOKED_ENOUGH.store(true, Ordering::SeqCst);
    drop(LOOKING.lock().unwrap_or_else(PoisonError::into_inner));
}

/// What the launcher knows of its last game and sign-in; nothing from one that
/// does not say.
pub fn last_look(program: &str) -> Look {
    let _looking = LOOKING.lock().unwrap_or_else(PoisonError::into_inner);
    if LOOKED_ENOUGH.load(Ordering::SeqCst) || answers_less(program) {
        return Look::default();
    }
    let args = [help::LOOK_ARG];
    let enough = || LOOKED_ENOUGH.load(Ordering::SeqCst);
    let text = ask_launcher(program, &args, "", LOOK_WAIT, help::MAX_LOOK, enough);
    text.map(|t| Look::read(&t)).unwrap_or_default()
}

/// How long the launcher may take to ask Fenek: he answers in seconds, his spare in some
/// more, and a slow connection carries the log there first.
const ASK_WAIT: Duration = Duration::from_secs(60);

/// Asks Fenek through the launcher, which reads the last game's log and cuts out
/// what is private; `words` are the player's own. Ends early once `stop` is set.
pub fn ask_fenek(program: &str, lang: &str, words: &str, stop: &AtomicBool) -> Reply {
    let _looking = LOOKING.lock().unwrap_or_else(PoisonError::into_inner);
    let enough = || LOOKED_ENOUGH.load(Ordering::SeqCst) || stop.load(Ordering::SeqCst);
    if enough() || answers_less(program) {
        return Reply::Busy;
    }
    let question = Reply::question(lang, words);
    let args = [help::ASK_ARG];
    let text = ask_launcher(program, &args, &question, ASK_WAIT, help::MAX_LOOK, enough);
    text.map_or(Reply::Busy, |t| Reply::read(&t))
}

/// Whether the launcher in `program` is older than this uninstaller, and may take what it
/// is asked for a plain start.
fn answers_less(program: &str) -> bool {
    let exe = Path::new(program).join(LAUNCHER_EXE);
    let version = crate::win::trust::version_text(&exe, "ProductVersion");
    version.is_some_and(|v| crate::version::older(&v))
}

/// Of a question to the launcher that is waited for to its end.
fn never() -> bool {
    false
}

/// Runs the launcher once with `args`, `input` on its standard input and no window; what
/// it prints, a little past `most` bytes at most, or nothing when it is not there, runs
/// longer than `wait` or is told to `stop`.
fn ask_launcher(
    program: &str,
    args: &[&str],
    input: &str,
    wait: Duration,
    most: usize,
    stop: impl Fn() -> bool,
) -> Option<String> {
    use std::io::{Read as _, Write as _};
    use std::process::Stdio;
    let exe = Path::new(program).join(LAUNCHER_EXE);
    if !exe.is_file() {
        return None;
    }
    let mut child = Command::new(&exe)
        .args(args)
        .current_dir(program)
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .ok()?;
    // A few hundred bytes: they fit the pipe, whether it is read or not. Closed at once.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(out) = stdout {
            let _ = out.take(most as u64 + 1).read_to_string(&mut text);
        }
        text
    });
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < wait && !stop() => {
                std::thread::sleep(Duration::from_millis(30));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
}

/// Leaves a note in a kept data folder: what it is, how big, and that it may be
/// deleted. Only in a folder that holds the launcher's data.
pub fn leave_note(target: &Target, lang: crate::ui::text::Lang) {
    use crate::plan::{FolderState, Folders};
    if target.network.is_some() || Disk.state(&target.data) != FolderState::LauncherData {
        return;
    }
    let dir = Path::new(&target.data);
    let bytes = remove::scan(dir, &AtomicBool::new(false)).bytes;
    let note = crate::ui::text::kept_note(lang, bytes);
    let _ = std::fs::write(dir.join(remove::KEPT_NOTE), note.as_bytes());
}

/// Erases the folders; whether all of them are gone. A file another program still
/// holds (an antivirus scan, WebView2 closing its profile) gets a few more tries.
pub fn erase(list: &[String]) -> bool {
    const TRIES: u32 = 5;
    // Gone only when Windows says so: a folder it cannot look at may still be there.
    let gone = |d: &String| matches!(std::fs::symlink_metadata(d), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    for attempt in 0..TRIES {
        for dir in list {
            // remove_dir_all removes a link or junction, never what it points to.
            let _ = std::fs::remove_dir_all(dir);
        }
        if list.iter().all(gone) {
            return true;
        }
        if attempt + 1 < TRIES {
            std::thread::sleep(Duration::from_secs(1 + u64::from(attempt)));
        }
    }
    false
}

/// Removes the launcher's sign-ins and secrets from Credential Manager; whether all
/// of them are gone (none there counts as gone).
pub fn forget_accounts() -> bool {
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    let mut all = true;
    for filter in remove::ACCOUNT_FILTERS {
        // SAFETY: the list Windows gives is read within its bounds and freed once.
        let names: Vec<String> = unsafe {
            let mut count = 0u32;
            let mut list: *mut *mut CREDENTIALW = std::ptr::null_mut();
            if let Err(e) = CredEnumerateW(&HSTRING::from(filter), None, &mut count, &mut list) {
                // None of this kind is not a failure; anything else is.
                if e.code() != ERROR_NOT_FOUND.to_hresult() {
                    all = false;
                }
                continue;
            }
            if list.is_null() {
                continue;
            }
            let names = std::slice::from_raw_parts(list, count as usize)
                .iter()
                .filter(|c| !c.is_null() && (***c).Type == CRED_TYPE_GENERIC)
                .filter_map(|c| (**c).TargetName.to_string().ok())
                .filter(|name| name.ends_with(ACCOUNT_SUFFIX))
                .collect();
            CredFree(list.cast());
            names
        };
        for name in names {
            // SAFETY: a plain call with a name Windows gave.
            if let Err(e) = unsafe { CredDeleteW(&HSTRING::from(name), CRED_TYPE_GENERIC, None) }
                && e.code() != ERROR_NOT_FOUND.to_hresult()
            {
                all = false;
            }
        }
    }
    all
}

/// After this program ends: removes it and the program's folder if nothing else is
/// left there.
pub fn clean_up_later(program: &str) {
    let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|e| e.to_str().map(str::to_owned))
    else {
        return;
    };
    let Some(args) = remove::cleanup_args(&exe, program) else {
        return;
    };
    let cmd = system_cmd();
    // In System32: cmd looks for `ping` in its current folder first, and a temporary
    // folder (C:\Windows\Temp when a management tool runs this as SYSTEM) is one any user
    // may write a `ping.bat` into.
    let folder = cmd.parent().map(Path::to_path_buf).unwrap_or_default();
    let _ = Command::new(&cmd)
        .raw_arg(args)
        .current_dir(folder)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn();
}

/// `cmd.exe` from System32, never one found on the PATH or in this folder.
fn system_cmd() -> PathBuf {
    crate::sys::system_dir()
        .map(|d| Path::new(&d).join("cmd.exe"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"))
}

/// The app list's command line when the NSIS package's installer runs it while it
/// reinstalls (`/S`, `/UPDATE`, `_?=…`): the NSIS uninstaller beside us gets it as
/// it came, and its exit code is ours.
pub fn pass_to_nsis() -> u8 {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        return 12;
    };
    let nsis = dir.join(NSIS_UNINSTALLER);
    if !nsis.is_file() {
        return 12;
    }
    // Our own command line after the program's name and `--uninstall`, untouched:
    // NSIS reads `_?=` unquoted.
    let raw = crate::sys::command_line();
    let Some(tail) = remove::nsis_tail(&raw) else {
        return 1;
    };
    match Command::new(&nsis).raw_arg(tail).status() {
        Ok(status) => status
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .unwrap_or(11),
        Err(_) => 11,
    }
}

/// `--uninstall --silent`: the program and what the launcher made outside its data
/// folder; games, mods, worlds and sign-ins stay, with a note in their folder.
pub fn silent() -> u8 {
    let Some(target) = Target::find() else {
        return 2;
    };
    // A game that runs keeps its files: nothing is removed under it.
    if game_running_for(&target) {
        return 15;
    }
    if let Err(f) = removable(&target.program) {
        return match f {
            Failure::NotInstalled => 12,
            Failure::Stayed(_) => 11,
        };
    }
    // The launcher takes its own things away while it is still there, asking nothing.
    let _ = leave_computer(&target.program, true);
    match remove_program(&target.program) {
        Ok(()) => {
            leave_note(&target, crate::win::shell::system_lang());
            clean_up_later(&target.program);
            0
        }
        Err(Failure::NotInstalled) => 12,
        Err(Failure::Stayed(_)) => 11,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows resolves a folder to its one path: the same for its own path, its
    /// doubled-separator form and the result itself; a missing one, through its
    /// nearest existing parent, to the same path it had.
    #[test]
    fn a_folder_resolves_to_its_one_path() {
        use crate::plan::Folders;
        let dir = std::env::temp_dir().join(format!("setup-real-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = dir.to_str().unwrap().to_owned();
        let real = Disk.real(&text).expect("a folder resolves");
        assert!(!real.starts_with(r"\\"), "{real}");
        assert_eq!(Disk.real(&real).as_deref(), Some(real.as_str()));
        let doubled = text.replacen('\\', r"\\", 2);
        assert_eq!(Disk.real(&doubled).as_deref(), Some(real.as_str()));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(Disk.real(&text).as_deref(), Some(real.as_str()));
    }

    /// A junction that leads nowhere is there but has no real path: neither it nor a
    /// folder under it resolves to its parent instead.
    #[test]
    fn a_broken_junction_has_no_real_path() {
        use crate::plan::Folders;
        let base = std::env::temp_dir().join(format!("setup-broken-{}", std::process::id()));
        let (target, link) = (base.join("target"), base.join("link"));
        std::fs::create_dir_all(&target).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success(), "mklink /J");
        std::fs::remove_dir(&target).unwrap();
        let link_s = link.to_str().unwrap().to_owned();
        assert!(Disk.exists(&link_s));
        assert_eq!(Disk.real(&link_s), None);
        assert_eq!(Disk.real(&format!(r"{link_s}\Fenek Launcher")), None);
        std::fs::remove_dir(&link).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// A run record naming this test's own process: running while the program
    /// matches, not for another program or a process that is gone.
    #[test]
    fn a_running_game_is_its_process_with_its_program() {
        let data = std::env::temp_dir().join(format!("setup-game-{}", std::process::id()));
        std::fs::create_dir_all(data.join("locks")).unwrap();
        let data_s = data.to_str().unwrap().to_owned();
        let write = |pid: u32, exe: &str| {
            let record = serde_json::json!({ "pid": pid, "executable": exe }).to_string();
            std::fs::write(remove::active_run_file(&data_s), record).unwrap();
        };
        assert!(!game_running(&data_s));
        let me = std::env::current_exe().unwrap();
        write(std::process::id(), me.to_str().unwrap());
        assert!(game_running(&data_s));
        write(std::process::id(), r"C:\Other\javaw.exe");
        assert!(!game_running(&data_s));
        write(u32::MAX - 3, me.to_str().unwrap());
        assert!(!game_running(&data_s));
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// A launcher's folder with its programs, `launcher.exe` a real one.
    fn installed(name: &str) -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let system = PathBuf::from(sys::system_dir().unwrap());
        std::fs::copy(system.join("cmd.exe"), dir.join(LAUNCHER_EXE)).unwrap();
        for other in [NSIS_UNINSTALLER, moved::UNINSTALLER] {
            std::fs::write(dir.join(other), "no program").unwrap();
        }
        let program = dir.to_str().unwrap().to_owned();
        (dir, program)
    }

    /// Opened so that nobody may remove or rename it, as an antivirus does.
    fn held(path: &Path) -> std::fs::File {
        crate::win::trust::open_locked(path).unwrap()
    }

    #[test]
    fn a_launcher_held_for_a_moment_is_removed() {
        let (dir, program) = installed("held-moment");
        let file = held(&dir.join(LAUNCHER_EXE));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            drop(file);
        });
        assert_eq!(finish(&program, Ran::Well, Duration::from_secs(8)), Ok(()));
        release.join().unwrap();
        assert!(!dir.join(LAUNCHER_EXE).exists());
        assert!(!dir.join(NSIS_UNINSTALLER).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The code names how the package's uninstaller ended and Windows' word on the file.
    #[test]
    fn a_launcher_held_for_good_stays_with_its_code() {
        let (dir, program) = installed("held-good");
        let file = held(&dir.join(LAUNCHER_EXE));
        let wait = Duration::from_millis(400);
        for (ran, letter) in [(Ran::Well, 'E'), (Ran::Error(Some(2)), 'X')] {
            let stayed = finish(&program, ran, wait);
            assert_eq!(stayed, Err(Failure::Stayed(Some(Code(letter, 32)))));
        }
        // The rest is there still, for another try.
        assert!(dir.join(NSIS_UNINSTALLER).exists());
        assert_eq!(removable(&program), Ok(()));
        drop(file);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// One that runs and has no window to be found by is put aside once the package has
    /// taken everything else, and stays while it has not.
    #[test]
    fn a_running_launcher_is_renamed_after_the_package() {
        let (dir, program) = installed("runs");
        let mut child = Command::new(dir.join(LAUNCHER_EXE))
            // Waits for a command that never comes.
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .unwrap();
        let wait = Duration::from_millis(400);
        let stayed = finish(&program, Ran::Missing, wait);
        assert_eq!(stayed, Err(Failure::Stayed(Some(Code('N', 5)))));
        assert!(dir.join(LAUNCHER_EXE).exists());
        assert_eq!(finish(&program, Ran::Well, wait), Ok(()));
        assert!(!dir.join(LAUNCHER_EXE).exists());
        assert!(dir.join(remove::LAUNCHER_OLD).exists());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(erase(&[program]));
    }

    /// A package's uninstaller that Windows does not start, or that is gone: the program
    /// goes all the same, and a file of the player's stays.
    #[test]
    fn without_the_packages_uninstaller_the_program_goes() {
        let (dir, program) = installed("no-package");
        std::fs::write(dir.join("mine.txt"), "mine").unwrap();
        std::fs::write(dir.join(remove::LAUNCHER_OLD), "old").unwrap();
        assert_eq!(run_package(&program), Ran::Blocked(None));
        assert_eq!(remove_program(&program), Ok(()));
        let left = |dir: &Path| {
            let names = std::fs::read_dir(dir).unwrap();
            let mut names: Vec<_> = names.map(|e| e.unwrap().file_name()).collect();
            names.sort();
            names
        };
        assert_eq!(left(&dir), [moved::UNINSTALLER, "mine.txt"]);
        std::fs::remove_dir_all(&dir).unwrap();

        let (dir, program) = installed("no-package");
        std::fs::remove_file(dir.join(NSIS_UNINSTALLER)).unwrap();
        assert_eq!(run_package(&program), Ran::Missing);
        assert_eq!(remove_program(&program), Ok(()));
        assert_eq!(left(&dir), [moved::UNINSTALLER]);
        assert_eq!(remove_program(&program), Err(Failure::NotInstalled));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Another program's `launcher.exe` and `uninstall.exe` beside a renamed copy of this
    /// one are not ours.
    #[test]
    fn another_programs_launcher_is_not_removed() {
        let (dir, program) = installed("theirs");
        std::fs::remove_file(dir.join(moved::UNINSTALLER)).unwrap();
        assert_eq!(remove_program(&program), Err(Failure::NotInstalled));
        assert!(dir.join(NSIS_UNINSTALLER).exists());
        assert!(dir.join(LAUNCHER_EXE).exists());
        std::fs::remove_file(dir.join(NSIS_UNINSTALLER)).unwrap();
        assert_eq!(remove_program(&program), Err(Failure::NotInstalled));
        assert!(dir.join(LAUNCHER_EXE).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
