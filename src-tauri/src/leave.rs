//! Leaving this computer: what the launcher made outside its data folder goes
//! with it, so that nothing stays behind that the player does not know about.
//!
//! The launcher's data folder (games, mods, worlds, Java, settings) and its sign-ins are
//! the player's to keep or erase, and the uninstaller or Settings asks. Everything else it
//! put on the computer is of no use without the launcher, and goes in every case:
//!
//! - the start with the system (`autostart`);
//! - the fast graphics card it chose for its Java on Windows (`gpu`, only its own values);
//! - its shortcuts on the desktop and in the Start or applications menu (`shortcut`:
//!   files of ours only, known by our link or mark inside);
//! - its tiles in Steam with their covers (`steam`), unless Steam runs: Steam rewrites its
//!   file from memory, so they are counted as left and the player is told;
//! - the AppImage's own menu entry and icon (`app_menu`, Linux);
//! - the mod sandbox's hidden accounts with their passwords (`sandbox`, Windows): an
//!   administrator is asked when there are any.
//!
//! The Windows uninstaller runs the launcher once as `launcher.exe --leave-computer`
//! before it removes the program: this module answers on standard output with one line
//! of JSON ([`Report`]) and nothing else, before any window or plugin starts. That
//! argument alone, as the only one, starts it; a link from the website (`fenek://…`)
//! never does.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::storage::paths::DataRoot;

/// The only argument that starts the leaving.
pub const ARG: &str = "--leave-computer";
/// After [`ARG`], from a silent uninstall: nothing that asks the player (the sandbox's
/// accounts need an administrator's yes, and stay).
pub const QUIET_ARG: &str = "--quiet";
/// The note the Windows uninstaller leaves in a data folder it kept, so that a player who
/// finds the folder later knows what it is and that it may be deleted; the launcher
/// removes it when it starts there again.
pub const KEPT_NOTE: &str = "launcher-removed.txt";
/// The launcher's identifier (`tauri.conf.json`): the folders the system and WebKit keep
/// for it under their own, beside the launcher's own folder.
pub const IDENTIFIER: &str = "to.fenek.launcher";

/// What went, and what stays because it could not go now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The start with the system was ours and is gone.
    pub autostart: bool,
    /// Windows' graphics card choices of ours taken back.
    pub gpu: u32,
    /// Shortcuts of ours removed.
    pub shortcuts: u32,
    /// Steam tiles of ours taken out.
    pub steam_tiles: u32,
    /// Steam tiles of ours that stay because Steam runs.
    pub steam_open: u32,
    /// The AppImage's menu entry was ours and is gone.
    pub menu_entry: bool,
    /// The game's hidden accounts of the sandbox removed (Windows).
    pub game_accounts: u32,
    /// Those that stay: no administrator let them go.
    pub game_accounts_left: u32,
}

/// Where the launcher may have put things: the system's folders for this player.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// The program the system starts (`autostart::program`).
    pub program: Option<PathBuf>,
    /// The desktop folder.
    pub desktop: Option<PathBuf>,
    /// The Start menu's programs (Windows) or the applications folder (Linux).
    pub menu: Option<PathBuf>,
    /// The launcher's data folder now, for the graphics card choices' list.
    pub data: Option<PathBuf>,
    /// Nothing may ask the player: the sandbox's accounts, which need Windows to ask
    /// for an administrator, stay.
    pub quiet: bool,
    /// `$XDG_DATA_HOME`, else `~/.local/share` (Linux).
    pub data_home: Option<PathBuf>,
}

/// Takes away everything of ours outside the data folder.
pub fn leave(places: &Places) -> Report {
    let mut report = Report::default();
    if let Some(program) = &places.program {
        report.autostart = crate::autostart::remove_for(program);
        let steam = crate::steam::leave(program);
        report.steam_tiles = steam.removed;
        report.steam_open = steam.open;
    }
    if let Some(root) = places.data.clone().and_then(|d| DataRoot::new(d).ok()) {
        report.gpu = crate::gpu::release_all(&root)
            .and_then(Result::ok)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0);
    }
    for folder in [&places.desktop, &places.menu].into_iter().flatten() {
        report.shortcuts = report
            .shortcuts
            .saturating_add(crate::shortcut::remove_ours(folder));
    }
    if let Some(data_home) = &places.data_home {
        report.menu_entry = crate::app_menu::remove_ours(data_home);
    }
    // Not from tests: Windows would ask for an administrator.
    if places.program.is_some() && !places.quiet && !cfg!(test) {
        (report.game_accounts, report.game_accounts_left) =
            crate::sandbox::leave(places.data.as_deref());
    }
    report
}

