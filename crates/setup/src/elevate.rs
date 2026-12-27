//! Folders only an administrator may create, on Windows: whether a folder
//! can be made, the elevated run and what it does. The rules are in `admin`.
#![allow(unsafe_code)]

use std::path::Path;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, ERROR_SUCCESS, HANDLE, HLOCAL, HWND, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS,
    GetSecurityInfo, SE_FILE_OBJECT, SetEntriesInAclW, SetSecurityInfo, TRUSTEE_IS_SID,
    TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetTokenInformation, PSECURITY_DESCRIPTOR, PSID,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_NAME_NORMALIZED, FILE_SHARE_READ, FILE_SHARE_WRITE, GETFINALPATHNAMEBYHANDLE_FLAGS,
    GetFileInformationByHandle, GetFinalPathNameByHandleW, OPEN_EXISTING, READ_CONTROL,
    VOLUME_NAME_DOS, WRITE_DAC,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::admin::{self, Access, Places, Prepare};
use crate::{reason, sys, winpath};

/// Read, write, run and delete, as Explorer's "Modify": not the right to change
/// the folder's own permissions or owner.
const MODIFY: u32 = 0x0013_01BF;

/// The player's SID, as text.
pub fn user_sid() -> Option<String> {
    // SAFETY: our own process token, closed below; the buffer is u64-aligned for
    // TOKEN_USER and as long as Windows asked; the SID text is freed with LocalFree.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let got = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            len,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        if !got {
            return None;
        }
        let user = &*(buf.as_ptr().cast::<TOKEN_USER>());
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid.filter(|s| admin::valid_sid(s))
    }
}

/// Where the elevated run may make folders: this Windows' own places, and `PATH` as
/// this process has it and as the system keeps it (an administrator who typed their
/// password over the player's shoulder runs with their own environment). `None` when
/// the system's `PATH` cannot be read.
pub fn places() -> Option<Places> {
    let program_files = sys::program_files()
        .iter()
        .filter_map(|p| winpath::normalize(p).ok())
        .collect();
    let mut path = Places::path_from(&sys::machine_path()?);
    if let Some(own) = std::env::var_os("PATH") {
        path.extend(Places::path_from(&own.to_string_lossy()));
    }
    Some(Places {
        windir: sys::windows_dir().unwrap_or_else(|| r"C:\Windows".to_owned()),
        program_files,
        path,
    })
}

/// How the player can have `path`, a normalized folder.
pub fn access(path: &str) -> Access {
    if writable(path) {
        Access::Own
    } else if std::fs::symlink_metadata(path).is_err()
        && places().is_some_and(|p| {
            admin::may_prepare(path, &p).is_ok()
                && admin::parent_to_make(path, &p)
                    .is_none_or(|parent| std::fs::symlink_metadata(parent).is_err())
        })
    {
        Access::Admin
    } else {
        Access::Locked
    }
}

