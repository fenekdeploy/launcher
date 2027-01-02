//! Removing the launcher (stage 4), decided as text and tested on every system.
//!
//! The NSIS package's own uninstaller still removes the program, its shortcuts and
//! the entry in Windows' app list. Ours, `launcher-uninstall.exe` beside the launcher
//! (the package puts it there and points the app list at it), adds the window, waits
//! for a running game, and on request erases the games, mods and worlds wherever the
//! player moved them and the accounts' sign-ins in Windows.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::choices;
use crate::plan::{Env, FolderState, Folders, LAUNCHER_EXE};
use crate::winpath;

/// The NSIS package's own uninstaller in the program's folder.
pub const NSIS_UNINSTALLER: &str = "uninstall.exe";
/// A `launcher.exe` that could not be removed or replaced while it ran.
pub const LAUNCHER_OLD: &str = "launcher.exe.old";
/// What an install or an update cut short leaves beside the programs
/// (`src-tauri/nsis/hooks.nsh`).
pub const LEFTOVERS: [&str; 4] = [
    "launcher.exe.new",
    LAUNCHER_OLD,
    "launcher-uninstall.exe.new",
    "launcher-uninstall.exe.old",
];

/// The launcher's secrets in Windows' Credential Manager: `keyring` names them
/// `<key>.<service>`, with the keys `msa-refresh:<profile>` (`src-tauri/src/auth`), the
/// launcher account's `launcher-account-refresh:<account>`, the keys for accounts this
/// device may give back `known-devices`, the worlds' `worlds-device-key`, the
/// cloud sign-ins `cloud-refresh:<cloud>:<account>` and the passwords of
/// the mod sandbox's accounts `game-sandbox:<account>`; up to 1.2.8 the launcher
/// account's and the clouds' had no `:<account>`. Windows filters by a prefix only, so
/// each is asked for on its own, and the service at a name's end is checked after.
pub(crate) const ACCOUNT_FILTERS: [&str; 6] = [
    "msa-refresh:*",
    "launcher-account-refresh*",
    "known-devices.to.fenek.launcher",
    "worlds-device-key.to.fenek.launcher",
    "cloud-refresh:*",
    "game-sandbox:*",
];

/// Longest path read from the launcher's pointer file.
pub const MAX_PATH_LEN: usize = 1024;
/// Largest pointer or run record read.
const MAX_SMALL_FILE: u64 = 64 * 1024;
/// Entries looked at when counting a data folder: a bigger one shows what was counted.
const MAX_ENTRIES: u64 = 5_000_000;

/// A small file's text, if it is a plain file of at most 64 KB.
pub fn small_file(path: &Path) -> Option<String> {
    bounded_file(path, MAX_SMALL_FILE)
}

/// A file's text, if it is a plain file (no link) of at most `max` bytes.
pub fn bounded_file(path: &Path, max: u64) -> Option<String> {
    use std::io::Read;
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    // Read no more than allowed even if it grew since.
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= max).then_some(text)
}

/// A launcher file as read: not there, its text, or unknown (there, but unreadable,
/// too large or no plain file), which is never taken for "not there".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    Missing,
    Text(String),
    Unknown,
}

impl Read {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// A file's text as [`Read`]: only a file that is not there is [`Read::Missing`].
pub fn read_bounded(path: &Path, max: u64) -> Read {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Read::Missing,
        Err(_) => Read::Unknown,
        Ok(_) => bounded_file(path, max).map_or(Read::Unknown, Read::Text),
    }
}

/// A full path on a lettered drive as the launcher wrote it, in its one written form
/// (`winpath::normalize`: doubled separators collapsed, no `.`, `..`, trailing dot or
/// space, reserved name, control character or share), at most 1024 characters.
fn usable_path(text: &str) -> Option<String> {
    winpath::normalize_up_to(text, MAX_PATH_LEN).ok()
}

/// The file beside the launcher that keeps its data beside it too.
pub const PORTABLE_MARKER: &str = "portable.txt";
/// Where portable mode keeps the data, in the program's folder.
pub const PORTABLE_DATA: &str = "launcher-data";

/// Where the launcher keeps games, mods and worlds now, as it decides it: in
/// portable mode beside it, else the folder its pointer names
/// (`data-location.json`), else the default one.
pub fn data_dir(env: &Env, program: &str, portable: bool, pointer: Option<&str>) -> String {
    if portable {
        return winpath::join(program, PORTABLE_DATA);
    }
    // Read as the launcher reads it (`location::Pointer`): a pointer it would not
    // take leaves the default folder, here too.
    pointer
        .and_then(crate::plan::pointer_path)
        .unwrap_or_else(|| env.default_data_dir())
}