/// `launcher --leave-computer`: leaves, writes the report as one line, and says to stop.
/// `None` for any other command line, which starts the launcher as usual.
pub fn from_command_line(args: &[String]) -> Option<i32> {
    let quiet = match args {
        [_, arg] if arg == ARG => false,
        [_, arg, quiet] if arg == ARG && quiet == QUIET_ARG => true,
        _ => return None,
    };
    let mut places = system_places();
    places.quiet = quiet;
    let report = leave(&places);
    let line = serde_json::to_string(&report).unwrap_or_default();
    // The uninstaller reads it; started by hand without a console, it goes nowhere.
    let _ = writeln!(std::io::stdout(), "{line}");
    Some(0)
}

fn absolute(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// The system's folders for this player, found as the launcher's window finds them, but
/// without it: from the environment, and on Windows from the shell's own list of folders.
pub fn system_places() -> Places {
    let program = crate::autostart::program();
    let (data_dir, config_dir) = own_dirs();
    let data = match (data_dir, config_dir) {
        (Some(default), Some(config)) => Some(
            crate::location::resolve(
                crate::location::launcher_folder().as_deref(),
                &config,
                default,
            )
            .path,
        ),
        _ => None,
    };
    Places {
        program,
        desktop: desktop_dir(),
        menu: menu_dir(),
        data,
        data_home: data_home(),
        quiet: false,
    }
}

/// The launcher's own folder, as Tauri's app folders name it
/// ([`crate::location::app_folders`]): its default data folder and its configuration
/// folder at once.
fn own_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
    let local = if cfg!(windows) {
        absolute("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        absolute("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        data_home()
    };
    let own = local.map(|d| d.join(crate::location::OWN_FOLDER));
    (own.clone(), own)
}

fn data_home() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|h| h.join(".local/share")))
}

#[cfg(windows)]
fn shell_folder(name: &str) -> Option<PathBuf> {
    let key = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .ok()?;
    let raw = key.get_string(name).ok()?;
    expand(&raw, |var| std::env::var(var).ok())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// `%NAME%` in a folder's path, as Windows writes the shell's folders; `None` for a name
/// not set or a `%` left open.
#[cfg_attr(not(windows), allow(dead_code))]
fn expand(raw: &str, var: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('%')?;
        out.push_str(&var(&after[..end])?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    (!out.is_empty() && out.len() <= 1024).then_some(out)
}

fn desktop_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return shell_folder("Desktop");
    #[cfg(target_os = "macos")]
    return absolute("HOME").map(|h| h.join("Desktop"));
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = absolute("HOME")?;
        let config = absolute("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let text = std::fs::read_to_string(config.join("user-dirs.dirs")).ok();
        return Some(
            text.as_deref()
                .and_then(|t| user_dir(t, "XDG_DESKTOP_DIR", &home))
                .unwrap_or_else(|| home.join("Desktop")),
        );
    }
    #[allow(unreachable_code)]
    None
}

/// A folder from `user-dirs.dirs` (`XDG_DESKTOP_DIR="$HOME/Desktop"`), as `xdg-user-dir`
/// reads it: `$HOME/…` or an absolute path.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn user_dir(text: &str, name: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        (key.trim() == name).then(|| value.trim().trim_matches('"'))
    })?;
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

fn menu_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return shell_folder("Programs");
    #[cfg(target_os = "linux")]
    return data_home().map(|d| d.join("applications"));
    #[allow(unreachable_code)]
    None
}

// ----------------------------------------------------------------- the launcher's own removal

/// Entries looked at when counting a data folder.
const MAX_ENTRIES: u64 = 5_000_000;

/// Bytes under `dir`, links not followed, up to [`MAX_ENTRIES`] entries.
pub fn folder_bytes(dir: &Path) -> u64 {
    let (mut total, mut seen) = (0u64, 0u64);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        let Ok(list) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in list.filter_map(Result::ok) {
            seen += 1;
            if seen > MAX_ENTRIES {
                return total;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(entry.path()),
                Ok(t) if t.is_file() => {
                    total = total.saturating_add(entry.metadata().map_or(0, |m| m.len()));
                }
                _ => {}
            }
        }
    }
    total
}

