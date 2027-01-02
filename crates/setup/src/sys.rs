//! What the installer asks Windows: known folders, the registry, windows
//! of a process, a message box.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HWND, LPARAM, STILL_ACTIVE};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData,
    FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_ProgramData,
    FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_Programs, FOLDERID_Public,
    FOLDERID_RoamingAppData, FOLDERID_SavedGames, FOLDERID_System, FOLDERID_Videos,
    FOLDERID_Windows, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, MB_ICONINFORMATION, MB_OK, MessageBoxW,
};
use windows::core::{BOOL, GUID, HSTRING, PCWSTR, PWSTR};

use crate::choices::{RUN_VALUE, run_command};

/// WebView2 Runtime's client id in EdgeUpdate, as Microsoft documents it.
const WEBVIEW2_CLIENT: &str =
    r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

fn known(id: &GUID) -> Option<String> {
    // SAFETY: the returned buffer is freed with CoTaskMemFree after it is copied.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const c_void));
        text.filter(|t| !t.is_empty())
    }
}

pub fn local_appdata() -> Option<String> {
    known(&FOLDERID_LocalAppData)
}

/// `C:\ProgramData`: the player's own data folder when Java can't take the default one.
pub fn program_data() -> Option<String> {
    known(&FOLDERID_ProgramData)
}

pub fn roaming_appdata() -> Option<String> {
    known(&FOLDERID_RoamingAppData)
}

pub fn profile() -> Option<String> {
    known(&FOLDERID_Profile)
}

/// The system's own `PATH`, expanded, as every account and service starts with it.
pub fn machine_path() -> Option<String> {
    reg_string(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        Some("Path"),
    )
}

/// The Program Files folders: 64-bit (or this system's own) and 32-bit.
pub fn program_files() -> Vec<String> {
    [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86]
        .into_iter()
        .filter_map(known)
        .collect()
}

pub fn windows_dir() -> Option<String> {
    known(&FOLDERID_Windows)
}

/// System32.
pub fn system_dir() -> Option<String> {
    known(&FOLDERID_System)
}

/// This process's command line as Windows gave it.
pub fn command_line() -> String {
    // SAFETY: Windows keeps the string for the life of the process; it is copied.
    unsafe {
        windows::Win32::System::Environment::GetCommandLineW()
            .to_string()
            .unwrap_or_default()
    }
}

pub fn desktop() -> Option<PathBuf> {
    known(&FOLDERID_Desktop).map(PathBuf::from)
}

/// Where the package puts the launcher's own shortcuts: the desktop and the Start menu.
pub fn own_shortcut_folders() -> Vec<PathBuf> {
    [&FOLDERID_Desktop, &FOLDERID_Programs]
        .into_iter()
        .filter_map(known)
        .map(PathBuf::from)
        .collect()
}

/// Everywhere a shortcut to the launcher may be: those, and what the player pinned to
/// the taskbar and the Start menu.
pub fn shortcut_folders() -> Vec<PathBuf> {
    let mut folders = own_shortcut_folders();
    if let Some(roaming) = roaming_appdata() {
        let pinned =
            Path::new(&roaming).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned");
        folders.extend(["TaskBar", "StartMenu"].map(|name| pinned.join(name)));
    }
    folders
}

/// Folders that never become the launcher's own: a folder of ours goes inside.
pub fn shared_folders() -> Vec<String> {
    [
        &FOLDERID_ProgramFiles,
        &FOLDERID_ProgramFilesX86,
        &FOLDERID_Profile,
        &FOLDERID_Desktop,
        &FOLDERID_Documents,
        &FOLDERID_Downloads,
        &FOLDERID_Music,
        &FOLDERID_Pictures,
        &FOLDERID_Videos,
        &FOLDERID_SavedGames,
        &FOLDERID_Public,
        &FOLDERID_LocalAppData,
        &FOLDERID_RoamingAppData,
    ]
    .into_iter()
    .filter_map(known)
    .collect()
}

/// Whether a folder as the registry has it (in quotes, any case) is `program`.
fn same_folder(saved: &str, program: &str) -> bool {
    let folder = |p: &str| crate::winpath::normalize(p.trim().trim_matches('"')).ok();
    folder(saved)
        .zip(folder(program))
        .is_some_and(|(a, b)| crate::winpath::same(&a, &b))
}