/// Whether the player can make `path`: a folder of our own made and removed at
/// once in the nearest folder that exists.
fn writable(path: &str) -> bool {
    let mut at = Path::new(path);
    // Up only past folders that are not there: one Windows refuses to show is not ours.
    loop {
        match std::fs::symlink_metadata(at) {
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => match at.parent() {
                Some(parent) => at = parent,
                None => return false,
            },
            Err(_) => return false,
        }
    }
    let probe = at.join(format!(
        ".launcher-check-{:016x}",
        reason::random_bits() as u64
    ));
    match std::fs::create_dir(&probe) {
        Ok(()) => {
            let _ = std::fs::remove_dir(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Why the elevated run did not make the folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevation {
    /// The player said no to Windows' question.
    Declined,
    Failed,
}

/// Starts this program elevated for `prepare` and waits for it: Windows asks the
/// player first, over `owner`.
pub fn ask(owner: HWND, prepare: &Prepare) -> Result<(), Elevation> {
    let exe = std::env::current_exe().map_err(|_| Elevation::Failed)?;
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(admin::arguments(prepare));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: owner,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` and the strings it points to live through the call; the process
    // handle Windows gives is closed below.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(if e.code() == ERROR_CANCELLED.to_hresult() {
                Elevation::Declined
            } else {
                Elevation::Failed
            });
        }
        let process = info.hProcess;
        if process.is_invalid() {
            return Err(Elevation::Failed);
        }
        let waited = WaitForSingleObject(process, 60_000);
        let mut code = 1u32;
        let got = GetExitCodeProcess(process, &mut code).is_ok();
        let _ = CloseHandle(process);
        crate::log::line(&format!(
            "prepare exit={} waited={}",
            if got { code } else { u32::MAX },
            waited == WAIT_OBJECT_0
        ));
        if waited == WAIT_OBJECT_0 && got && code == 0 {
            Ok(())
        } else {
            Err(Elevation::Failed)
        }
    }
}

/// The elevated run: makes each folder, new in Program Files (see `admin`), and
/// gives the player "Modify" on it, inherited. Exit codes: 0 done, 1 bad SID,
/// 2 a folder it does not make, 9 its permissions could not be set.
pub fn prepare(prepare: &Prepare) -> u8 {
    if !admin::valid_sid(&prepare.grant) {
        return 1;
    }
    let Some(places) = places() else {
        return 2;
    };
    let Ok(folders) = admin::checked_folders(&prepare.folders, &places) else {
        return 2;
    };
    // Only new folders, with the new folder above our subfolder made first and given
    // no rights: one already there may be anyone's.
    let mut steps = Vec::new();
    for folder in &folders {
        if let Some(parent) = admin::parent_to_make(folder, &places) {
            steps.push((parent, false));
        }
        steps.push((folder.clone(), true));
    }
    if steps
        .iter()
        .any(|(f, _)| std::fs::symlink_metadata(f).is_ok())
    {
        return 2;
    }
    let mut sid = PSID::default();
    // SAFETY: a checked SID text; Windows allocates the SID, freed below.
    if unsafe { ConvertStringSidToSidW(&HSTRING::from(prepare.grant.as_str()), &mut sid) }.is_err()
    {
        return 1;
    }
    let mut code = 0;
    let mut made = Vec::new();
    for (folder, given) in &steps {
        // Made here and now, or refused: create_dir fails on a folder another run
        // made meanwhile, which is then neither given to the player nor taken back.
        // Its parent is a Program Files folder or the new folder made just before
        // (`may_prepare`), which is there.
        code = match std::fs::create_dir(folder) {
            Ok(()) => 0,
            Err(_) => 2,
        };
        if code == 0 {
            made.push(folder);
            if *given && !grant(folder, sid) {
                code = 9;
            }
        }
        if code != 0 {
            break;
        }
    }
    // A half-done run takes back the empty folders it made: left there, a folder the
    // player cannot write would lock that place for the next try.
    if code != 0 {
        for folder in made.into_iter().rev() {
            let _ = std::fs::remove_dir(folder);
        }
    }
    // SAFETY: the SID ConvertStringSidToSidW allocated.
    unsafe {
        LocalFree(Some(HLOCAL(sid.0)));
    }
    code
}

/// Adds "Modify" for `sid`, inherited, to the folder, through a handle opened on
/// the folder itself: never through a link, and only at the path asked for.
fn grant(folder: &str, sid: PSID) -> bool {
    // SAFETY: the handle is ours and closed below; the security descriptor and the
    // new list Windows allocates are freed with LocalFree.
    unsafe {
        let Ok(handle) = CreateFileW(
            &HSTRING::from(folder),
            (READ_CONTROL | WRITE_DAC).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        ) else {
            return false;
        };
        let done = granted(handle, folder, sid);
        let _ = CloseHandle(handle);
        done
    }
}

/// # Safety
/// `handle` is an open handle to a file or folder with READ_CONTROL and WRITE_DAC.
unsafe fn granted(handle: HANDLE, folder: &str, sid: PSID) -> bool {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: as the function says; `info` and the buffer outlive the calls.
    unsafe {
        if GetFileInformationByHandle(handle, &mut info).is_err()
            || info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        {
            return false;
        }
        let mut buf = vec![0u16; 1024];
        let n = GetFinalPathNameByHandleW(
            handle,
            &mut buf,
            GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0),
        ) as usize;
        if n == 0 || n >= buf.len() {
            return false;
        }
        let real = String::from_utf16_lossy(&buf[..n]);
        let real = real.strip_prefix(r"\\?\").unwrap_or(&real);
        if !winpath::same(real, folder) {
            return false;
        }
        let mut old: *mut ACL = std::ptr::null_mut();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        if GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut old),
            None,
            Some(&mut descriptor),
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: MODIFY,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_USER,
                ptstrName: PWSTR(sid.0.cast()),
                ..Default::default()
            },
        };
        let mut new: *mut ACL = std::ptr::null_mut();
        let made = SetEntriesInAclW(Some(&[entry]), Some(old), &mut new) == ERROR_SUCCESS;
        let set = made
            && SetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(new),
                None,
            ) == ERROR_SUCCESS;
        if !new.is_null() {
            LocalFree(Some(HLOCAL(new.cast())));
        }
        LocalFree(Some(HLOCAL(descriptor.0)));
        set
    }
}