/// What Settings → "Remove the launcher from this computer" shows before it asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub place: AppPlace,
    /// The games, mods and worlds now.
    pub data_path: String,
    pub data_bytes: u64,
    /// The data folder will be erased: it is the launcher's own (`erasable_data`).
    pub data_erasable: bool,
}

/// How the application itself goes once the launcher has erased what it keeps (stage 2):
/// what the last screen tells the player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AppPlace {
    /// macOS: the application, to drag to the Bin.
    MacApp { path: String },
    /// Linux, installed from our package or Flatpak: the terminal command that removes it,
    /// for the system's own package tools ([`remove_command`]).
    Package { command: String },
    /// Linux: the AppImage file to delete.
    AppImage { path: String },
    /// Windows: our uninstaller beside the launcher does it all.
    Uninstaller,
    /// Anything else: the folder the launcher runs from.
    Folder { path: String },
}

/// What "Remove the launcher" did, for its last screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    pub place: AppPlace,
    /// The data and the launcher's own folders are erased once it quits.
    pub erasing: bool,
}

/// Our uninstaller's name beside the launcher on Windows (`src-tauri/nsis/hooks.nsh`).
pub const UNINSTALLER: &str = "launcher-uninstall.exe";

/// Where this launcher runs from.
pub fn app_place() -> AppPlace {
    let exe = std::env::current_exe().ok();
    let text = |p: &Path| p.to_string_lossy().into_owned();
    if cfg!(target_os = "linux")
        && let Some(image) = absolute("APPIMAGE")
    {
        return AppPlace::AppImage { path: text(&image) };
    }
    if cfg!(target_os = "linux") && crate::app_menu::is_flatpak() {
        return AppPlace::Package {
            command: remove_command(true, crate::app_menu::host_package_tools()).to_owned(),
        };
    }
    let Some(exe) = exe else {
        return AppPlace::Folder {
            path: String::new(),
        };
    };
    let dir = exe.parent().unwrap_or(Path::new("/"));
    if cfg!(windows) && dir.join(UNINSTALLER).is_file() {
        return AppPlace::Uninstaller;
    }
    if cfg!(target_os = "macos")
        && dir.ends_with("Contents/MacOS")
        && let Some(bundle) = dir.parent().and_then(Path::parent)
        && bundle.extension().is_some_and(|e| e == "app")
    {
        return AppPlace::MacApp { path: text(bundle) };
    }
    if cfg!(target_os = "linux") && exe.starts_with("/usr") {
        return AppPlace::Package {
            command: remove_command(false, crate::app_menu::host_package_tools()).to_owned(),
        };
    }
    AppPlace::Folder { path: text(dir) }
}

/// The terminal command that removes the launcher's package: Flatpak's, else the one of
/// the system's package tools (the AUR's package has its own name). A system we do not
/// know got the .deb or the .rpm; apt is the likelier.
pub fn remove_command(flatpak: bool, tools: crate::app_menu::PackageTools) -> &'static str {
    use crate::app_menu::PackageTools;
    if flatpak {
        return "flatpak uninstall to.fenek.launcher";
    }
    match tools {
        PackageTools::Apt | PackageTools::Unknown => "sudo apt remove fenek-launcher",
        PackageTools::Dnf => "sudo dnf remove fenek-launcher",
        PackageTools::Zypper => "sudo zypper remove fenek-launcher",
        PackageTools::Pacman => "sudo pacman -R fenek-launcher-bin",
    }
}

/// Whether `data` may be erased as the launcher's data folder: it holds the launcher's
/// data, is a real folder (no link), and is neither one of the player's own folders
/// (`personal`: the home, Documents, the desktop), a folder holding one, nor a top-level
/// folder of the system.
pub fn erasable_data(data: &Path, personal: &[PathBuf]) -> bool {
    let real = std::fs::symlink_metadata(data).is_ok_and(|m| m.is_dir());
    let Ok(canonical) = data.canonicalize() else {
        return false;
    };
    real && canonical.components().count() > 2
        && !crate::location::holds_personal(&canonical, personal)
        && crate::location::holds_launcher_data(&canonical)
}