fn reg_string(root: HKEY, key: &str, value: Option<&str>) -> Option<String> {
    let key = HSTRING::from(key);
    let value = value.map(HSTRING::from);
    let name = value
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let mut size = 0u32;
    // SAFETY: the first call only asks the size; the second writes at most `size`
    // bytes into a buffer of that size.
    unsafe {
        if RegGetValueW(root, &key, name, RRF_RT_REG_SZ, None, None, Some(&mut size))
            != ERROR_SUCCESS
            || size == 0
            || size > 64 * 1024
        {
            return None;
        }
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        if RegGetValueW(
            root,
            &key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16(&buffer[..len]).ok()
    }
}

/// The NSIS package's entry in Windows' list of apps, removed with it.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Fenek Launcher";
/// Its texts that Windows needs to show the entry and to start the removal.
const ENTRY_TEXTS: [&str; 8] = [
    "DisplayName",
    "DisplayIcon",
    "DisplayVersion",
    "Publisher",
    "InstallLocation",
    "UninstallString",
    "QuietUninstallString",
    "MainBinaryName",
];

/// Whether Windows' list of apps has the launcher installed in `program`.
pub fn listed(program: &str) -> bool {
    reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("InstallLocation"))
        .is_some_and(|folder| same_folder(&folder, program))
}

/// The entry's texts, by name.
pub fn app_entry() -> Vec<(&'static str, String)> {
    ENTRY_TEXTS
        .into_iter()
        .filter_map(|name| {
            Some((
                name,
                reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, Some(name))?,
            ))
        })
        .collect()
}

/// Writes them back if the entry is gone.
pub fn put_back_entry(texts: &[(&str, String)]) {
    if app_entry().is_empty() {
        for (name, text) in texts {
            set_own_string(UNINSTALL_KEY, name, text);
        }
    }
}

/// Takes the launcher in `program` out of the player's registry, as the package's own
/// uninstaller does: the entry in the list of apps, the `fenek://` links and the start
/// with Windows, each only while it names this launcher. Its install key stays, as after
/// the package's own: the next install reads its last folder there.
pub fn forget_launcher(program: &str) {
    const LINKS: &str = r"Software\Classes\fenek";
    let same = |saved: Option<String>, own: Option<String>| {
        saved
            .zip(own)
            .is_some_and(|(a, b)| crate::winpath::same(&a, &b))
    };
    let exe = crate::winpath::join(program, crate::plan::LAUNCHER_EXE);
    let opened = reg_string(
        HKEY_CURRENT_USER,
        &format!(r"{LINKS}\shell\open\command"),
        None,
    );
    if same(opened, Some(format!("\"{exe}\" \"%1\""))) {
        delete_own_key(LINKS);
    }
    let starts = reg_string(HKEY_CURRENT_USER, RUN, Some(RUN_VALUE));
    if same(starts, run_command(program)) {
        delete_own_value(RUN, RUN_VALUE);
    }
    if listed(program) {
        delete_own_key(UNINSTALL_KEY);
    }
}

/// Removes one of the player's own keys (HKCU) with all inside.
fn delete_own_key(key: &str) {
    let key = HSTRING::from(key);
    // SAFETY: the string lives through the call.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &key);
    }
}

fn delete_own_value(key: &str, name: &str) {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    // SAFETY: both strings live through the call.
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name);
    }
}

/// What Windows starts when the player signs in.
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Writes the player's own `Run` value (HKCU, no administrator): what starts when
/// they sign in to Windows. Whether Windows took it.
pub fn set_run_value(name: &str, command: &str) -> bool {
    set_own_string(RUN, name, command)
}

/// What Windows starts once at the player's next sign-in (HKCU, no administrator).
const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
/// Our value there: the mending that goes on after a restart.
const MEND_VALUE: &str = "Fenek Launcher repair";

/// Has Windows run `command` once at the next sign-in. Whether it took it.
pub fn mend_after_restart(command: &str) -> bool {
    set_own_string(RUN_ONCE, MEND_VALUE, command)
}

/// Takes that back; nothing when there is none.
pub fn forget_mend_after_restart() {
    delete_own_value(RUN_ONCE, MEND_VALUE);
}