/// The folder a pointer names when it is a network share (`\\\\server\\share\\…`), which
/// the launcher takes and the installer does not: games may be there, so nothing is
/// offered for erasing, no statistics are sent (the settings there are not read), and
/// a game started from there is waited for. `None` for every other pointer.
pub fn network_data(pointer: Option<&str>) -> Option<String> {
    let text = pointer?;
    if crate::plan::pointer_path(text).is_some() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    v.get("schemaVersion")?.as_u64()?;
    let path = v.get("path")?.as_str()?.trim_end_matches(['\\', '/']);
    let rest = path.strip_prefix("\\\\")?;
    let parts: Vec<&str> = rest.split(['\\', '/']).collect();
    let plain = |p: &&str| {
        !p.is_empty()
            && *p != "."
            && *p != ".."
            && !p.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c))
    };
    (path.chars().count() <= MAX_PATH_LEN && parts.len() >= 2 && parts.iter().all(plain))
        .then(|| format!("\\\\{}", parts.join("\\")))
}

/// The pointer file's path.
pub fn pointer_file(env: &Env) -> String {
    winpath::join(&env.config_dir(), choices::POINTER_FILE)
}

/// A folder that may be erased as the launcher's data: it holds the launcher's data,
/// and it is no drive root, nothing of Windows, and neither a folder of the user
/// (profile, Desktop, Documents…) nor one that holds such a folder.
pub fn erasable_data(env: &Env, dir: &str, folders: &dyn Folders) -> bool {
    let Some(dir) = usable_path(dir) else {
        return false;
    };
    // As Windows resolves it too, so that a short 8.3 name or another spelling of a
    // protected folder is still that folder; unresolved, it is not erased.
    let Some(real) = folders.real(&dir) else {
        return false;
    };
    let forms = [dir.as_str(), real.as_str()];
    let protected = env
        .shared
        .iter()
        .chain([&env.local_appdata, &env.appdata, &env.windir])
        .flat_map(|s| {
            let resolved = folders.real(s);
            [usable_path(s), resolved]
        })
        .flatten()
        .any(|s| forms.iter().any(|f| winpath::within(&s, f)));
    let windows = [usable_path(&env.windir), folders.real(&env.windir)]
        .into_iter()
        .flatten()
        .any(|w| forms.iter().any(|f| winpath::within(f, &w)));
    !protected && !windows && folders.state(&dir) == FolderState::LauncherData
}

/// What "Remove everything" erases: the data folder if [`erasable_data`], and, unless the
/// launcher is portable (its data beside it, the own folder another install's), the
/// launcher's own folder (`FenekData`: data by default, configuration).
pub fn erase_list(env: &Env, data: &str, portable: bool, folders: &dyn Folders) -> Vec<String> {
    let mut list = Vec::new();
    if erasable_data(env, data, folders) {
        list.push(data.to_owned());
    }
    if portable {
        return list;
    }
    let own = env.own_dir();
    if !list.iter().any(|d| winpath::same(d, &own)) && folders.exists(&own) {
        list.push(own);
    }
    list
}

/// What a data folder holds, as the warning before erasing it says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scan {
    pub bytes: u64,
    pub worlds: u32,
    pub screenshots: u32,
    pub backups: u32,
}

/// The entries of `dir` if it is a real folder: a link or junction to elsewhere
/// lists nothing.
fn entries(dir: &Path) -> impl Iterator<Item = fs::DirEntry> {
    let real = fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    real.then(|| fs::read_dir(dir).ok())
        .flatten()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
}

/// Real folders in `dir`: a link or junction counts as nothing.
fn folders_in(dir: &Path) -> impl Iterator<Item = std::path::PathBuf> {
    entries(dir)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| e.path())
}

fn files_in(dir: &Path, ext: Option<&str>) -> u32 {
    let n = entries(dir)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            ext.is_none_or(|x| {
                e.path()
                    .extension()
                    .is_some_and(|got| got.eq_ignore_ascii_case(x))
            })
        })
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Bytes under `dir`, links not followed; stops at [`MAX_ENTRIES`] or when canceled.
fn bytes_under(dir: &Path, cancel: &AtomicBool) -> u64 {
    let (mut total, mut seen) = (0u64, 0u64);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in entries(&next) {
            seen += 1;
            if seen > MAX_ENTRIES || (seen % 4096 == 0 && cancel.load(Ordering::Relaxed)) {
                return total;
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

/// Counts what the launcher keeps in `dir`: installations' worlds and screenshots,
/// hosted worlds and backups.
pub fn scan(dir: &Path, cancel: &AtomicBool) -> Scan {
    let mut s = Scan::default();
    for instance in folders_in(&dir.join("instances")) {
        let game = instance.join("game");
        s.worlds = s
            .worlds
            .saturating_add(count(folders_in(&game.join("saves")).count()));
        s.screenshots = s
            .screenshots
            .saturating_add(files_in(&game.join("screenshots"), Some("png")));
    }
    let hosted = folders_in(&dir.join("worlds"))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n != "backups" && n != "deleted")
        })
        .count();
    s.worlds = s.worlds.saturating_add(count(hosted));
    s.backups = files_in(&dir.join("backups").join("snapshots"), Some("json"));
    s.bytes = bytes_under(dir, cancel);
    s
}