/// What "Remove the launcher" erases once it has quit: the data folder when
/// [`erasable_data`], with the portable marker beside it, and the launcher's own folders,
/// each named for its identifier (data, configuration, caches, the web view's).
pub fn erase_list(
    data: &Path,
    portable: bool,
    own: &[PathBuf],
    personal: &[PathBuf],
) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if erasable_data(data, personal) {
        list.push(data.to_owned());
        if portable
            && let Some(marker) = data
                .parent()
                .map(|d| d.join(crate::location::PORTABLE_MARKER))
        {
            list.push(marker);
        }
    }
    for path in own {
        let ours = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == crate::location::OWN_FOLDER || n.starts_with(IDENTIFIER));
        if ours
            && path.is_absolute()
            && std::fs::symlink_metadata(path).is_ok()
            && !list.contains(path)
        {
            list.push(path.clone());
        }
    }
    list
}

/// The launcher's own folders on this computer beside the data: Tauri's (`dirs`, from
/// its path resolver) and, on macOS, those WebKit and the system keep under its
/// identifier.
pub fn own_folders(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut list = dirs.to_vec();
    if cfg!(target_os = "macos")
        && let Some(library) = absolute("HOME").map(|h| h.join("Library"))
    {
        list.extend([
            library.join("WebKit").join(IDENTIFIER),
            library.join("Caches").join(IDENTIFIER),
            library.join("HTTPStorages").join(IDENTIFIER),
            library
                .join("Saved Application State")
                .join(format!("{IDENTIFIER}.savedState")),
            library
                .join("Preferences")
                .join(format!("{IDENTIFIER}.plist")),
        ]);
    }
    if cfg!(target_os = "linux")
        && let Some(cache) =
            absolute("XDG_CACHE_HOME").or_else(|| absolute("HOME").map(|h| h.join(".cache")))
    {
        list.push(cache.join(IDENTIFIER));
    }
    list
}

/// The shell's words that wait for the launcher (`$1`, its process) to end, at most ten
/// minutes, then erase the rest of its arguments. The paths are arguments, never text
/// of the script.
#[cfg_attr(not(unix), allow(dead_code))]
const ERASER: &str = r#"pid=$1; shift; n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 600 ]; do sleep 1; n=$((n+1)); done
rm -rf -- "$@""#;