/// Restarts Windows the way its own menu does: a program with unsaved work may still
/// ask. Whether Windows agreed.
pub fn restart_windows() -> bool {
    use std::os::windows::process::CommandExt;
    let Some(dir) = system_dir() else {
        return false;
    };
    std::process::Command::new(std::path::Path::new(&dir).join("shutdown.exe"))
        .args(["/r", "/t", "0"])
        .current_dir(&dir)
        .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success())
}

/// Writes the version Windows' list of apps shows for the launcher.
pub fn set_installed_version(version: &str) -> bool {
    set_own_string(UNINSTALL_KEY, "DisplayVersion", version)
}

/// Writes a text value under the player's own registry key (HKCU).
fn set_own_string(key: &str, name: &str, text: &str) -> bool {
    let key = HSTRING::from(key);
    let name = HSTRING::from(name);
    let data: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let Ok(bytes) = u32::try_from(data.len() * 2) else {
        return false;
    };
    // SAFETY: `data` is a whole string with its ending zero, `bytes` long.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            bytes,
        ) == ERROR_SUCCESS
    }
}

pub fn reg_dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let key = HSTRING::from(key);
    let value = HSTRING::from(value);
    let mut data = 0u32;
    let mut size = 4u32;
    // SAFETY: a DWORD value is written into a 4-byte buffer.
    let result = unsafe {
        RegGetValueW(
            root,
            &key,
            &value,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast()),
            Some(&mut size),
        )
    };
    (result == ERROR_SUCCESS).then_some(data)
}

/// The major Windows version: 10 on Windows 10 and 11; `None` before Windows 10,
/// which does not have the value.
pub fn windows_major() -> Option<u32> {
    reg_dword(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentMajorVersionNumber",
    )
}

/// Windows' build number (22000 and later is Windows 11), only as a plain number.
pub fn windows_build() -> Option<u32> {
    crate::outcome::build_number(
        reg_string(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            Some("CurrentBuildNumber"),
        )
        .as_deref(),
    )
}

/// The WebView2 Runtime's version, if it is installed for the machine or the user.
pub fn webview2_version() -> Option<String> {
    [
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\{WEBVIEW2_CLIENT}"),
        ),
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\{WEBVIEW2_CLIENT}")),
        (HKEY_CURRENT_USER, format!(r"Software\{WEBVIEW2_CLIENT}")),
    ]
    .into_iter()
    .filter_map(|(root, key)| reg_string(root, &key, Some("pv")))
    .find(|v| !v.is_empty() && v != "0.0.0.0")
}

/// Where the NSIS package installed the launcher, from its own keys.
pub fn installed_dir() -> Option<String> {
    let manu = reg_string(
        HKEY_CURRENT_USER,
        r"Software\Fenek Launcher contributors\Fenek Launcher",
        None,
    );
    let uninstall = || reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("InstallLocation"));
    manu.or_else(uninstall)
        .map(|d| d.trim().trim_matches('"').to_owned())
        .filter(|d| !d.is_empty())
}

/// The installed launcher's version, as the NSIS package wrote it.
pub fn installed_version() -> Option<String> {
    reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("DisplayVersion"))
}

struct Search {
    pid: u32,
    found: bool,
}

unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `Search` that `has_window` passes and keeps alive for
    // the whole enumeration.
    let search = unsafe { &mut *(data.0 as *mut Search) };
    let mut pid = 0u32;
    // SAFETY: plain queries about a window handle given by EnumWindows.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == search.pid && IsWindowVisible(window).as_bool() {
            search.found = true;
            return BOOL(0);
        }
    }
    BOOL(1)
}

/// Whether process `pid` shows a window.
fn has_window(pid: u32) -> bool {
    let mut search = Search { pid, found: false };
    // SAFETY: `search` outlives the call; `visit` only reads and writes it.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut search) as isize)) };
    search.found
}