/// The game the launcher started, from `locks/active-run.json`: its process id and
/// program. Whether it still runs is Windows' to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveRun {
    pub pid: u32,
    pub executable: String,
}

pub fn active_run(text: &str) -> Option<ActiveRun> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let pid = u32::try_from(v.get("pid")?.as_u64()?).ok()?;
    let executable = v.get("executable")?.as_str()?;
    (pid != 0 && !executable.is_empty() && executable.len() <= MAX_PATH_LEN).then(|| ActiveRun {
        pid,
        executable: executable.to_owned(),
    })
}

/// The run record's path in a data folder.
pub fn active_run_file(data: &str) -> String {
    winpath::join(&winpath::join(data, "locks"), "active-run.json")
}

/// Whether a command line is the NSIS uninstaller's (`/S`, `/UPDATE`, `/P`, `_?=…`):
/// the NSIS package's installer runs the app list's uninstaller so when it reinstalls,
/// and gets the NSIS uninstaller's own behavior. NSIS writes `_?=` last and unquoted,
/// so a folder with a space comes split over several arguments: whatever follows it
/// belongs to it.
pub fn nsis_style(args: &[String]) -> bool {
    let switches = args
        .iter()
        .position(|a| a.starts_with("_?="))
        .map_or(args, |i| &args[..i]);
    !args.is_empty() && switches.iter().all(|a| a.starts_with('/'))
}

/// What follows `--uninstall` on a raw Windows command line, after the program's own
/// name (quoted or not), for the NSIS uninstaller as it came.
pub fn nsis_tail(raw: &str) -> Option<&str> {
    let raw = raw.trim_start();
    let after_name = match raw.strip_prefix('"') {
        Some(rest) => &rest[rest.find('"')? + 1..],
        None => raw.find(' ').map_or("", |i| &raw[i..]),
    };
    let rest = after_name.trim_start().strip_prefix("--uninstall")?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

/// Arguments for `cmd.exe` that remove the uninstaller and the program's folder once
/// it has exited (a running program cannot remove itself). Nothing goes while a
/// launcher is in the folder: it was installed again meanwhile, and the file of this name
/// is the new one's. A repair or an update from this very window has renamed the running
/// uninstaller to `<name>.old` (`moved`), and a launcher that still ran was renamed the
/// same way; those files go too. The command gets the
/// paths as they were checked, in their one written form. `None` for a path that `cmd`
/// would read as something else (`%`, a quote), and for a program that is not a file
/// inside the folder: `del` of a folder empties it.
pub fn cleanup_args(exe: &str, dir: &str) -> Option<String> {
    let plain = |p: &str| usable_path(p).filter(|p| !p.contains(['%', '"', '!', '^']));
    let (exe, dir) = (plain(exe)?, plain(dir)?);
    if !winpath::within(&exe, &dir) || winpath::within(&dir, &exe) {
        return None;
    }
    // Two seconds for this process to end, then the files; five more for each that was
    // still held (a slow exit, an antivirus scan); then the folder if empty. Each `if`
    // stands in brackets of its own: `cmd` counts what follows it after `&` as part of it,
    // and the folder stayed whenever the file went at the first try.
    let old = format!("{exe}{}", crate::moved::OLD);
    let unless = format!("if not exist \"{dir}\\{LAUNCHER_EXE}\"");
    let remove = format!("({unless} del /f /q \"{exe}\" \"{old}\")");
    let launcher = format!("{dir}\\{LAUNCHER_OLD}");
    let remove_launcher = format!("({unless} del /f /q \"{launcher}\")");
    let again = |file: &str, remove: &str| {
        format!("(if exist \"{file}\" (ping -n 6 127.0.0.1 >nul & {remove}))")
    };
    Some(format!(
        "/d /q /v:off /c \"ping -n 3 127.0.0.1 >nul & {remove} & {} & {} & {remove_launcher} & {} & rmdir \"{dir}\"\"",
        again(&exe, &remove),
        again(&old, &remove),
        again(&launcher, &remove_launcher),
    ))
}

/// The launcher's own run that takes away what it made outside its data folder before
/// the program goes (`src-tauri/src/leave.rs`).
pub const LEAVE_ARG: &str = "--leave-computer";
/// After it, from a silent uninstall: the launcher asks nothing (no administrator).
pub const LEAVE_QUIET_ARG: &str = "--quiet";
/// The note left in a kept data folder; the launcher removes it when it starts there.
pub const KEPT_NOTE: &str = "launcher-removed.txt";
/// The longest answer read from the launcher's run.
pub const MAX_REPORT: usize = 4096;

/// What the launcher's run says stayed: tiles in Steam while it was open, and the mod
/// sandbox's hidden accounts when an administrator did not let them go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Left {
    pub steam_open: u32,
    pub game_accounts: u32,
}