/// Erases `list` once the process `pid` has ended, from a shell of its own that outlives
/// the launcher.
#[cfg(unix)]
pub fn erase_after(pid: u32, list: &[PathBuf]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt as _;
    if list.is_empty() {
        return Ok(());
    }
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(ERASER)
        .arg("launcher-eraser")
        .arg(pid.to_string())
        .args(list)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

/// The secrets the launcher keeps in the system's credential store: the Microsoft
/// accounts' (`auth`), the launcher account's, the keys this device keeps for the
/// accounts it may give back, the worlds' device key and the player's
/// OneDrive or Google Drive sign-in for sync.
pub fn forget_secrets(profiles: &[String], account: Option<&str>) -> u32 {
    forget_in(&*crate::auth::vault::system_store(), profiles, account)
}

fn forget_in(
    store: &dyn crate::auth::vault::SecretStore,
    profiles: &[String],
    account: Option<&str>,
) -> u32 {
    use crate::account_sync::cloud::Provider;
    use crate::account_sync::sign_in::{old_vault_key, vault_key};
    let of_account = account.into_iter().flat_map(|id| {
        [
            crate::launcher_account::vault_key(id),
            vault_key(Provider::OneDrive, id),
            vault_key(Provider::Google, id),
        ]
    });
    let keys = profiles.iter().map(|p| format!("msa-refresh:{p}")).chain([
        crate::launcher_account::OLD_VAULT_KEY.to_owned(),
        crate::launcher_account::known::KEPT_KEY.to_owned(),
        crate::worlds::service::DEVICE_KEY.to_owned(),
        old_vault_key(Provider::OneDrive).to_owned(),
        old_vault_key(Provider::Google).to_owned(),
    ]);
    let keys = keys.chain(of_account);
    let mut gone = 0;
    for key in keys {
        if matches!(store.get(&key), Ok(Some(_))) && store.delete(&key).is_ok() {
            gone += 1;
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_remove_command_fits_the_system() {
        use crate::app_menu::PackageTools;
        assert_eq!(
            super::remove_command(true, PackageTools::Apt),
            "flatpak uninstall to.fenek.launcher"
        );
        assert_eq!(
            super::remove_command(false, PackageTools::Apt),
            "sudo apt remove fenek-launcher"
        );
        assert_eq!(
            super::remove_command(false, PackageTools::Dnf),
            "sudo dnf remove fenek-launcher"
        );
        assert_eq!(
            super::remove_command(false, PackageTools::Zypper),
            "sudo zypper remove fenek-launcher"
        );
        assert_eq!(
            super::remove_command(false, PackageTools::Pacman),
            "sudo pacman -R fenek-launcher-bin"
        );
    }

    use super::*;

    #[test]
    fn leaving_forgets_every_secret_of_ours() {
        use crate::auth::vault::{MemoryStore, SecretStore};
        use crate::secrets::SecretString;
        let store = MemoryStore::default();
        let ours = [
            "msa-refresh:p1",
            "launcher-account-refresh",
            "launcher-account-refresh:acc-1",
            crate::launcher_account::known::KEPT_KEY,
            crate::worlds::service::DEVICE_KEY,
            "cloud-refresh:onedrive",
            "cloud-refresh:onedrive:acc-1",
            "cloud-refresh:google",
            "cloud-refresh:google:acc-1",
        ];
        for key in ours.iter().chain(&["someone-else"]) {
            store.put(key, &SecretString::new("x".to_owned())).unwrap();
        }
        assert_eq!(forget_in(&store, &["p1".to_owned()], Some("acc-1")), 9);
        for key in ours {
            assert!(matches!(store.get(key), Ok(None)), "{key}");
        }
        assert!(matches!(store.get("someone-else"), Ok(Some(_))));
    }

    #[test]
    fn only_the_one_argument_starts_it() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        for other in [
            args(&["launcher"]),
            args(&["launcher", "fenek://open/--leave-computer"]),
            args(&["launcher", "--leave-computer", "x"]),
            args(&["launcher", "--background", "--leave-computer"]),
            args(&["launcher", "--LEAVE-COMPUTER"]),
            args(&["launcher", "--quiet", "--leave-computer"]),
            args(&["launcher", "--leave-computer", "--quiet", "x"]),
        ] {
            assert_eq!(from_command_line(&other), None, "{other:?}");
        }
    }

    #[test]
    fn the_report_is_one_plain_line() {
        let report = Report {
            autostart: true,
            gpu: 1,
            shortcuts: 2,
            steam_tiles: 3,
            steam_open: 4,
            menu_entry: false,
            game_accounts: 0,
            game_accounts_left: 3,
        };
        assert_eq!(
            serde_json::to_string(&report).unwrap(),
            r#"{"autostart":true,"gpu":1,"shortcuts":2,"steamTiles":3,"steamOpen":4,"menuEntry":false,"gameAccounts":0,"gameAccountsLeft":3}"#
        );
    }

    #[test]
    fn shell_folders_are_expanded_only_when_whole() {
        let var = |name: &str| (name == "USERPROFILE").then(|| r"C:\Users\Alex".to_owned());
        assert_eq!(
            expand(r"%USERPROFILE%\Desktop", var).as_deref(),
            Some(r"C:\Users\Alex\Desktop")
        );
        assert_eq!(expand(r"D:\Desk", var).as_deref(), Some(r"D:\Desk"));
        assert_eq!(expand(r"%MISSING%\Desktop", var), None);
        assert_eq!(expand(r"%USERPROFILE\Desktop", var), None);
        assert_eq!(expand("", var), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_desktop_is_read_as_xdg_user_dir_reads_it() {
        let home = Path::new("/home/alex");
        let text = "# comment\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\nXDG_DESKTOP_DIR=\"$HOME/Рабочий стол\"\n";
        assert_eq!(
            user_dir(text, "XDG_DESKTOP_DIR", home),
            Some(PathBuf::from("/home/alex/Рабочий стол"))
        );
        assert_eq!(
            user_dir("XDG_DESKTOP_DIR=\"/data/desk\"", "XDG_DESKTOP_DIR", home),
            Some(PathBuf::from("/data/desk"))
        );
        // The home itself (desktop turned off), a relative path, nothing: not a desktop.
        for junk in [
            "XDG_DESKTOP_DIR=\"$HOME/\"",
            "XDG_DESKTOP_DIR=\"$HOME\"",
            "XDG_DESKTOP_DIR=\"desk\"",
            "",
        ] {
            assert_eq!(user_dir(junk, "XDG_DESKTOP_DIR", home), None, "{junk}");
        }
    }

    /// Everything of ours outside the data folder goes; the player's files stay.
    #[cfg(unix)]
    #[test]
    fn leaving_takes_our_shortcuts_and_menu_entry() {
        let dir = tempfile::tempdir().unwrap();
        let desktop = dir.path().join("Desktop");
        let menu = dir.path().join("applications");
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::create_dir_all(&menu).unwrap();
        let id = "0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e";
        let key = "0123456789abcdef0123456789abcdef";
        let program = Path::new("/opt/launcher/launcher");
        let kind = crate::shortcut::Kind::Desktop;
        crate::shortcut::make_instance(&desktop, kind, "World", id, key, "World", Some(program))
            .unwrap();
        crate::shortcut::make_instance(
            &menu,
            kind,
            &format!("launcher-instance-{id}"),
            id,
            key,
            "World",
            Some(program),
        )
        .unwrap();
        std::fs::write(desktop.join("Mine.desktop"), "[Desktop Entry]\nExec=mine\n").unwrap();
        let report = leave(&Places {
            desktop: Some(desktop.clone()),
            menu: Some(menu.clone()),
            ..Places::default()
        });
        assert_eq!(report.shortcuts, 2);
        assert_eq!(std::fs::read_dir(&menu).unwrap().count(), 0);
        assert!(desktop.join("Mine.desktop").is_file());
    }

    #[cfg(unix)]
    fn launcher_data(dir: &Path) {
        std::fs::create_dir_all(dir.join("instances")).unwrap();
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn only_the_launchers_own_folders_are_erased() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home/alex");
        let data = home.join("Games/Fenek");
        launcher_data(&data);
        // A data folder pointed at the home itself, or at a folder holding it.
        launcher_data(&home);
        let documents = home.join("Documents");
        let personal = [home.clone(), documents.clone()];
        let own = [
            home.join(".local/share").join(crate::location::OWN_FOLDER),
            home.join(".cache").join(IDENTIFIER),
            home.join(".config/other-app"),
            PathBuf::from("relative/to.fenek.launcher"),
            home.join(".local/share/to.fenek.launcher-missing"),
        ];
        for path in &own[..3] {
            std::fs::create_dir_all(path).unwrap();
        }
        let list = erase_list(&data, false, &own, &personal);
        assert_eq!(list, vec![data.clone(), own[0].clone(), own[1].clone()]);
        assert!(erase_list(&home, false, &[], &personal).is_empty());
        assert!(erase_list(&dir.path().join("home"), false, &[], &personal).is_empty());
        // Not the launcher's data, a link to it, nothing: not erased.
        let other = home.join("Other");
        std::fs::create_dir_all(&other).unwrap();
        assert!(!erasable_data(&other, &personal));
        std::os::unix::fs::symlink(&data, home.join("link")).unwrap();
        assert!(!erasable_data(&home.join("link"), &personal));
        assert!(!erasable_data(&home.join("missing"), &personal));
        assert!(!erasable_data(Path::new("/"), &personal));
        // The player's own folder, though the launcher's data lies right in it.
        launcher_data(&documents);
        assert!(erase_list(&documents, false, &[], &personal).is_empty());
        // Portable: the marker beside goes too.
        let portable = dir.path().join("usb/launcher-data");
        launcher_data(&portable);
        assert_eq!(
            erase_list(&portable, true, &[], &personal),
            vec![portable.clone(), dir.path().join("usb/portable.txt")]
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_eraser_waits_for_the_launcher_and_takes_only_its_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let odd = dir.path().join("a \"$(touch pwned)\" ; b");
        let keep = dir.path().join("keep");
        std::fs::create_dir_all(odd.join("inner")).unwrap();
        std::fs::create_dir_all(&keep).unwrap();
        let mut child = std::process::Command::new("sleep")
            .arg("1")
            .spawn()
            .unwrap();
        erase_after(child.id(), std::slice::from_ref(&odd)).unwrap();
        assert!(odd.exists(), "erased before the launcher ended");
        child.wait().unwrap();
        let started = std::time::Instant::now();
        while odd.exists() && started.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(!odd.exists());
        assert!(keep.exists());
        assert!(!dir.path().join("pwned").exists());
        assert!(!Path::new("pwned").exists());
    }
}