/// Waits until process `pid` shows a window, or it ends, or `limit` passes.
pub fn wait_for_window(pid: u32, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if has_window(pid) {
            return true;
        }
        if !pid_alive(pid) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// A message box with one OK.
pub fn message(title: &str, text: &str) {
    let title = HSTRING::from(title);
    let text = HSTRING::from(text);
    // SAFETY: both strings live through the call.
    unsafe {
        MessageBoxW(None, &text, &title, MB_OK | MB_ICONINFORMATION);
    }
}

/// Whether Windows itself runs on arm64, even when this installer is the x64 build.
pub fn native_arm64() -> bool {
    use windows::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_ARM64;
    use windows::Win32::System::Threading::GetCurrentProcess;
    if cfg!(target_arch = "aarch64") {
        return true;
    }
    // SAFETY: the pseudo handle of our own process.
    crate::compat::native_machine(unsafe { GetCurrentProcess() })
        == Some(IMAGE_FILE_MACHINE_ARM64.0)
}

/// Windows before 10 by name ("8.1"), from the version its registry keeps.
pub fn old_windows_name() -> Option<&'static str> {
    reg_string(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        Some("CurrentVersion"),
    )
    .as_deref()
    .and_then(crate::version::old_windows_name)
}

/// The program a process runs, if it still runs.
pub fn process_image(pid: u32) -> Option<String> {
    // SAFETY: a query handle of our own, closed below.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let image = image_of(process);
        let _ = CloseHandle(process);
        image
    }
}

/// The same by a handle that may ask about the process.
fn image_of(process: HANDLE) -> Option<String> {
    // SAFETY: the caller holds the handle open; the buffer outlives the call.
    unsafe {
        let mut code = 0u32;
        let alive = GetExitCodeProcess(process, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        (alive && named).then(|| String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]))
    }
}

unsafe extern "system" fn every_process(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the list `windowed_processes` passes and keeps alive for the
    // whole enumeration.
    let pids = unsafe { &mut *(data.0 as *mut Vec<u32>) };
    let mut pid = 0u32;
    // SAFETY: a plain query about a window handle given by EnumWindows.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if pid != 0 && !pids.contains(&pid) && pids.len() < 4096 {
        pids.push(pid);
    }
    BOOL(1)
}

/// The processes that have a top-level window, shown or hidden.
fn windowed_processes() -> Vec<u32> {
    let mut pids: Vec<u32> = Vec::new();
    // SAFETY: `pids` outlives the call; `every_process` only pushes to it.
    let _ = unsafe { EnumWindows(Some(every_process), LPARAM((&raw mut pids) as isize)) };
    pids
}

/// The processes with a window, shown or hidden (the launcher keeps one while it sits in
/// the tray), that run the program `exe`.
fn processes_of(exe: &Path) -> Vec<u32> {
    let Ok(wanted) = std::fs::canonicalize(exe) else {
        return Vec::new();
    };
    let mut pids = windowed_processes();
    pids.retain(|&pid| process_image(pid).is_some_and(|image| is_program(&image, exe, &wanted)));
    pids
}

/// Whether `image`, the program a process runs, is `exe`, whose real path is `wanted`.
fn is_program(image: &str, exe: &Path, wanted: &Path) -> bool {
    let image = Path::new(image);
    image
        .file_name()
        .zip(exe.file_name())
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        && std::fs::canonicalize(image).is_ok_and(|real| real == wanted)
}

/// Whether the program `exe` runs now.
pub fn running(exe: &Path) -> bool {
    !processes_of(exe).is_empty()
}

/// Ends the program `exe` where it runs, as the package does before it removes it.
pub fn stop_program(exe: &Path) {
    let Ok(wanted) = std::fs::canonicalize(exe) else {
        return;
    };
    let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
    for pid in processes_of(exe) {
        // SAFETY: a handle of our own, closed below.
        unsafe {
            if let Ok(process) = OpenProcess(access, false, pid) {
                // Asked again by the handle: the process found may have ended since, and
                // its number gone to another program.
                if image_of(process).is_some_and(|image| is_program(&image, exe, &wanted)) {
                    let _ = TerminateProcess(process, 1);
                }
                let _ = CloseHandle(process);
            }
        }
    }
}

/// Whether `pid` is still running.
pub fn pid_alive(pid: u32) -> bool {
    // SAFETY: a query handle of our own, closed immediately.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let alive = GetExitCodeProcess(process, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(process);
        alive
    }
}

/// Whether another process running `exe` (not `ignore_pid`) currently shows a visible
/// top-level window. Used by `--updating` to dismiss the splash the moment the updated
/// launcher opens.
pub fn other_launcher_window_open(exe: &Path, ignore_pid: u32) -> bool {
    processes_of(exe)
        .into_iter()
        .any(|pid| pid != ignore_pid && has_window(pid))
}