/// The launcher's answer, one line of JSON; anything else reads as nothing left that
/// we know of.
pub fn left_report(text: &str) -> Left {
    let report = (text.len() <= MAX_REPORT)
        .then(|| serde_json::from_str::<serde_json::Value>(text.trim()).ok())
        .flatten();
    let count = |key: &str| {
        report
            .as_ref()
            .and_then(|v| v.get(key)?.as_u64())
            .map_or(0, |n| u32::try_from(n.min(10_000)).unwrap_or(0))
    };
    Left {
        steam_open: count("steamOpen"),
        game_accounts: count("gameAccountsLeft"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env() -> Env {
        Env {
            local_appdata: r"C:\Users\Alex\AppData\Local".into(),
            appdata: r"C:\Users\Alex\AppData\Roaming".into(),
            windir: r"C:\Windows".into(),
            shared: vec![
                r"C:\Program Files".into(),
                r"C:\Users\Alex".into(),
                r"C:\Users\Alex\Desktop".into(),
                r"D:\Documents".into(),
            ],
            program_files: vec![r"C:\Program Files".into()],
            installed_dir: Some(r"C:\Users\Alex\AppData\Local\Launcher".into()),
            java_place: None,
        }
    }

    /// Folders and their states, and other names Windows resolves to a folder (an 8.3
    /// short name, a link).
    struct Fake(HashMap<String, FolderState>, HashMap<String, String>);

    impl Folders for Fake {
        fn state(&self, path: &str) -> FolderState {
            let path = self.real(path).unwrap_or_else(|| path.to_owned());
            self.0
                .get(&path.to_lowercase())
                .copied()
                .unwrap_or(FolderState::Missing)
        }
        fn exists(&self, path: &str) -> bool {
            self.state(path) != FolderState::Missing
        }
        fn real(&self, path: &str) -> Option<String> {
            let key = path.to_lowercase();
            if let Some(real) = self.1.get(&key) {
                return Some(real.clone());
            }
            self.0.contains_key(&key).then(|| path.to_owned())
        }
    }

    fn fake(list: &[(&str, FolderState)]) -> Fake {
        Fake(
            list.iter().map(|(p, s)| (p.to_lowercase(), *s)).collect(),
            HashMap::new(),
        )
    }

    const P: &str = r"C:\Users\Alex\AppData\Local\Launcher";

    #[test]
    fn a_network_share_is_known_as_one() {
        let p = |path: &str| {
            format!(
                r#"{{"schemaVersion":1,"path":{}}}"#,
                serde_json::json!(path)
            )
        };
        assert_eq!(
            network_data(Some(&p(r"\\nas\games\Fenek\"))),
            Some(r"\\nas\games\Fenek".to_owned())
        );
        assert_eq!(
            network_data(Some(&p(r"\\nas\games"))),
            Some(r"\\nas\games".to_owned())
        );
        for no in [
            r"D:\Games\Fenek",
            r"\\nas",
            r"\\?\C:\x",
            r"\\.\pipe\x",
            r"\\nas\..\x",
            r"\\nas\a:b",
            r"\\nas\\x",
            "relative",
        ] {
            assert_eq!(network_data(Some(&p(no))), None, "{no}");
        }
        assert_eq!(network_data(Some(r#"{"path":"\\\\nas\\g"}"#)), None);
        assert_eq!(network_data(Some("junk")), None);
        assert_eq!(network_data(None), None);
    }

    #[test]
    fn the_portable_marker_says_what_the_launcher_writes() {
        let launcher = include_str!("../../../src-tauri/src/location.rs");
        let launcher_catalog: serde_json::Value =
            serde_json::from_str(include_str!("../../../src/locales/messages/en.json")).unwrap();
        let expected = launcher_catalog["ui"]["native"]["files"]["portableMarker"]
            .as_str()
            .expect("ui.native.files.portableMarker");
        assert_eq!(crate::ui::text::Lang::En.words().portable_marker, expected);
        assert!(launcher.contains(r#"crate::i18n::t(language, "files.portableMarker")"#));
        assert_eq!(PORTABLE_MARKER, "portable.txt");
        assert!(launcher.contains(r#"PORTABLE_MARKER: &str = "portable.txt""#));
        assert!(launcher.contains(r#"PORTABLE_DATA_DIR: &str = "launcher-data""#));
        assert_eq!(PORTABLE_DATA, "launcher-data");
        // The launcher's own folder is the one the installer writes into.
        let own = format!(r#"OWN_FOLDER: &str = "{}""#, crate::plan::OWN_FOLDER);
        assert!(launcher.contains(&own), "{own}");
    }

    #[test]
    fn portable_data_stays_beside_the_launcher() {
        let e = env();
        let pointer = r#"{"path":"D:\\Games"}"#;
        let data = data_dir(&e, P, true, Some(pointer));
        assert_eq!(data, r"C:\Users\Alex\AppData\Local\Launcher\launcher-data");
        let folders = fake(&[
            (data.as_str(), FolderState::LauncherData),
            (
                r"C:\Users\Alex\AppData\Local\FenekData",
                FolderState::LauncherData,
            ),
        ]);
        // Only its own data: the folders under the identifier are another install's.
        assert_eq!(erase_list(&e, &data, true, &folders), vec![data.clone()]);
    }

    #[test]
    fn the_pointer_names_the_data_folder() {
        let e = env();
        let default = r"C:\Users\Alex\AppData\Local\FenekData";
        assert_eq!(data_dir(&e, P, false, None), default);
        assert_eq!(
            data_dir(
                &e,
                P,
                false,
                Some(r#"{"schemaVersion":1,"path":"D:\\Games\\Fenek\\"}"#)
            ),
            r"D:\Games\Fenek"
        );
        // Junk, a share, a relative or climbing path: the default folder.
        for junk in [
            "",
            "garbage",
            r#"{"path":5}"#,
            r#"{"path":"\\\\server\\share"}"#,
            r#"{"path":"Games"}"#,
            r#"{"path":"D:\\Games\\..\\Windows"}"#,
            r#"{"path":"D:\\"}"#,
            r#"{"path":"D:\\Ga\u0007mes"}"#,
        ] {
            assert_eq!(data_dir(&e, P, false, Some(junk)), default, "{junk}");
        }
        let long = format!(r#"{{"path":"D:\\{}"}}"#, "a".repeat(2000));
        assert_eq!(data_dir(&e, P, false, Some(&long)), default);
    }

    #[test]
    fn only_the_launchers_own_data_is_erased() {
        let e = env();
        let data = FolderState::LauncherData;
        let folders = fake(&[
            (r"D:\Games\Fenek", data),
            (r"D:\Other", FolderState::Other),
            (r"C:\Users\Alex", data),
            (r"C:\Users\Alex\Desktop", data),
            (r"C:\Users", data),
            (r"C:\Windows\Temp\x", data),
            (r"C:\Users\Alex\AppData\Local\FenekData", data),
        ]);
        assert!(erasable_data(&e, r"D:\Games\Fenek", &folders));
        // Not the launcher's data, or a folder of the user, or one holding one.
        for no in [
            r"D:\Other",
            r"D:\Missing",
            r"C:\Users\Alex",
            r"C:\Users\Alex\Desktop",
            r"C:\Users",
            r"C:\Windows\Temp\x",
            r"D:\",
            r"\\server\share\x",
        ] {
            assert!(!erasable_data(&e, no, &folders), "{no}");
        }
        assert_eq!(
            erase_list(&e, r"D:\Games\Fenek", false, &folders),
            vec![
                r"D:\Games\Fenek".to_owned(),
                r"C:\Users\Alex\AppData\Local\FenekData".to_owned(),
            ]
        );
        // A pointer at a user's folder erases only our own folder.
        assert_eq!(
            erase_list(&e, r"C:\Users\Alex", false, &folders),
            vec![r"C:\Users\Alex\AppData\Local\FenekData".to_owned()]
        );
        // The default folder is listed once.
        assert_eq!(
            erase_list(
                &e,
                r"C:\Users\Alex\AppData\Local\FenekData",
                false,
                &folders
            )
            .len(),
            1
        );
    }

    /// Other spellings of a protected folder are that folder: a doubled separator, a
    /// trailing dot or space, a short 8.3 name; and a folder Windows cannot resolve is
    /// not erased.
    #[test]
    fn other_spellings_of_a_protected_folder_are_not_erased() {
        let e = env();
        let data = FolderState::LauncherData;
        let mut folders = fake(&[
            (r"C:\Users\Alex", data),
            (r"C:\Users\Alex\Desktop", data),
            (r"D:\Games\Fenek", data),
            (r"C:\Windows\Temp\x", data),
        ]);
        for (short, long) in [
            (r"c:\users\alexan~1", r"C:\Users\Alex"),
            (r"c:\users\alexan~1\deskto~1", r"C:\Users\Alex\Desktop"),
            (r"c:\progra~1", r"C:\Program Files"),
            (r"d:\games\fenek~1", r"D:\Games\Fenek"),
            (r"c:\window~1\temp\x", r"C:\Windows\Temp\x"),
            (r"d:\linkup", r"C:\Users\Alex"),
        ] {
            folders.1.insert(short.to_owned(), long.to_owned());
        }
        for no in [
            r"C:\Users\\Alex",
            r"C:\Users\Alex.",
            r"C:\Users\Alex ",
            r"C:\Users\Alex\.",
            r"C:\Users\ALEXAN~1",
            r"C:\Users\ALEXAN~1\DESKTO~1",
            r"C:\WINDOW~1\Temp\x",
            r"D:\linkup",
            r"D:\Games\Unresolved",
        ] {
            assert!(!erasable_data(&e, no, &folders), "{no}");
        }
        // The launcher's own data by any name Windows gives it is still erasable.
        assert!(erasable_data(&e, r"D:\Games\\Fenek", &folders));
        assert!(erasable_data(&e, r"D:\GAMES\FENEK~1", &folders));
        // A protected folder named by its short name in the system's list.
        let mut short_env = env();
        short_env.shared.push(r"D:\GAMES\FENEK~1".into());
        assert!(!erasable_data(&short_env, r"D:\Games\Fenek", &folders));
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("setup-remove-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(path: std::path::PathBuf, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn counts_worlds_screenshots_and_backups() {
        let dir = temp("scan");
        let cancel = AtomicBool::new(false);
        assert_eq!(scan(&dir, &cancel), Scan::default());
        put(dir.join("instances/a/game/saves/One/level.dat"), 100);
        put(dir.join("instances/a/game/saves/Two/level.dat"), 100);
        put(dir.join("instances/a/game/screenshots/1.png"), 1000);
        put(dir.join("instances/a/game/screenshots/2.PNG"), 1000);
        put(dir.join("instances/a/game/screenshots/notes.txt"), 10);
        put(dir.join("instances/b/game/saves/Three/level.dat"), 100);
        put(dir.join("worlds/0d1e/world.json"), 50);
        put(dir.join("worlds/backups/x.zip"), 50);
        put(dir.join("worlds/deleted/y.zip"), 50);
        put(dir.join("backups/snapshots/1.json"), 20);
        put(dir.join("backups/snapshots/2.json"), 20);
        put(dir.join("backups/objects/ab/abc"), 500);
        let s = scan(&dir, &cancel);
        assert_eq!((s.worlds, s.screenshots, s.backups), (4, 2, 2), "{s:?}");
        assert_eq!(s.bytes, 100 * 3 + 1000 * 2 + 10 + 50 * 3 + 20 * 2 + 500);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed_when_counting() {
        let dir = temp("links");
        let outside = temp("links-outside");
        put(outside.join("big.bin"), 10_000);
        put(outside.join("saves/World/level.dat"), 10);
        std::os::unix::fs::symlink(&outside, dir.join("elsewhere")).unwrap();
        fs::create_dir_all(dir.join("instances/a/game")).unwrap();
        std::os::unix::fs::symlink(outside.join("saves"), dir.join("instances/a/game/saves"))
            .unwrap();
        let s = scan(&dir, &AtomicBool::new(false));
        assert_eq!((s.bytes, s.worlds), (0, 0), "{s:?}");
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn reads_the_running_game() {
        let record = r#"{"schemaVersion":1,"runId":"x","instanceId":"y","pid":4242,"processStart":1,"executable":"D:\\Games\\runtime\\javaw.exe","startedAt":"2026-11-01T00:00:00Z"}"#;
        assert_eq!(
            active_run(record),
            Some(ActiveRun {
                pid: 4242,
                executable: r"D:\Games\runtime\javaw.exe".into()
            })
        );
        for junk in [
            "",
            "{}",
            r#"{"pid":0,"executable":"x"}"#,
            r#"{"pid":-1,"executable":"x"}"#,
            r#"{"pid":99999999999,"executable":"x"}"#,
            r#"{"pid":5,"executable":""}"#,
            r#"{"pid":"5","executable":"x"}"#,
        ] {
            assert_eq!(active_run(junk), None, "{junk}");
        }
        assert_eq!(
            active_run_file(r"D:\Games"),
            r"D:\Games\locks\active-run.json"
        );
    }

    #[test]
    fn tells_the_nsis_command_line() {
        let a = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(nsis_style(&a(&["/S", "/UPDATE", r"_?=C:\Program Files\x"])));
        // As Windows splits the command line: the unquoted folder with spaces.
        assert!(nsis_style(&a(&[
            "/UPDATE",
            r"_?=C:\Users\Alex\AppData\Local\Fenek",
            "Launcher"
        ])));
        assert!(nsis_style(&a(&[
            r"_?=C:\Program",
            "Files",
            "(x86)\\Fenek",
            "Launcher"
        ])));
        assert!(!nsis_style(&a(&["/S", "Launcher", r"_?=C:\x"])));
        assert!(nsis_style(&a(&["/P"])));
        assert!(!nsis_style(&a(&[])));
        assert!(!nsis_style(&a(&["/S", "--silent"])));
    }

    #[test]
    fn passes_on_what_follows_uninstall() {
        assert_eq!(
            nsis_tail(
                r#""C:\a --uninstall b\launcher-uninstall.exe" --uninstall /S /UPDATE _?=C:\a b"#
            ),
            Some(r"/S /UPDATE _?=C:\a b")
        );
        assert_eq!(
            nsis_tail(r"C:\x\launcher-uninstall.exe --uninstall /S"),
            Some("/S")
        );
        assert_eq!(nsis_tail(r#""C:\x\u.exe" --uninstall"#), Some(""));
        assert_eq!(nsis_tail(r#""C:\x\u.exe" --uninstallX /S"#), None);
        assert_eq!(nsis_tail(r#""C:\x\u.exe" /S"#), None);
        assert_eq!(nsis_tail(r#""C:\x\u.exe"#), None);
    }

    #[test]
    fn the_cleanup_touches_only_our_folder() {
        let dir = r"C:\Users\Alex\AppData\Local\Launcher";
        let exe = r"C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe";
        assert_eq!(
            cleanup_args(exe, dir).as_deref(),
            Some(
                r#"/d /q /v:off /c "ping -n 3 127.0.0.1 >nul & (if not exist "C:\Users\Alex\AppData\Local\Launcher\launcher.exe" del /f /q "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe" "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe.old") & (if exist "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe" (ping -n 6 127.0.0.1 >nul & (if not exist "C:\Users\Alex\AppData\Local\Launcher\launcher.exe" del /f /q "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe" "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe.old"))) & (if exist "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe.old" (ping -n 6 127.0.0.1 >nul & (if not exist "C:\Users\Alex\AppData\Local\Launcher\launcher.exe" del /f /q "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe" "C:\Users\Alex\AppData\Local\Launcher\launcher-uninstall.exe.old"))) & (if not exist "C:\Users\Alex\AppData\Local\Launcher\launcher.exe" del /f /q "C:\Users\Alex\AppData\Local\Launcher\launcher.exe.old") & (if exist "C:\Users\Alex\AppData\Local\Launcher\launcher.exe.old" (ping -n 6 127.0.0.1 >nul & (if not exist "C:\Users\Alex\AppData\Local\Launcher\launcher.exe" del /f /q "C:\Users\Alex\AppData\Local\Launcher\launcher.exe.old"))) & rmdir "C:\Users\Alex\AppData\Local\Launcher"""#
            )
        );
        // Anything cmd would read: nothing is run.
        assert_eq!(cleanup_args(r"C:\A%PATH%\x.exe", r"C:\A%PATH%"), None);
        assert_eq!(cleanup_args(r"C:\A!x!\x.exe", r"C:\A!x!"), None);
        assert_eq!(cleanup_args(r"C:\A^\x.exe", r"C:\A^"), None);
        // Another way to write the same paths gives the same command: what was checked is
        // what runs, and no line break or `/` reaches `cmd`.
        assert_eq!(
            cleanup_args(
                "c:/Users/Alex\\AppData\\Local\\Launcher\\\\launcher-uninstall.exe\r\n",
                "c:/Users/Alex\\AppData\\Local\\Launcher\\\r\n"
            ),
            cleanup_args(exe, dir)
        );
        // The folder itself is no program: `del` would empty it.
        assert_eq!(cleanup_args(dir, dir), None);
        assert_eq!(cleanup_args(&dir.to_uppercase(), dir), None);
        // The program must be in the folder, and the folder not a root.
        assert_eq!(cleanup_args(r"C:\Other\x.exe", dir), None);
        assert_eq!(cleanup_args(r"C:\x.exe", r"C:\"), None);
        // `&` and spaces stay inside the quotes.
        assert!(cleanup_args(r"C:\A & B\x.exe", r"C:\A & B").is_some());
    }

    /// Windows' own `cmd` on it: the uninstaller goes with the empty folder, and stays
    /// beside a launcher installed again before the cleanup came to it.
    #[cfg(windows)]
    #[test]
    fn the_cleanup_leaves_a_launcher_installed_again() {
        use std::os::windows::process::CommandExt as _;
        let run = |name: &str, again: bool| {
            let dir =
                std::env::temp_dir().join(format!("fenek cleanup ({name}) {}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("launcher-uninstall.exe");
            fs::write(&exe, "x").unwrap();
            // As a repair from the same window leaves it.
            fs::write(dir.join("launcher-uninstall.exe.old"), "running").unwrap();
            // A launcher that ran on when it was removed (`uninstall`), and still runs at
            // the first try: the cleanup comes to it after two seconds, then after seven.
            let old = dir.join(LAUNCHER_OLD);
            fs::write(&old, "ran").unwrap();
            let runs = crate::win::trust::open_locked(&old).unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                drop(runs);
            });
            if again {
                fs::write(dir.join(LAUNCHER_EXE), "new").unwrap();
            }
            let args = cleanup_args(exe.to_str().unwrap(), dir.to_str().unwrap()).unwrap();
            let child = std::process::Command::new("cmd.exe")
                .raw_arg(args)
                .spawn()
                .unwrap();
            (dir, exe, child)
        };
        let (dir, _, mut gone) = run("gone", false);
        let (kept, exe, mut again) = run("again", true);
        gone.wait().unwrap();
        again.wait().unwrap();
        assert!(!dir.exists());
        assert!(exe.exists() && kept.join(LAUNCHER_EXE).exists());
        let _ = fs::remove_dir_all(kept);
    }

    #[test]
    fn the_launchers_answer_is_read_strictly() {
        let line = r#"{"autostart":true,"gpu":1,"shortcuts":2,"steamTiles":3,"steamOpen":4,"menuEntry":false,"gameAccounts":0,"gameAccountsLeft":3}"#;
        let left = Left {
            steam_open: 4,
            game_accounts: 3,
        };
        assert_eq!(left_report(line), left);
        assert_eq!(left_report(&format!("{line}\r\n")), left);
        for junk in [
            "",
            "garbage",
            r#"{"steamOpen":-1}"#,
            r#"{"steamOpen":"4"}"#,
            r#"[4]"#,
        ] {
            assert_eq!(left_report(junk), Left::default(), "{junk}");
        }
        assert_eq!(
            left_report(r#"{"steamOpen":99999999999}"#).steam_open,
            10_000
        );
        let long = format!(r#"{{"steamOpen":4,"x":"{}"}}"#, "a".repeat(MAX_REPORT));
        assert_eq!(left_report(&long), Left::default());
    }

    #[test]
    fn the_launcher_knows_our_words() {
        let leave = include_str!("../../../src-tauri/src/leave.rs");
        assert!(leave.contains(&format!(r#"pub const ARG: &str = "{LEAVE_ARG}";"#)));
        assert!(leave.contains(&format!(
            r#"pub const QUIET_ARG: &str = "{LEAVE_QUIET_ARG}";"#
        )));
        assert!(leave.contains(&format!(r#"pub const KEPT_NOTE: &str = "{KEPT_NOTE}";"#)));
        assert!(leave.contains("pub steam_open: u32"));
        assert!(leave.contains(r#"rename_all = "camelCase""#));
        // The secrets the uninstaller erases from Credential Manager (`uninstall`):
        // each key the launcher declares, and leaving forgets, has its filter.
        let leave_keys = [
            "launcher_account::vault_key(id)",
            "launcher_account::OLD_VAULT_KEY",
            "known::KEPT_KEY",
            "DEVICE_KEY",
            " vault_key(Provider::OneDrive, id)",
            " vault_key(Provider::Google, id)",
            "old_vault_key(Provider::OneDrive)",
            "old_vault_key(Provider::Google)",
            r#"format!("msa-refresh:{p}")"#,
        ];
        for key in leave_keys {
            assert!(leave.contains(key), "{key}");
        }
        for (file, key, filter) in [
            (
                include_str!("../../../src-tauri/src/auth/service.rs"),
                r#"format!("msa-refresh:{profile_id}")"#,
                "msa-refresh:*",
            ),
            (
                include_str!("../../../src-tauri/src/launcher_account.rs"),
                r#"OLD_VAULT_KEY: &str = "launcher-account-refresh";"#,
                "launcher-account-refresh*",
            ),
            (
                include_str!("../../../src-tauri/src/launcher_account.rs"),
                r#"format!("{OLD_VAULT_KEY}:{account}")"#,
                "launcher-account-refresh*",
            ),
            (
                include_str!("../../../src-tauri/src/launcher_account/known.rs"),
                r#"KEPT_KEY: &str = "known-devices";"#,
                "known-devices.to.fenek.launcher",
            ),
            (
                include_str!("../../../src-tauri/src/worlds/service.rs"),
                r#"DEVICE_KEY: &str = "worlds-device-key";"#,
                "worlds-device-key.to.fenek.launcher",
            ),
            (
                include_str!("../../../src-tauri/src/account_sync/sign_in.rs"),
                r#"Provider::OneDrive => "cloud-refresh:onedrive","#,
                "cloud-refresh:*",
            ),
            (
                include_str!("../../../src-tauri/src/account_sync/sign_in.rs"),
                r#"Provider::Google => "cloud-refresh:google","#,
                "cloud-refresh:*",
            ),
            (
                include_str!("../../../src-tauri/src/account_sync/sign_in.rs"),
                r#"format!("{}:{account}", old_vault_key(provider))"#,
                "cloud-refresh:*",
            ),
            (
                include_str!("../../../src-tauri/src/sandbox.rs"),
                r#"VAULT_PREFIX: &str = "game-sandbox:";"#,
                "game-sandbox:*",
            ),
        ] {
            assert!(file.contains(key), "{key}");
            assert!(ACCOUNT_FILTERS.contains(&filter), "{filter}");
        }
        assert_eq!(ACCOUNT_FILTERS.len(), 6);
        assert!(
            include_str!("../../../src-tauri/src/auth/vault.rs")
                .contains(r#"SERVICE: &str = "to.fenek.launcher";"#)
        );
        let lib = include_str!("../../../src-tauri/src/lib.rs");
        assert!(lib.contains("leave::KEPT_NOTE"));
    }
}
