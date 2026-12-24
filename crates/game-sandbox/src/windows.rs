//! Windows: the game runs as a hidden local account of this player's own.
//!
//! Each player of the computer has two accounts, made once by an administrator: one for
//! games with the network and one that Windows' firewall keeps off it ("No network").
//! They are standard users, hidden from the sign-in screen, whose passwords only the
//! player's launcher knows (in the player's credential store). Such an account cannot
//! open the player's own files, other installations or the launcher's data: only the
//! folders the launcher gives it, folder by folder ([`grant`]).
//!
//! The game starts through the launcher's own program ([`start`]): it signs in as the
//! account with `CreateProcessWithLogonW`, hands the game its own standard input and
//! output, keeps it in a job that ends with it, and ends with the game's exit code. So
//! the launcher supervises it as it supervises a wrapper.
#![allow(unsafe_code)]

use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
    ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::NetworkManagement::NetManagement::{
    NERR_Success, NERR_UserExists, NERR_UserNotFound, NetApiBufferFree, NetUserAdd, NetUserDel,
    NetUserGetInfo, NetUserSetInfo, UF_DONT_EXPIRE_PASSWD, UF_PASSWD_CANT_CHANGE, UF_SCRIPT,
    USER_INFO_1, USER_INFO_23, USER_INFO_1003, USER_PRIV_USER,
};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, INetFwRule3, NET_FW_ACTION_BLOCK, NET_FW_PROFILE2_ALL,
    NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC, NET_FW_RULE_DIR_IN,
    NET_FW_RULE_DIR_OUT, NET_FW_RULE_DIRECTION, NetFwPolicy2, NetFwRule,
};
use windows::Win32::Security::Authorization::DENY_ACCESS;
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS,
    GetNamedSecurityInfoW, GetSecurityInfo, SE_FILE_OBJECT, SetEntriesInAclW,
    SetNamedSecurityInfoW, SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_FLAGS, ACE_HEADER, ACL, CONTAINER_INHERIT_ACE,
    DACL_SECURITY_INFORMATION, EqualSid, GetAce, INHERIT_ONLY_ACE, OBJECT_INHERIT_ACE,
    PSECURITY_DESCRIPTOR, PSID, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
};
use windows::Win32::Security::{
    ACE_REVISION, AddAce, GetSecurityDescriptorControl, InitializeSecurityDescriptor,
    SE_DACL_AUTO_INHERITED, SE_DACL_PROTECTED, SECURITY_DESCRIPTOR, SECURITY_DESCRIPTOR_CONTROL,
    SetFileSecurityW, SetSecurityDescriptorControl, SetSecurityDescriptorDacl,
};
use windows::Win32::Security::{
    ACL_REVISION, AddMandatoryAce, INHERITED_ACE, InitializeAcl, LABEL_SECURITY_INFORMATION,
    NO_INHERITANCE,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_EXITWINDOWS, JOB_OBJECT_UILIMIT_GLOBALATOMS,
    JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
};
use windows::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE, SE_GROUP_INTEGRITY,
    SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessWithLogonW,
    GetCurrentProcess, GetExitCodeProcess, GetPriorityClass, INFINITE, LOGON_WITH_PROFILE,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW,
    WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    DeleteProfileW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{BSTR, HSTRING, Interface, PCWSTR, PWSTR, w};

pub use crate::accounts::*;

/// Read, write, run and delete, as Explorer's "Modify": not the right to change the
/// folder's own permissions or owner.
const MODIFY: u32 = 0x0013_01BF;
/// Read and run, as Explorer's "Read & execute".
const READ_EXEC: u32 = 0x0012_00A9;
/// The variables that name the player's own folders or name: the game never gets them.
const PLAYERS_OWN: [&str; 8] = [
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "HOMEPATH",
    "HOMEDRIVE",
    "USERNAME",
    "ONEDRIVE",
    "ONEDRIVECONSUMER",
];
/// Those of [`PLAYERS_OWN`] that mods build paths of without asking whether they are
/// there (Resourceful Lib's `Path.of(getenv("LOCALAPPDATA"))` crashed the game): they
/// name a folder of the game's own. Windows fills none of them in from the account's
/// profile when a start brings its own environment.
const GAMES_OWN: [&str; 3] = ["USERPROFILE", "APPDATA", "LOCALAPPDATA"];
/// Where Windows reads which accounts the sign-in screen leaves out.
const HIDDEN_LIST: PCWSTR =
    w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\\SpecialAccounts\\UserList");

/// The SID of the account this process runs as.
pub fn current_user_sid() -> Option<String> {
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: our own process token, closed by Owned.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let token = Owned(token);
        token_user(token.0)
    }
}

/// The user of a token opened with TOKEN_QUERY, as a SID.
///
/// # Safety
/// `token` is such a handle.
unsafe fn token_user(token: HANDLE) -> Option<String> {
    use windows::Win32::Security::{GetTokenInformation, TOKEN_USER, TokenUser};
    // SAFETY: as the function says; the buffer is u64-aligned for TOKEN_USER and as
    // long as Windows asked.
    unsafe {
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            len,
            &mut len,
        )
        .ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        sid_text(user.User.Sid)
    }
}

/// The firewall rules' names for an account.
fn rule_names(name: &str) -> [String; 2] {
    [
        format!("Launcher game without network, out ({name})"),
        format!("Launcher game without network, in ({name})"),
    ]
}

/// The local account's SID as text, when it exists and is a user.
pub fn sid_of(name: &str) -> Option<String> {
    if !valid_name(name) {
        return None;
    }
    // This computer's own accounts database only: `LookupAccountNameW` does not take
    // `.\` for this computer, and a bare name could find a domain's account.
    let mut buffer: *mut u8 = std::ptr::null_mut();
    // SAFETY: a plain string; Windows allocates the buffer, freed below.
    let got = unsafe { NetUserGetInfo(PCWSTR::null(), &HSTRING::from(name), 23, &mut buffer) };
    if got != NERR_Success || buffer.is_null() {
        return None;
    }
    // SAFETY: level 23 fills a USER_INFO_23 whose SID lives in the same buffer.
    let text = unsafe {
        let info = &*buffer.cast::<USER_INFO_23>();
        if info.usri23_user_sid.is_invalid() {
            None
        } else {
            sid_text(info.usri23_user_sid)
        }
    };
    // SAFETY: the buffer NetUserGetInfo gave.
    unsafe { NetApiBufferFree(Some(buffer.cast_const().cast())) };
    text
}

/// # Safety
/// `sid` is a valid SID.
unsafe fn sid_text(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    // SAFETY: as the function says; the text is freed with LocalFree.
    unsafe {
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let out = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0.cast())));
        out
    }
}

/// A SID allocated by Windows, freed when dropped.
struct OwnedSid(PSID);

impl OwnedSid {
    fn parse(text: &str) -> Option<Self> {
        let mut sid = PSID::default();
        // SAFETY: Windows allocates the SID; Drop frees it.
        unsafe { ConvertStringSidToSidW(&HSTRING::from(text), &mut sid) }.ok()?;
        Some(Self(sid))
    }
}

impl Drop for OwnedSid {
    fn drop(&mut self) {
        // SAFETY: the SID ConvertStringSidToSidW allocated, freed once.
        unsafe {
            LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

/// What an entry for an account does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Read and run.
    Read,
    /// Read, run, write and delete ("Modify").
    Write,
    /// Everything, the permissions and the owner too: the player's own ([`own_fully`]).
    Full,
    /// Reading the entries and no more: what a file's owner has as its owner
    /// ([`OWNER_RIGHTS`]).
    OwnerReads,
    /// The folder itself may be listed and passed through, nothing in it: Java's
    /// `toRealPath` looks each folder of a path up in the one above it.
    List,
    /// Everything in the folder is refused, except where a folder or file inside allows
    /// it explicitly (explicit entries come before inherited ones).
    DenyBelow,
    /// The folder itself: everything refused but what [`Entry::List`] allows.
    DenyHere,
    /// No writes, deletes or permission changes.
    DenyWrite,
}

impl Entry {
    fn mask(self) -> u32 {
        match self {
            Self::Read => READ_EXEC,
            Self::Write => MODIFY,
            Self::OwnerReads => READ_CONTROL_RIGHT,
            Self::List => LIST_ONLY,
            Self::DenyBelow | Self::Full => FILE_ALL,
            Self::DenyHere => FILE_ALL & !LIST_ONLY,
            Self::DenyWrite => WRITES,
        }
    }

    fn deny(self) -> bool {
        matches!(self, Self::DenyBelow | Self::DenyHere | Self::DenyWrite)
    }

    /// The entry's inheritance on a folder, as `EXPLICIT_ACCESS_W` takes it and as its
    /// ACE's flags show it.
    fn inheritance(self, folder: bool) -> (ACE_FLAGS, u32) {
        let both = OBJECT_INHERIT_ACE.0 | CONTAINER_INHERIT_ACE.0;
        match self {
            _ if !folder => (NO_INHERITANCE, 0),
            Self::List | Self::DenyHere => (NO_INHERITANCE, 0),
            Self::DenyBelow => (
                ACE_FLAGS(SUB_CONTAINERS_AND_OBJECTS_INHERIT.0 | INHERIT_ONLY_ACE.0),
                both | INHERIT_ONLY_ACE.0,
            ),
            _ => (SUB_CONTAINERS_AND_OBJECTS_INHERIT, both),
        }
    }
}

/// List a folder, read its attributes, wait on it: no READ_CONTROL (its owner and
/// entries), no extended attributes.
const LIST_ONLY: u32 = 0x0001 | 0x0080 | 0x0010_0000;

/// Everything of a file or folder.
const FILE_ALL: u32 = 0x001F_01FF;
/// Write, append, extended attributes, delete a child, attributes, delete, change the
/// permissions or the owner.
const WRITES: u32 =
    0x0002 | 0x0004 | 0x0010 | 0x0040 | 0x0100 | 0x0001_0000 | 0x0004_0000 | 0x0008_0000;

/// Gives `sid` (an account's, from [`sid_of`]) the entry `entry` on `path`: on a folder
/// for everything in it and what is made there later, on a file for that file. When the
/// folder has a read or write entry already, it is passed on below again: a file moved
/// in from another folder (a download, a mod from the depot) keeps the entries it
/// inherited there, and would stay shut to the game.
pub fn grant(path: &Path, sid: &str, entry: Entry) -> Result<(), u32> {
    let sid = OwnedSid::parse(sid).ok_or(1u32)?;
    let folder = path.is_dir();
    let wide_path = HSTRING::from(path.as_os_str());
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: Windows allocates the descriptor that `dacl` points into, freed below; the
    // new list SetEntriesInAclW allocates is freed with LocalFree.
    unsafe {
        let got = GetNamedSecurityInfoW(
            &wide_path,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            &mut descriptor,
        );
        if got != ERROR_SUCCESS {
            return Err(got.0);
        }
        // What another account closed to the player keeps neither a read nor a refusal from
        // the rest, at the first start and later ones; what the game cannot write stops the
        // start.
        let lenient = entry != Entry::Write;
        let result = if has_entry(dacl, sid.0, entry, folder) {
            if folder && matches!(entry, Entry::Read | Entry::Write) {
                let sids = [sid_bytes(sid.0)];
                pass_on(path, Walk::Access(&sids), WALK_MAX, lenient).map(|_| ())
            } else {
                Ok(())
            }
        } else if folder && matches!(entry, Entry::List | Entry::DenyHere) {
            // The folder alone: nothing below it is visited again (the player's own
            // folder may be large, and other programs' entries stay as they are).
            add_here(&wide_path, descriptor, dacl, sid.0, entry)
        } else {
            give(path, &[(&sid, entry)], lenient)
        };
        LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

/// Gives the player everything on `folder`, a place of the game's, and on what is made in
/// it later.
///
/// On a drive that gives its users Modify and no more (another disk's root, `C:\`), the
/// player owns their files but may not label them, and has no say at all over a file the
/// game made, which the game's account owns: the next start could not give it to the
/// account without the network.
///
/// The player alone has a say over the entries there: the game writes its files and does
/// not change who else may.
pub fn own_fully(folder: &Path) -> Result<(), u32> {
    let player = current_user_sid().ok_or(1u32)?;
    let player = OwnedSid::parse(&player).ok_or(1u32)?;
    let owners = OwnedSid::parse(OWNER_RIGHTS).ok_or(1u32)?;
    // Their own entry on the folder itself, whatever it inherits: a folder moved elsewhere
    // loses what it inherited and keeps the owners' entry, which would shut the player out.
    // Both at once, on each file too: with the owners' entry the player's say comes from
    // their own alone. What another account closed to the player stays as it is.
    give(
        folder,
        &[(&player, Entry::Full), (&owners, Entry::OwnerReads)],
        true,
    )
}

/// Gives `path`, no link, those of `entries` it does not have, and everything in a folder
/// what it then passes on. What is below comes first and the folder last: a start stopped
/// midway finds the entry missing and does it all again. `lenient`: a file that the player may not
/// change is passed over.
fn give(path: &Path, entries: &[(&OwnedSid, Entry)], lenient: bool) -> Result<(), u32> {
    let place = open_itself(path, READ_CONTROL_RIGHT | WRITE_DAC_RIGHT)?;
    let folder = is_folder(&place)?;
    let stored = Stored::of(&place)?;
    let list = list_of(&stored.list())?;
    // SAFETY: `list` is a valid list, and so are the SIDs, through the calls.
    let missing: Vec<EXPLICIT_ACCESS_W> = entries
        .iter()
        .filter(|(sid, entry)| !unsafe { has_entry(list.as_ptr().cast(), sid.0, *entry, folder) })
        .map(|(sid, entry)| explicit(sid.0, *entry, folder))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    // A folder without marks of what it inherited gets them, so that what is made in it
    // later has them too.
    let above = if !folder || stored.marked() || stored.protected() {
        None
    } else {
        std::path::absolute(path)
            .ok()
            .and_then(|path| open_place(path.parent()?, READ_CONTROL_RIGHT).ok())
            .and_then(|above| Stored::of(&above).ok())
    };
    let list = match above {
        Some(above) => list_of(&slices(&stored.renewed(&above.aces, true, &[])?))?,
        None => list,
    };
    let mut merged: *mut ACL = std::ptr::null_mut();
    // SAFETY: `list` and the SIDs live through the calls; the new list Windows allocates is
    // copied and freed.
    let given = unsafe {
        let made = SetEntriesInAclW(Some(&missing), Some(list.as_ptr().cast()), &mut merged);
        if made != ERROR_SUCCESS {
            return Err(made.0);
        }
        let given = aces_of(merged);
        LocalFree(Some(HLOCAL(merged.cast())));
        given?
    };
    // SAFETY: valid SIDs that live through the call.
    let sids: Vec<Vec<u8>> = entries
        .iter()
        .map(|(sid, _)| unsafe { sid_bytes(sid.0) })
        .collect();
    let walk = Walk::Access(&sids);
    set_through(&place, path, walk, given, stored.protected(), lenient)
}

/// Writes `list` as the open `place`'s access entries, after everything below it at
/// `path` took what that list passes on.
fn set_through(
    place: &std::fs::File,
    path: &Path,
    walk: Walk,
    list: Vec<Vec<u8>>,
    protected: bool,
    lenient: bool,
) -> Result<(), u32> {
    let top = Passing::of(walk, list);
    if !is_folder(place)? {
        return write_access(place, &top.all, protected);
    }
    let mut walker = Walker::new(walk, place, path, usize::MAX)?;
    walker.lenient = lenient;
    walker.run(path, &top)?;
    write_access(place, &top.all, protected)?;
    // What was made in the folder itself after it was listed has its old entries.
    walker.late = true;
    walker.run(path, &top)
}

/// Whoever owns a file (OWNER RIGHTS). Its entry stands in place of the say over the
/// entries that Windows gives every owner.
const OWNER_RIGHTS: &str = "S-1-3-4";

/// # Safety
/// `dacl` is null or a valid ACL; `sid` a valid SID.
unsafe fn has_entry(dacl: *const ACL, sid: PSID, entry: Entry, folder: bool) -> bool {
    if dacl.is_null() {
        return false;
    }
    let (kind, mask) = if entry.deny() {
        (ACCESS_DENIED_ACE_TYPE, entry.mask())
    } else {
        (ACCESS_ALLOWED_ACE_TYPE, entry.mask())
    };
    // SAFETY: as the function says; each ACE GetAce gives lies inside the ACL. Allowed
    // and denied entries have the same layout.
    unsafe {
        for index in 0..u32::from((*dacl).AceCount) {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            if GetAce(dacl, index, &mut ace).is_err() || ace.is_null() {
                continue;
            }
            let header = &*(ace as *const ACE_HEADER);
            if u32::from(header.AceType) != kind {
                continue;
            }
            let flags = u32::from(header.AceFlags);
            let shape = OBJECT_INHERIT_ACE.0 | CONTAINER_INHERIT_ACE.0 | INHERIT_ONLY_ACE.0;
            // Only our own explicit entry, with this entry's inheritance: an inherited
            // one may go with its parent's.
            if flags & INHERITED_ACE.0 != 0 || flags & shape != entry.inheritance(folder).1 {
                continue;
            }
            let allowed = &*(ace as *const ACCESS_ALLOWED_ACE);
            let ace_sid = PSID(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast());
            if allowed.Mask & mask == mask && EqualSid(ace_sid, sid).is_ok() {
                return true;
            }
        }
    }
    false
}

/// Most objects a start's walk looks at below a place that has its entry already, and how
/// deep any walk goes. Past them it stops and says so: what it did not reach only stays as
/// it was.
const WALK_MAX: usize = 200_000;
const WALK_DEPTH: usize = 128;

/// ACE flags: inherit to files, to folders, not further, only below, inherited.
const OI: u32 = 0x01;
const CI: u32 = 0x02;
const NP: u32 = 0x04;
const IO: u32 = 0x08;
const INHERITED: u32 = 0x10;
const SHAPE: u32 = OI | CI | NP | IO | INHERITED;

/// One access or label entry, as compared between a folder and what is in it.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Ace {
    kind: u32,
    flags: u32,
    mask: u32,
    sid: Vec<u8>,
}

impl Ace {
    /// The access or label entry `ace` holds; `None` for another kind.
    fn read(ace: &[u8]) -> Option<Self> {
        let kind = u32::from(*ace.first()?);
        if ![
            ACCESS_ALLOWED_ACE_TYPE,
            ACCESS_DENIED_ACE_TYPE,
            LABEL_ACE_TYPE,
        ]
        .contains(&kind)
        {
            return None;
        }
        // A SID: its revision, the count of its parts, six bytes, four for each part.
        let length = 8 + 4 * usize::from(*ace.get(9)?);
        Some(Self {
            kind,
            flags: u32::from(ace[1]) & SHAPE,
            mask: u32::from_le_bytes(ace.get(4..8)?.try_into().ok()?),
            sid: ace.get(8..8 + length)?.to_vec(),
        })
    }

    /// The entry as Windows keeps it: type, flags, size, mask, SID.
    fn bytes(&self) -> Vec<u8> {
        let size = (8 + self.sid.len()) as u16;
        let mut ace = vec![self.kind as u8, self.flags as u8];
        ace.extend(size.to_le_bytes());
        ace.extend(self.mask.to_le_bytes());
        ace.extend(&self.sid);
        ace
    }
}

/// Which list a walk passes on: the account's access entries, or the integrity label.
#[derive(Clone, Copy)]
enum Walk<'a> {
    /// The DACL entries naming one of these SIDs (their bytes).
    Access(&'a [Vec<u8>]),
    Label,
}

impl Walk<'_> {
    fn info(self) -> windows::Win32::Security::OBJECT_SECURITY_INFORMATION {
        match self {
            Self::Access(_) => DACL_SECURITY_INFORMATION,
            Self::Label => LABEL_SECURITY_INFORMATION,
        }
    }

    fn protected(self) -> SECURITY_DESCRIPTOR_CONTROL {
        match self {
            Self::Access(_) => SE_DACL_PROTECTED,
            Self::Label => windows::Win32::Security::SE_SACL_PROTECTED,
        }
    }

    fn counts(self, ace: &Ace) -> bool {
        match self {
            Self::Access(sids) => {
                (ace.kind == ACCESS_ALLOWED_ACE_TYPE || ace.kind == ACCESS_DENIED_ACE_TYPE)
                    && sids.contains(&ace.sid)
            }
            Self::Label => ace.kind == LABEL_ACE_TYPE,
        }
    }
}

/// SYSTEM_MANDATORY_LABEL_ACE_TYPE.
const LABEL_ACE_TYPE: u32 = 0x11;

/// What a folder's entries `parent` pass on to a file or folder in it, in order: what
/// Windows computes when it inherits. Masks are taken as they are: every grant here uses
/// specific rights ([`Entry::mask`]). A GENERIC_* entry would be mapped on the child and
/// never match, so the walk would set it anew at each start: slower, not wrong.
fn passed_on(parent: &[Ace], folder: bool) -> Vec<Ace> {
    parent
        .iter()
        .filter_map(|ace| {
            let flags = if folder {
                if ace.flags & CI != 0 {
                    if ace.flags & NP != 0 {
                        INHERITED
                    } else {
                        INHERITED | (ace.flags & (OI | CI))
                    }
                } else if ace.flags & OI != 0 && ace.flags & NP == 0 {
                    INHERITED | OI | IO
                } else {
                    return None;
                }
            } else if ace.flags & OI != 0 {
                INHERITED
            } else {
                return None;
            };
            Some(Ace {
                flags,
                ..ace.clone()
            })
        })
        .collect()
}

/// One object's list as a walk reads it.
struct Listed {
    protected: bool,
    /// The entries the walk compares, own and inherited.
    entries: Vec<Ace>,
    /// Every own entry, as bytes, in order.
    own: Vec<Vec<u8>>,
    /// Every inherited entry, as bytes, in order.
    passed: Vec<Vec<u8>>,
    /// Windows could not tell inherited entries from own ones ([`stored_protected`]):
    /// all of them are in `own`.
    unmarked: bool,
}

/// Reads `path`'s list for `walk`; `None` when it is gone.
fn read_list(path: &HSTRING, walk: Walk) -> Result<Option<Listed>, u32> {
    let mut list: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let (dacl, sacl) = match walk {
        Walk::Access(_) => (Some(&mut list as *mut _), None),
        Walk::Label => (None, Some(&mut list as *mut _)),
    };
    // SAFETY: Windows allocates the descriptor that `list` points into, freed below; each
    // ACE lies inside the ACL, and access and label entries carry their SID after the
    // mask, in the same layout.
    unsafe {
        let got = GetNamedSecurityInfoW(
            path,
            SE_FILE_OBJECT,
            walk.info(),
            None,
            None,
            dacl,
            sacl,
            &mut descriptor,
        );
        if gone(got.0) {
            return Ok(None);
        }
        if got != ERROR_SUCCESS {
            return Err(got.0);
        }
        let mut control = 0u16;
        let mut revision = 0u32;
        let asked = GetSecurityDescriptorControl(descriptor, &mut control, &mut revision);
        let told = SECURITY_DESCRIPTOR_CONTROL(control) & walk.protected() == walk.protected();
        let stored = if told {
            stored_protected(path, walk)
        } else {
            Ok(false)
        };
        // Gone since the first look.
        if stored.is_err_and(gone) {
            LocalFree(Some(HLOCAL(descriptor.0)));
            return Ok(None);
        }
        let result = (|| {
            asked.map_err(|_| 10u32)?;
            let protected = stored?;
            let mut read = Listed {
                protected,
                entries: Vec::new(),
                own: Vec::new(),
                passed: Vec::new(),
                unmarked: told && !protected,
            };
            if list.is_null() {
                return Ok(read);
            }
            for index in 0..u32::from((*list).AceCount) {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(list, index, &mut ace).is_err() || ace.is_null() {
                    return Err(3);
                }
                let header = &*(ace as *const ACE_HEADER);
                let flags = u32::from(header.AceFlags);
                let bytes =
                    std::slice::from_raw_parts(ace as *const u8, usize::from(header.AceSize));
                if flags & INHERITED == 0 {
                    read.own.push(bytes.to_vec());
                } else {
                    read.passed.push(bytes.to_vec());
                }
                let kind = u32::from(header.AceType);
                if kind != ACCESS_ALLOWED_ACE_TYPE
                    && kind != ACCESS_DENIED_ACE_TYPE
                    && kind != LABEL_ACE_TYPE
                {
                    continue;
                }
                let allowed = &*(ace as *const ACCESS_ALLOWED_ACE);
                let ace_sid = PSID(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast());
                let entry = Ace {
                    kind,
                    flags: flags & SHAPE,
                    mask: allowed.Mask,
                    sid: sid_bytes(ace_sid),
                };
                if walk.counts(&entry) {
                    read.entries.push(entry);
                }
            }
            Ok(read)
        })();
        LocalFree(Some(HLOCAL(descriptor.0)));
        result.map(Some)
    }
}

/// Whether Windows' number says that a file is not there (any more).
fn gone(code: u32) -> bool {
    code == ERROR_FILE_NOT_FOUND.0 || code == ERROR_PATH_NOT_FOUND.0
}

/// Windows' number for `error`.
fn number(error: windows::core::Error) -> u32 {
    (error.code().0 as u32) & 0xFFFF
}

/// Every entry of `list`, as bytes, in order.
///
/// # Safety
/// `list` is null or a valid ACL.
unsafe fn aces_of(list: *const ACL) -> Result<Vec<Vec<u8>>, u32> {
    let mut found = Vec::new();
    if list.is_null() {
        return Ok(found);
    }
    // SAFETY: as the function says; each ACE GetAce gives lies inside the list.
    unsafe {
        for index in 0..u32::from((*list).AceCount) {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            GetAce(list, index, &mut ace).map_err(number)?;
            let size = usize::from((*(ace as *const ACE_HEADER)).AceSize);
            found.push(std::slice::from_raw_parts(ace as *const u8, size).to_vec());
        }
    }
    Ok(found)
}

fn slices(aces: &[Vec<u8>]) -> Vec<&[u8]> {
    aces.iter().map(Vec::as_slice).collect()
}

/// The owner and the access entries of an open file or folder, as the disk has them.
struct Stored {
    descriptor: Vec<u64>,
    control: u16,
    aces: Vec<Vec<u8>>,
}

impl Stored {
    /// Of `file`, opened with `READ_CONTROL`.
    fn of(file: &std::fs::File) -> Result<Self, u32> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
        use windows::Win32::Security::{
            GROUP_SECURITY_INFORMATION, GetKernelObjectSecurity, GetSecurityDescriptorDacl,
            OWNER_SECURITY_INFORMATION,
        };
        let info =
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        let mut descriptor = vec![0u64; 128];
        loop {
            let size = (descriptor.len() * 8) as u32;
            let stored = PSECURITY_DESCRIPTOR(descriptor.as_mut_ptr().cast());
            let mut needed = 0u32;
            // SAFETY: `descriptor` is `size` bytes long and lives through the calls, and the
            // list lies inside it; the handle stays open (the file is borrowed).
            unsafe {
                let handle = HANDLE(file.as_raw_handle());
                match GetKernelObjectSecurity(handle, info.0, Some(stored), size, &mut needed) {
                    Ok(()) => {
                        let (mut control, mut revision) = (0u16, 0u32);
                        GetSecurityDescriptorControl(stored, &mut control, &mut revision)
                            .map_err(number)?;
                        let mut list: *mut ACL = std::ptr::null_mut();
                        let (mut present, mut default) = Default::default();
                        GetSecurityDescriptorDacl(stored, &mut present, &mut list, &mut default)
                            .map_err(number)?;
                        let aces = aces_of(list)?;
                        return Ok(Self {
                            descriptor,
                            control,
                            aces,
                        });
                    }
                    Err(e) if number(e.clone()) != ERROR_INSUFFICIENT_BUFFER.0 => {
                        return Err(number(e));
                    }
                    Err(e) if needed <= size => return Err(number(e)),
                    Err(_) => {}
                }
            }
            descriptor = vec![0u64; (needed as usize).div_ceil(8)];
        }
    }

    fn list(&self) -> Vec<&[u8]> {
        slices(&self.aces)
    }

    fn protected(&self) -> bool {
        self.control & SE_DACL_PROTECTED.0 != 0
    }

    /// Whether the entries say which of them were inherited ([`stored_protected`]).
    fn marked(&self) -> bool {
        self.control & SE_DACL_AUTO_INHERITED.0 != 0
    }

    /// The entries this file has once it takes anew what a folder with the entries `above`
    /// passes on. Allowed entries of `accounts` that came without marks are left out: they
    /// can only be from another place.
    fn renewed(
        &self,
        above: &[Vec<u8>],
        dir: bool,
        accounts: &[Vec<u8>],
    ) -> Result<Vec<Vec<u8>>, u32> {
        let own: Vec<Vec<u8>> = self
            .aces
            .iter()
            .filter(|ace| u32::from(ace[1]) & INHERITED == 0)
            .cloned()
            .collect();
        if self.marked() {
            return self.inheriting(above, &own, dir);
        }
        let passed = self.inheriting(above, &[], dir)?;
        if not_in(&own, &passed).is_empty() {
            return Ok(passed);
        }
        // What it inherited in its old folder is among its own entries. What this folder
        // passes on as well goes, an allowed entry alone: what refuses something stays.
        let allowed: Vec<Vec<u8>> = passed
            .into_iter()
            .filter(|ace| u32::from(ace[0]) == ACCESS_ALLOWED_ACE_TYPE)
            .collect();
        let mut own = not_in(&own, &allowed);
        own.retain(|ace| {
            Ace::read(ace).is_none_or(|ace| {
                ace.kind != ACCESS_ALLOWED_ACE_TYPE || !accounts.contains(&ace.sid)
            })
        });
        self.inheriting(above, &own, dir)
    }

    /// `own` and what a folder with the entries `above` passes on to this file, as Windows
    /// computes it (a maker's entry becomes the owner's, general rights a file's).
    fn inheriting(
        &self,
        above: &[Vec<u8>],
        own: &[Vec<u8>],
        dir: bool,
    ) -> Result<Vec<Vec<u8>>, u32> {
        use windows::Win32::Security::{
            CreatePrivateObjectSecurityEx, DestroyPrivateObjectSecurity, GENERIC_MAPPING,
            GetSecurityDescriptorDacl, GetSecurityDescriptorGroup, GetSecurityDescriptorOwner,
            SEF_AVOID_OWNER_CHECK, SEF_AVOID_OWNER_RESTRICTION, SEF_AVOID_PRIVILEGE_CHECK,
            SEF_DACL_AUTO_INHERIT, SetSecurityDescriptorGroup, SetSecurityDescriptorOwner,
        };
        use windows::Win32::Storage::FileSystem::{
            FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
        };
        let above = list_of(&slices(above))?;
        let own = list_of(&slices(own))?;
        // The file is there already, and whether its entries may change is for the write to
        // say: the owners' entry of the folder ([`OWNER_RIGHTS`]) would refuse it here.
        let flags = SEF_DACL_AUTO_INHERIT
            | SEF_AVOID_OWNER_CHECK
            | SEF_AVOID_PRIVILEGE_CHECK
            | SEF_AVOID_OWNER_RESTRICTION;
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ.0,
            GenericWrite: FILE_GENERIC_WRITE.0,
            GenericExecute: FILE_GENERIC_EXECUTE.0,
            GenericAll: FILE_ALL,
        };
        let stored = PSECURITY_DESCRIPTOR(self.descriptor.as_ptr().cast_mut().cast());
        let mut folder = SECURITY_DESCRIPTOR::default();
        let folder = PSECURITY_DESCRIPTOR(std::ptr::from_mut(&mut folder).cast());
        let mut file = SECURITY_DESCRIPTOR::default();
        let file = PSECURITY_DESCRIPTOR(std::ptr::from_mut(&mut file).cast());
        // SAFETY: the lists, both descriptors and the stored one, which holds the owner and
        // the group, live through the calls; what Windows makes is copied and freed.
        unsafe {
            let (mut owner, mut group) = (PSID::default(), PSID::default());
            let mut default = Default::default();
            GetSecurityDescriptorOwner(stored, &mut owner, &mut default).map_err(number)?;
            GetSecurityDescriptorGroup(stored, &mut group, &mut default).map_err(number)?;
            for (descriptor, list) in [(folder, &above), (file, &own)] {
                InitializeSecurityDescriptor(descriptor, 1).map_err(number)?;
                SetSecurityDescriptorOwner(descriptor, Some(owner), false).map_err(number)?;
                SetSecurityDescriptorGroup(descriptor, Some(group), false).map_err(number)?;
                SetSecurityDescriptorDacl(descriptor, true, Some(list.as_ptr().cast()), false)
                    .map_err(number)?;
            }
            let mut made = PSECURITY_DESCRIPTOR::default();
            CreatePrivateObjectSecurityEx(
                Some(folder),
                Some(file),
                &mut made,
                None,
                dir,
                flags,
                None,
                &mapping,
            )
            .map_err(number)?;
            let mut list: *mut ACL = std::ptr::null_mut();
            let mut present = Default::default();
            let aces = GetSecurityDescriptorDacl(made, &mut present, &mut list, &mut default)
                .map_err(number)
                .and_then(|()| aces_of(list));
            let _ = DestroyPrivateObjectSecurity(&made);
            aces
        }
    }
}

/// Writes `aces` as the whole access list of the open `file`, that one alone: nothing below
/// a folder is visited.
fn write_access(file: &std::fs::File, aces: &[Vec<u8>], protected: bool) -> Result<(), u32> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Security::{SE_DACL_AUTO_INHERIT_REQ, SetKernelObjectSecurity};
    let list = list_of(&slices(aces))?;
    let marks = SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED;
    let marks = if protected {
        marks | SE_DACL_PROTECTED
    } else {
        marks
    };
    let mut fresh = SECURITY_DESCRIPTOR::default();
    let descriptor = PSECURITY_DESCRIPTOR(std::ptr::from_mut(&mut fresh).cast());
    // SAFETY: `list` and `fresh` live through the calls; the handle stays open.
    unsafe {
        InitializeSecurityDescriptor(descriptor, 1).map_err(number)?;
        SetSecurityDescriptorDacl(descriptor, true, Some(list.as_ptr().cast()), false)
            .map_err(number)?;
        SetSecurityDescriptorControl(descriptor, marks, marks).map_err(number)?;
        SetKernelObjectSecurity(
            HANDLE(file.as_raw_handle()),
            DACL_SECURITY_INFORMATION,
            descriptor,
        )
        .map_err(number)
    }
}

/// Whether `path`'s list is cut off from its folder, as the disk has it.
///
/// Files made below a folder whose list was never set through this API (a drive's root,
/// many user profiles) carry no marks of what they inherited. GetNamedSecurityInfoW then
/// compares them with the folder they are in now: one moved in from elsewhere it calls
/// protected, with entries of its own, which would keep it shut to the game.
fn stored_protected(path: &HSTRING, walk: Walk) -> Result<bool, u32> {
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::Security::GetFileSecurityW;
    let mut buffer = vec![0u64; 128];
    loop {
        let stored = PSECURITY_DESCRIPTOR(buffer.as_mut_ptr().cast());
        let size = (buffer.len() * 8) as u32;
        let mut needed = 0u32;
        // SAFETY: `buffer` is `size` bytes long and lives through the calls.
        unsafe {
            let info = walk.info().0;
            if GetFileSecurityW(path, info, Some(stored), size, &mut needed).as_bool() {
                let (mut control, mut revision) = (0u16, 0u32);
                GetSecurityDescriptorControl(stored, &mut control, &mut revision)
                    .map_err(|_| 10u32)?;
                return Ok(control & walk.protected().0 != 0);
            }
            let code = windows::Win32::Foundation::GetLastError();
            if code != ERROR_INSUFFICIENT_BUFFER || needed <= size {
                return Err(code.0);
            }
        }
        buffer = vec![0u64; (needed as usize).div_ceil(8)];
    }
}

/// The bytes of a valid SID.
///
/// # Safety
/// `sid` is a valid SID.
unsafe fn sid_bytes(sid: PSID) -> Vec<u8> {
    use windows::Win32::Security::GetLengthSid;
    // SAFETY: as the function says; a valid SID is GetLengthSid bytes long.
    unsafe { std::slice::from_raw_parts(sid.0 as *const u8, GetLengthSid(sid) as usize).to_vec() }
}

/// A list (an ACL) of `entries`, each a whole ACE, in order, in a buffer it starts.
fn list_of(entries: &[&[u8]]) -> Result<Vec<u64>, u32> {
    let size = 8 + entries.iter().map(|ace| ace.len()).sum::<usize>();
    let size = u32::try_from(size.next_multiple_of(4)).map_err(|_| 11u32)?;
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let new: *mut ACL = buffer.as_mut_ptr().cast();
    // SAFETY: `buffer` is `size` bytes long and holds the list through the calls.
    unsafe {
        InitializeAcl(new, size, ACL_REVISION).map_err(|_| 2u32)?;
        for ace in entries {
            AddAce(
                new,
                ACL_REVISION,
                u32::MAX,
                ace.as_ptr().cast(),
                ace.len() as u32,
            )
            .map_err(|_| 4u32)?;
        }
    }
    Ok(buffer)
}

/// Those of `entries` that came from the folder above.
fn inherited(entries: &[Ace]) -> Vec<Ace> {
    entries
        .iter()
        .filter(|ace| ace.flags & INHERITED != 0)
        .cloned()
        .collect()
}

/// The entries of `own` without those `passed` holds as inherited ones.
fn not_in(own: &[Vec<u8>], passed: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let twice = |own: &Vec<u8>| {
        passed.iter().any(|passed| {
            passed[0] == own[0]
                && u32::from(passed[1]) & !INHERITED == u32::from(own[1])
                && passed[2..] == own[2..]
        })
    };
    own.iter().filter(|own| !twice(own)).cloned().collect()
}

/// Passes `root`'s entries on to everything below it again. An object whose inherited
/// entries are not exactly what its folder passes on now (a file moved in from another
/// folder keeps what it inherited there: a write grant, the data folder's deny) takes
/// them anew and keeps its own. A folder that takes nothing from above is left as it is
/// with all it holds, links and junctions are not followed, and for the label a file
/// with more than one name keeps its own. Each object is written through an open handle,
/// only while it lies in `root`. An object whose access entries cannot be set ends the walk
/// with an error, unless it is `lenient`; one that does not take the label is counted.
fn pass_on(root: &Path, walk: Walk, most: usize, lenient: bool) -> Result<Unlabelled, u32> {
    let place = match open_itself(root, READ_CONTROL_RIGHT) {
        Err(code) if gone(code) => return Ok(Unlabelled::default()),
        place => place?,
    };
    let top = match walk {
        Walk::Access(_) => Passing::of(walk, Stored::of(&place)?.aces),
        Walk::Label => match read_list(&HSTRING::from(root.as_os_str()), walk)? {
            Some(top) => top.into(),
            None => return Ok(Unlabelled::default()),
        },
    };
    let mut walker = Walker::new(walk, &place, root, most)?;
    walker.lenient = lenient;
    walker.run(root, &top)?;
    Ok(walker.unlabelled)
}

/// What a folder passes on.
struct Passing {
    /// Its entries that the walk compares.
    entries: Vec<Ace>,
    /// All its access entries; none in a walk for the label.
    all: Vec<Vec<u8>>,
}

impl Passing {
    fn of(walk: Walk, all: Vec<Vec<u8>>) -> Self {
        Self {
            entries: counted(walk, &all),
            all,
        }
    }
}

impl From<Listed> for Passing {
    fn from(read: Listed) -> Self {
        Self {
            entries: read.entries,
            all: Vec::new(),
        }
    }
}

/// Those of `aces` that `walk` compares.
fn counted(walk: Walk, aces: &[Vec<u8>]) -> Vec<Ace> {
    aces.iter()
        .filter_map(|ace| Ace::read(ace))
        .filter(|ace| walk.counts(ace))
        .collect()
}

struct Walker<'a> {
    walk: Walk<'a>,
    left: usize,
    capped: bool,
    /// An access entry that Windows refuses to set is counted too.
    lenient: bool,
    unlabelled: Unlabelled,
    /// Only what still lacks the entries is gone into: a second look at the top.
    late: bool,
    /// Whether the last object was written.
    wrote: bool,
    /// The place itself, as the walk names it and as Windows does.
    base: std::path::PathBuf,
    root: std::path::PathBuf,
    /// Windows' number for the first ordinary file or folder of the player's that takes
    /// no label at all.
    refused: Option<u32>,
}

impl<'a> Walker<'a> {
    fn new(walk: Walk<'a>, place: &std::fs::File, base: &Path, most: usize) -> Result<Self, u32> {
        Ok(Self {
            walk,
            left: most,
            capped: false,
            lenient: false,
            unlabelled: Unlabelled::default(),
            late: false,
            wrote: false,
            base: base.to_path_buf(),
            root: volume_path(place).ok_or(OUTSIDE)?,
            refused: None,
        })
    }

    fn run(&mut self, root: &Path, top: &Passing) -> Result<(), u32> {
        let most = self.left;
        let result = self.below(root, top, 0);
        if self.capped {
            eprintln!("sandbox: walk capped after {} objects", most - self.left);
        }
        result
    }

    /// Whether the open `file` lies in the place exactly where `path` names it: no folder on
    /// the way leads elsewhere by now, another folder of the place included.
    fn holds(&self, file: &std::fs::File, path: &Path) -> bool {
        path.strip_prefix(&self.base)
            .is_ok_and(|inside| volume_path(file) == Some(self.root.join(inside)))
    }

    /// Counts what did not take the label and goes on; an access entry's error stands.
    fn forgive<T>(&mut self, result: Result<T, u32>) -> Result<Option<T>, u32> {
        let passes = |code| self.lenient && (code == ERROR_ACCESS_DENIED.0 || code == LISTING);
        match (result, self.walk) {
            (Ok(value), _) => Ok(Some(value)),
            (Err(code), Walk::Access(_)) if !passes(code) => Err(code),
            (Err(code), _) => {
                if self.unlabelled.count == 0 {
                    self.unlabelled.code = code;
                }
                self.unlabelled.count += 1;
                Ok(None)
            }
        }
    }

    fn below(&mut self, folder: &Path, parent: &Passing, depth: usize) -> Result<(), u32> {
        if depth >= WALK_DEPTH {
            self.capped = true;
            return Ok(());
        }
        let items = match std::fs::read_dir(folder) {
            // Gone since it was listed.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            items => items,
        };
        let Some(items) = self.forgive(items.map_err(|_| LISTING))? else {
            return Ok(());
        };
        for item in items {
            // A listing that breaks off gives no next item to go on with.
            let Some(item) = self.forgive(item.map_err(|_| LISTING))? else {
                return Ok(());
            };
            let Some(rest) = self.left.checked_sub(1) else {
                self.capped = true;
                return Ok(());
            };
            self.left = rest;
            let Some(kind) = self.forgive(item.file_type().map_err(|_| LISTING))? else {
                continue;
            };
            // A link or junction: what it points to is not the place's.
            if kind.is_symlink() {
                continue;
            }
            let path = item.path();
            let dir = kind.is_dir();
            self.wrote = false;
            let taken = self.inherit_anew(&path, parent, dir);
            let known = self.late && depth == 0 && !self.wrote;
            // The game could not write it and nothing would say so: worlds and settings
            // would be lost. No start.
            if let Some(code) = self.refused {
                return Err(code);
            }
            if let Some(Some(passing)) = self.forgive(taken)?
                && dir
                && !known
            {
                self.below(&path, &passing, depth + 1)?;
            }
        }
        Ok(())
    }

    /// Gives `path` what its folder passes on unless it has exactly that; what it passes on
    /// after, or `None` when it takes nothing from above (or is gone, or is a shared
    /// file the label leaves alone).
    fn inherit_anew(
        &mut self,
        path: &Path,
        parent: &Passing,
        dir: bool,
    ) -> Result<Option<Passing>, u32> {
        let accounts = match self.walk {
            Walk::Access(accounts) => accounts,
            Walk::Label => return self.label_below(path, &parent.entries, dir),
        };
        let taken = (|| {
            let read = match open_itself(path, READ_CONTROL_RIGHT) {
                // Closed to the player, its owner too (an open file takes more than reading
                // its entries). Cut off from its folder, it is left as it is.
                Err(code) if code == ERROR_ACCESS_DENIED.0 => {
                    let list = read_list(&HSTRING::from(path.as_os_str()), self.walk)?;
                    return if list.is_none_or(|list| list.protected) {
                        Ok(None)
                    } else {
                        Err(code)
                    };
                }
                file => Stored::of(&file?)?,
            };
            if read.protected() {
                return Ok(None);
            }
            if inherited(&counted(self.walk, &read.aces)) == passed_on(&parent.entries, dir) {
                return Ok(Some(read.aces));
            }
            // Read again: from here on it is this very file, whatever takes its name.
            let file = open_itself(path, READ_CONTROL_RIGHT | WRITE_DAC_RIGHT)?;
            if !self.holds(&file, path) {
                return Err(OUTSIDE);
            }
            let read = Stored::of(&file)?;
            if read.protected() {
                return Ok(None);
            }
            let aces = read.renewed(&parent.all, dir, accounts)?;
            write_access(&file, &aces, false)?;
            self.wrote = true;
            Ok(Some(aces))
        })();
        match taken {
            Err(code) if gone(code) => Ok(None),
            taken => Ok(taken?.map(|aces| Passing::of(self.walk, aces))),
        }
    }

    /// [`Walker::inherit_anew`] for the label.
    fn label_below(
        &mut self,
        path: &Path,
        parent: &[Ace],
        dir: bool,
    ) -> Result<Option<Passing>, u32> {
        let wide = HSTRING::from(path.as_os_str());
        let Some(read) = read_list(&wide, self.walk)? else {
            return Ok(None);
        };
        if read.protected {
            return Ok(None);
        }
        if inherited(&read.entries) == passed_on(parent, dir) {
            return Ok(Some(read.into()));
        }
        if !dir && link_count(path) != Some(1) {
            return Ok(None);
        }
        if !self.label_anew(path, &read, parent, dir)? {
            return Ok(None);
        }
        Ok(read_list(&wide, self.walk)?.map(Passing::from))
    }

    /// Gives `path` the label its folder passes on, after its own; `false` when it is gone.
    /// The list is written whole, since asking Windows to pass it on
    /// (`UNPROTECTED_SACL_SECURITY_INFORMATION`) takes an administrator's right.
    fn label_anew(
        &mut self,
        path: &Path,
        read: &Listed,
        parent: &[Ace],
        dir: bool,
    ) -> Result<bool, u32> {
        let passed: Vec<Vec<u8>> = passed_on(parent, dir).iter().map(Ace::bytes).collect();
        let own = if read.unmarked {
            not_in(&read.own, &passed)
        } else {
            read.own.clone()
        };
        let label: Vec<&[u8]> = own.iter().chain(&passed).map(Vec::as_slice).collect();
        let label = list_of(&label)?;
        let set = open_itself(path, WRITE_OWNER_RIGHT | READ_CONTROL_RIGHT).and_then(|file| {
            if !self.holds(&file, path) {
                return Err(OUTSIDE);
            }
            // SAFETY: `label` holds the list through the call.
            unsafe { label_open(&file, label.as_ptr().cast()) }
        });
        match set {
            Err(code) if code == ERROR_ACCESS_DENIED.0 && self.ordinary(path, read, dir) => {
                self.refused = Some(code);
                Err(code)
            }
            Err(code) if gone(code) => Ok(false),
            set => set.map(|()| true),
        }
    }

    /// Whether the player closed nothing about `path`: one name, no label of its own, every
    /// entry from the folder above. A shared file, and one the player gave entries of its
    /// own or cut off from its folder, stay as they are.
    fn ordinary(&self, path: &Path, label: &Listed, dir: bool) -> bool {
        let wide = HSTRING::from(path.as_os_str());
        label.own.is_empty()
            && (dir || link_count(path) == Some(1))
            && read_list(&wide, Walk::Access(&[]))
                .is_ok_and(|list| list.is_some_and(|list| !list.protected && list.own.is_empty()))
    }
}

/// `entry` for the account `sid`, as `SetEntriesInAclW` takes it.
fn explicit(sid: PSID, entry: Entry, folder: bool) -> EXPLICIT_ACCESS_W {
    EXPLICIT_ACCESS_W {
        grfAccessPermissions: entry.mask(),
        grfAccessMode: if entry.deny() {
            DENY_ACCESS
        } else {
            GRANT_ACCESS
        },
        grfInheritance: entry.inheritance(folder).0,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_USER,
            ptstrName: PWSTR(sid.0.cast()),
            ..Default::default()
        },
    }
}

/// Adds `entry`, one that nothing below inherits, to the folder `path` alone.
///
/// # Safety
/// `descriptor` is a valid descriptor, `dacl` null or a valid ACL, `sid` a valid SID.
unsafe fn add_here(
    path: &HSTRING,
    descriptor: PSECURITY_DESCRIPTOR,
    dacl: *const ACL,
    sid: PSID,
    entry: Entry,
) -> Result<(), u32> {
    let mut new_dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: as the function says; the new list is freed below. SetEntriesInAclW puts a
    // denied entry before the allowed ones.
    unsafe {
        let made = SetEntriesInAclW(
            Some(&[explicit(sid, entry, true)]),
            Some(dacl),
            &mut new_dacl,
        );
        if made != ERROR_SUCCESS {
            return Err(made.0);
        }
        let set = set_here(path, descriptor, new_dacl);
        LocalFree(Some(HLOCAL(new_dacl.cast())));
        set
    }
}

/// Writes `dacl` as `path`'s list of entries with `SetFileSecurityW`, which visits
/// nothing below it, keeping the protected and auto-inherited bits of `descriptor`.
///
/// # Safety
/// `descriptor` is a valid descriptor, `dacl` a valid ACL.
unsafe fn set_here(
    path: &HSTRING,
    descriptor: PSECURITY_DESCRIPTOR,
    dacl: *const ACL,
) -> Result<(), u32> {
    let keep = SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED;
    // SAFETY: as the function says; `fresh` lives through the calls.
    unsafe {
        let mut control = 0u16;
        let mut revision = 0u32;
        GetSecurityDescriptorControl(descriptor, &mut control, &mut revision).map_err(|_| 1u32)?;
        let mut fresh = SECURITY_DESCRIPTOR::default();
        let new = PSECURITY_DESCRIPTOR(std::ptr::from_mut(&mut fresh).cast());
        InitializeSecurityDescriptor(new, 1).map_err(|_| 2u32)?;
        SetSecurityDescriptorDacl(new, true, Some(dacl), false).map_err(|_| 3u32)?;
        SetSecurityDescriptorControl(new, keep, SECURITY_DESCRIPTOR_CONTROL(control) & keep)
            .map_err(|_| 4u32)?;
        if SetFileSecurityW(path, DACL_SECURITY_INFORMATION, new).as_bool() {
            Ok(())
        } else {
            Err(5)
        }
    }
}

/// Takes `sid`'s own [`Entry::List`] off `path`, matched by its account, rights and
/// inheritance, and nothing else. `Ok` when it is not there.
pub fn remove_list(path: &Path, sid: &str) -> Result<(), u32> {
    remove_own(path, sid, Entry::List, true)
}

/// Takes `sid`'s own [`Entry::DenyWrite`] off the file `path` (one [`deny_shared_writes`]
/// set), and nothing else. `Ok` when it is not there.
pub fn remove_file_deny(path: &Path, sid: &str) -> Result<(), u32> {
    remove_own(path, sid, Entry::DenyWrite, false)
}

/// Gives `sid` an [`Entry::DenyWrite`] on the file `path` when it has more than one name
/// (a hard link the launcher made: the mod store's, another installation's, the old
/// games' assets). The entry lives on the file, so it holds through every name it has
/// and gets later: a game cannot write a file other installations share. `Ok(false)`:
/// the file has one name. An error names the step that failed, with Windows' number.
pub fn deny_shared_writes(path: &Path, sid: &str) -> Result<bool, (&'static str, u32)> {
    match link_count(path) {
        Some(1) => Ok(false),
        Some(_) => {
            grant(path, sid, Entry::DenyWrite).map_err(|code| ("deny", code))?;
            label_medium(path).map_err(|code| ("label", code))?;
            Ok(true)
        }
        None => Err(("count of names", 6)),
    }
}

/// How many names (hard links) the file at `path` has; `None` when it cannot be asked.
pub fn link_count(path: &Path) -> Option<u32> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    // Opened for its attributes only, a link itself rather than what it points to.
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
        .ok()?;
    names_of(&file)
}

/// How many names an open file has.
fn names_of(file: &std::fs::File) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` is open and `info` lives through the call.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
    Some(info.nNumberOfLinks)
}

/// Takes `sid`'s own `entry` off `path`, matched by its kind, rights and inheritance.
fn remove_own(path: &Path, sid: &str, entry: Entry, folder: bool) -> Result<(), u32> {
    let sid = OwnedSid::parse(sid).ok_or(1u32)?;
    let wide_path = HSTRING::from(path.as_os_str());
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: Windows allocates the descriptor that `dacl` points into, freed below; the
    // new list lives in `buffer` through the calls; each ACE lies inside the ACL.
    unsafe {
        let got = GetNamedSecurityInfoW(
            &wide_path,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            &mut descriptor,
        );
        if got != ERROR_SUCCESS {
            return Err(got.0);
        }
        let result = (|| {
            if dacl.is_null() || !has_entry(dacl, sid.0, entry, folder) {
                return Ok(());
            }
            let size = u32::from((*dacl).AclSize);
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let new: *mut ACL = buffer.as_mut_ptr().cast();
            InitializeAcl(new, size, ACE_REVISION(u32::from((*dacl).AclRevision)))
                .map_err(|_| 2u32)?;
            for index in 0..u32::from((*dacl).AceCount) {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace).is_err() || ace.is_null() {
                    return Err(3);
                }
                let header = &*(ace as *const ACE_HEADER);
                if is_exact_entry(ace, sid.0, entry, folder) {
                    continue;
                }
                AddAce(
                    new,
                    ACE_REVISION(u32::from((*dacl).AclRevision)),
                    u32::MAX,
                    ace,
                    u32::from(header.AceSize),
                )
                .map_err(|_| 4u32)?;
            }
            set_here(&wide_path, descriptor, new)
        })();
        LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

/// Takes `sid`'s own allowed entries off `path` (a grant the ledger says an ended start
/// made, [`crate::grants`]), and what they passed on to everything in it. Its denied
/// entries, others' entries and inherited ones stay. `Ok` when it has none.
pub fn revoke(path: &Path, sid: &str) -> Result<(), u32> {
    let sid = OwnedSid::parse(sid).ok_or(1u32)?;
    // SAFETY: a valid SID that lives through the call.
    let sids = [unsafe { sid_bytes(sid.0) }];
    let stored = Stored::of(&open_itself(path, READ_CONTROL_RIGHT)?)?;
    let kept: Vec<Vec<u8>> = stored
        .aces
        .iter()
        .filter(|ace| {
            Ace::read(ace).is_none_or(|ace| {
                ace.kind != ACCESS_ALLOWED_ACE_TYPE
                    || ace.flags & INHERITED != 0
                    || !sids.contains(&ace.sid)
            })
        })
        .cloned()
        .collect();
    if kept.len() == stored.aces.len() {
        return Ok(());
    }
    let place = open_itself(path, READ_CONTROL_RIGHT | WRITE_DAC_RIGHT)?;
    let walk = Walk::Access(&sids);
    // What another account closed to the player stays as it is.
    set_through(&place, path, walk, kept, stored.protected(), true)
}

/// Groups that hold every account of the computer: Everyone, Authenticated Users,
/// Interactive, Users and Guests.
const EVERYBODY: &[&str] = &[
    "S-1-1-0",
    "S-1-5-11",
    "S-1-5-4",
    "S-1-5-32-545",
    "S-1-5-32-546",
];

/// Keeps the file at `path` from other accounts of the computer, as mode 0600 does on
/// Unix: its list stops inheriting, keeps every entry it had but those that let in
/// [`EVERYBODY`], and gets one for this account. So a secret written in a data folder
/// that sits where every user may read (`C:\Games`) is this player's, and the sandbox
/// accounts' grants on its folder still reach it.
pub fn keep_private(path: &Path) -> Result<(), u32> {
    keep_private_at(&Held::Named(HSTRING::from(path.as_os_str())))
}

/// [`keep_private`] for a file held open, with `READ_CONTROL` and `WRITE_DAC`: the file
/// itself, whatever its path leads to now.
pub fn keep_private_open(file: &std::fs::File) -> Result<(), u32> {
    use std::os::windows::io::AsRawHandle;
    keep_private_at(&Held::Open(HANDLE(file.as_raw_handle())))
}

/// Administrators, the owner of what a process with an administrator's full token makes.
const ADMINISTRATORS: &str = "S-1-5-32-544";

/// Makes `path`, a folder right inside one every account may write to (ProgramData),
/// the player's alone: the launcher's data when Java can't take the user folder's path
/// (`data_place::default_place`). Made when missing; refused when it is a link or junction,
/// or another account made it (an administrator's run of this player's launcher counts as
/// the player); then closed to every other account as [`keep_private`] does. Until it
/// holds the player's [`OWN_FOLDER_MARK`], it must still be empty once closed: anything
/// another account slipped in before would be theirs.
pub fn own_folder(path: &Path) -> Result<(), u32> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_LIST_DIRECTORY, READ_CONTROL, WRITE_DAC,
    };
    let fresh = match std::fs::create_dir(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
        Err(_) => return Err(10),
    };
    // The folder itself, never what a link or junction in its place leads to.
    let folder = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL.0 | WRITE_DAC.0 | FILE_LIST_DIRECTORY.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .map_err(|_| 11u32)?;
    let meta = folder.metadata().map_err(|_| 11u32)?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(12);
    }
    let me = current_user_sid().ok_or(13u32)?;
    let owner = open_owner(&folder).ok_or(13u32)?;
    if owner != me && owner != ADMINISTRATORS {
        return Err(14);
    }
    keep_private_open(&folder)?;
    // Closed before: our own mark, made only after closing. Without it (just made, or a
    // run stopped between making and closing) the folder must still be empty.
    let mark = path.join(OWN_FOLDER_MARK);
    let closed_before = !fresh
        && std::fs::OpenOptions::new()
            .access_mode(READ_CONTROL.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&mark)
            .ok()
            .and_then(|file| open_owner(&file))
            .is_some_and(|owner| owner == me || owner == ADMINISTRATORS);
    if !closed_before {
        if std::fs::read_dir(path).map_err(|_| 15u32)?.next().is_some() {
            return Err(16);
        }
        std::fs::write(&mark, b"").map_err(|_| 17u32)?;
    }
    Ok(())
}

/// The file [`own_folder`] leaves once the folder is closed.
pub const OWN_FOLDER_MARK: &str = ".private";

/// The SID of the owner of a file held open with `READ_CONTROL`.
fn open_owner(file: &std::fs::File) -> Option<String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Security::Authorization::GetSecurityInfo;
    use windows::Win32::Security::OWNER_SECURITY_INFORMATION;
    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the caller's open handle; Windows allocates the descriptor, which holds
    // `owner` and is freed after the SID is read.
    unsafe {
        let got = GetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        );
        let text = (got == ERROR_SUCCESS && !owner.is_invalid())
            .then(|| sid_text(owner))
            .flatten();
        if !descriptor.is_invalid() {
            LocalFree(Some(HLOCAL(descriptor.0)));
        }
        text
    }
}

/// A file by its path, or by a handle its caller keeps open.
enum Held {
    Named(HSTRING),
    Open(HANDLE),
}

fn keep_private_at(held: &Held) -> Result<(), u32> {
    let me = OwnedSid::parse(&current_user_sid().ok_or(1u32)?).ok_or(1u32)?;
    let everybody: Vec<OwnedSid> = EVERYBODY
        .iter()
        .map(|s| OwnedSid::parse(s).ok_or(1u32))
        .collect::<Result<_, _>>()?;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: Windows allocates the descriptor that `dacl` points into, freed below; the
    // new list lives in `buffer` through the calls; each ACE lies inside the ACL, and a
    // copy of it is changed only in its own buffer. A held handle stays open through
    // the calls (its caller borrows the file).
    unsafe {
        let got = match held {
            Held::Named(path) => GetNamedSecurityInfoW(
                path,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut dacl),
                None,
                &mut descriptor,
            ),
            Held::Open(handle) => GetSecurityInfo(
                *handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut dacl),
                None,
                Some(&mut descriptor),
            ),
        };
        if got != ERROR_SUCCESS {
            return Err(got.0);
        }
        let result = (|| {
            let old = if dacl.is_null() {
                0
            } else {
                u32::from((*dacl).AclSize)
            };
            let size = old + 64 + windows::Win32::Security::GetLengthSid(me.0);
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let new: *mut ACL = buffer.as_mut_ptr().cast();
            InitializeAcl(new, size, ACL_REVISION).map_err(|_| 2u32)?;
            windows::Win32::Security::AddAccessAllowedAce(new, ACL_REVISION, FILE_ALL, me.0)
                .map_err(|_| 3u32)?;
            let count = if dacl.is_null() {
                0
            } else {
                u32::from((*dacl).AceCount)
            };
            for index in 0..count {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace).is_err() || ace.is_null() {
                    return Err(4);
                }
                let header = &*(ace as *const ACE_HEADER);
                let kind = u32::from(header.AceType);
                if kind == ACCESS_ALLOWED_ACE_TYPE {
                    let allowed = &*(ace as *const ACCESS_ALLOWED_ACE);
                    let ace_sid = PSID(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast());
                    if everybody.iter().any(|g| EqualSid(ace_sid, g.0).is_ok()) {
                        continue;
                    }
                }
                // Kept as the file's own entry: the list no longer inherits.
                let len = usize::from(header.AceSize);
                let mut copy = vec![0u64; len.div_ceil(8)];
                std::ptr::copy_nonoverlapping(
                    ace.cast::<u8>(),
                    copy.as_mut_ptr().cast::<u8>(),
                    len,
                );
                let copied = &mut *copy.as_mut_ptr().cast::<ACE_HEADER>();
                copied.AceFlags &= !(INHERITED_ACE.0 as u8);
                AddAce(
                    new,
                    ACE_REVISION(u32::from((*new).AclRevision)),
                    u32::MAX,
                    copy.as_ptr().cast(),
                    u32::from(header.AceSize),
                )
                .map_err(|_| 5u32)?;
            }
            let what = DACL_SECURITY_INFORMATION
                | windows::Win32::Security::PROTECTED_DACL_SECURITY_INFORMATION;
            let set = match held {
                Held::Named(path) => {
                    SetNamedSecurityInfoW(path, SE_FILE_OBJECT, what, None, None, Some(new), None)
                }
                Held::Open(handle) => {
                    SetSecurityInfo(*handle, SE_FILE_OBJECT, what, None, None, Some(new), None)
                }
            };
            if set == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(set.0)
            }
        })();
        if !descriptor.is_invalid() {
            LocalFree(Some(HLOCAL(descriptor.0)));
        }
        result
    }
}

/// Whether `ace` is `sid`'s explicit `entry`, with its very rights and inheritance.
///
/// # Safety
/// `ace` points to a valid ACE, `sid` is a valid SID.
unsafe fn is_exact_entry(
    ace: *const core::ffi::c_void,
    sid: PSID,
    entry: Entry,
    folder: bool,
) -> bool {
    let kind = if entry.deny() {
        ACCESS_DENIED_ACE_TYPE
    } else {
        ACCESS_ALLOWED_ACE_TYPE
    };
    // SAFETY: as the function says; allowed and denied entries carry their SID after the
    // mask, in the same layout.
    unsafe {
        let header = &*(ace as *const ACE_HEADER);
        if u32::from(header.AceType) != kind {
            return false;
        }
        let shape = OBJECT_INHERIT_ACE.0 | CONTAINER_INHERIT_ACE.0 | INHERIT_ONLY_ACE.0;
        if u32::from(header.AceFlags) & (shape | INHERITED_ACE.0) != entry.inheritance(folder).1 {
            return false;
        }
        let allowed = &*(ace as *const ACCESS_ALLOWED_ACE);
        let ace_sid = PSID(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast());
        allowed.Mask == entry.mask() && EqualSid(ace_sid, sid).is_ok()
    }
}

/// The low integrity level, `S-1-16-4096`.
const LOW_LEVEL: &str = "S-1-16-4096";
/// The medium integrity level, `S-1-16-8192`: what a file has without a label.
const MEDIUM_LEVEL: &str = "S-1-16-8192";

/// Gives the file `path` its own medium label, which the low label [`label_low`] passes
/// down does not replace: a file with other names (the store's, another installation's)
/// stays shut to every low process of the player's, not only the game.
pub fn label_medium(path: &Path) -> Result<(), u32> {
    let medium = OwnedSid::parse(MEDIUM_LEVEL).ok_or(1u32)?;
    let file = open_itself(path, WRITE_OWNER_RIGHT | READ_CONTROL_RIGHT)?;
    // SAFETY: our own list is a buffer that outlives the calls.
    unsafe {
        let mut buffer = vec![0u64; 16];
        let list = buffer.as_mut_ptr().cast::<ACL>();
        InitializeAcl(list, (buffer.len() * 8) as u32, ACL_REVISION).map_err(|_| 2u32)?;
        AddMandatoryAce(
            list,
            ACL_REVISION,
            ACE_FLAGS(0),
            SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
            medium.0,
        )
        .map_err(|_| 3u32)?;
        label_open(&file, list)
    }
}

const READ_CONTROL_RIGHT: u32 = 0x0002_0000;
const WRITE_DAC_RIGHT: u32 = 0x0004_0000;
const WRITE_OWNER_RIGHT: u32 = 0x0008_0000;

/// Our own numbers for a walk's errors: a folder could not be listed; a file is not in the
/// place, or nothing says where it is.
const LISTING: u32 = 8;
const OUTSIDE: u32 = 13;

/// Opens the folder `path`, a place the launcher names, with `rights`.
fn open_place(path: &Path, rights: u32) -> Result<std::fs::File, u32> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};
    std::fs::OpenOptions::new()
        .access_mode(rights | FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .map_err(|e| e.raw_os_error().map_or(1, |code| code as u32))
}

/// Opens the file or folder `path` itself with `rights`: never what a link points to. A
/// cloud file (OneDrive) and a compressed one are no links ([`is_link`]).
fn open_itself(path: &Path, rights: u32) -> Result<std::fs::File, u32> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    let code = |e: std::io::Error| e.raw_os_error().map_or(1, |code| code as u32);
    let file = std::fs::OpenOptions::new()
        .access_mode(rights | FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
        .map_err(code)?;
    if is_link(&file).map_err(code)? {
        Err(12)
    } else {
        Ok(file)
    }
}

/// Whether the open `file` is a folder.
fn is_folder(file: &std::fs::File) -> Result<bool, u32> {
    let about = file.metadata();
    about
        .map(|about| about.is_dir())
        .map_err(|e| e.raw_os_error().map_or(1, |code| code as u32))
}

/// Writes `label` as the whole label of `file`, open with `WRITE_OWNER`, that one alone:
/// nothing below a folder is visited.
///
/// # Safety
/// `label` is a valid ACL that outlives the call.
unsafe fn label_open(file: &std::fs::File, label: *const ACL) -> Result<(), u32> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Security::{
        SE_SACL_AUTO_INHERIT_REQ, SE_SACL_AUTO_INHERITED, SetKernelObjectSecurity,
        SetSecurityDescriptorSacl,
    };
    let marks = SE_SACL_AUTO_INHERIT_REQ | SE_SACL_AUTO_INHERITED;
    let mut fresh = SECURITY_DESCRIPTOR::default();
    let descriptor = PSECURITY_DESCRIPTOR(std::ptr::from_mut(&mut fresh).cast());
    // SAFETY: as the function says; `fresh` lives through the calls.
    unsafe {
        InitializeSecurityDescriptor(descriptor, 1).map_err(|_| 2u32)?;
        SetSecurityDescriptorSacl(descriptor, true, Some(label), false).map_err(|_| 3u32)?;
        SetSecurityDescriptorControl(descriptor, marks, marks).map_err(|_| 4u32)?;
        SetKernelObjectSecurity(
            HANDLE(file.as_raw_handle()),
            LABEL_SECURITY_INFORMATION,
            descriptor,
        )
        .map_err(|e| (e.code().0 as u32) & 0xFFFF)
    }
}

/// Lets a game at low integrity write in `folder` and what is made there later: its
/// label becomes low, inherited. Reading anywhere is not touched. When the label is
/// there already it is set again, so that files moved in from elsewhere get it too.
///
/// The folder itself has to take the label, and so do the ordinary files and folders in
/// it ([`Walker::ordinary`]). What the player closed (a file whose own entries keep the
/// player from changing it) is counted and left as it is: the game cannot change it, which
/// gives it less, never more. An error names what did not take it, with Windows' number.
pub fn label_low(folder: &Path) -> Result<Unlabelled, (&'static str, u32)> {
    let had = label_place_low(folder).map_err(|code| ("a low label", code))?;
    // All of it the first time.
    let most = if had { WALK_MAX } else { usize::MAX };
    pass_on(folder, Walk::Label, most, false)
        .map_err(|code| ("a low label in the game's folders", code))
}

/// Gives the place itself the low label; whether it had it.
fn label_place_low(folder: &Path) -> Result<bool, u32> {
    let low = OwnedSid::parse(LOW_LEVEL).ok_or(1u32)?;
    let path = HSTRING::from(folder.as_os_str());
    // SAFETY: our own list is a buffer that outlives the calls.
    unsafe {
        let mut buffer = vec![0u64; 16];
        let list = buffer.as_mut_ptr().cast::<ACL>();
        InitializeAcl(list, (buffer.len() * 8) as u32, ACL_REVISION).map_err(|_| 2u32)?;
        AddMandatoryAce(
            list,
            ACL_REVISION,
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE,
            SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
            low.0,
        )
        .map_err(|_| 3u32)?;
        let low_bytes = sid_bytes(low.0);
        let has = read_list(&path, Walk::Label)?.is_some_and(|read| {
            read.entries.iter().any(|ace| {
                ace.flags == (OI | CI)
                    && ace.mask == SYSTEM_MANDATORY_LABEL_NO_WRITE_UP
                    && ace.sid == low_bytes
            })
        });
        if !has {
            label_open(
                &open_itself(folder, WRITE_OWNER_RIGHT | READ_CONTROL_RIGHT)?,
                list,
            )?;
        }
        Ok(has)
    }
}

/// What [`label_low`] left without the low label.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unlabelled {
    /// Files and folders that did not take it.
    pub count: usize,
    /// Windows' number for the first of them; 0 when there is none.
    pub code: u32,
}

/// A token or another handle of ours, closed when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: a handle this module opened, closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn logon(name: &str, password: &str) -> Option<Owned> {
    use windows::Win32::Security::{
        LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, LogonUserW,
    };
    if !valid_name(name) || !valid_password(password) {
        return None;
    }
    let mut secret = wide(password);
    let mut token = HANDLE::default();
    // SAFETY: plain strings that live through the call; Owned closes the token.
    let signed = unsafe {
        LogonUserW(
            &HSTRING::from(name),
            w!("."),
            PCWSTR(secret.as_ptr()),
            LOGON32_LOGON_INTERACTIVE,
            LOGON32_PROVIDER_DEFAULT,
            &mut token,
        )
    };
    secret.fill(0);
    match signed {
        Ok(()) => Some(Owned(token)),
        Err(e) => {
            // Fixed words and Windows' number only.
            eprintln!("sandbox: sign-in refused, code {:#x}", e.code().0);
            None
        }
    }
}

/// Whether Windows takes `password` for the account `name` now: a password changed
/// elsewhere, or a disabled account, makes the launcher ask for the accounts again.
pub fn signs_in(name: &str, password: &str) -> bool {
    logon(name, password).is_some()
}

/// What the account may do in a folder, as Windows decides it for the account's own
/// sign-in (its groups, such as Authenticated Users, included).
pub const LIST: u32 = 0x0001;
/// Make a file in a folder, or write a file.
pub const ADD_FILE: u32 = 0x0002;

/// Asks Windows, for the account `name` signed in, whether each `(path, rights)` is
/// granted in full. `None` when it cannot ask.
pub fn rights(name: &str, password: &str, asks: &[(&Path, u32)]) -> Option<Vec<bool>> {
    use windows::Win32::Security::{
        AccessCheck, DuplicateToken, GENERIC_MAPPING, GROUP_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PRIVILEGE_SET, SecurityIdentification,
    };
    let token = logon(name, password)?;
    let mut copy = HANDLE::default();
    // SAFETY: the token Windows gave; Owned closes the copy.
    unsafe { DuplicateToken(token.0, SecurityIdentification, &mut copy) }.ok()?;
    let copy = Owned(copy);
    let mapping = GENERIC_MAPPING {
        GenericRead: 0x0012_0089,
        GenericWrite: 0x0012_0116,
        GenericExecute: 0x0012_00A0,
        GenericAll: FILE_ALL,
    };
    let mut out = Vec::with_capacity(asks.len());
    for (path, wanted) in asks {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: Windows allocates the descriptor, freed below; the buffers outlive
        // the calls.
        unsafe {
            let got = GetNamedSecurityInfoW(
                &HSTRING::from(path.as_os_str()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                &mut descriptor,
            );
            if got != ERROR_SUCCESS {
                return None;
            }
            let mut privileges = [0u64; 8];
            let mut length = std::mem::size_of_val(&privileges) as u32;
            let mut granted = 0u32;
            let mut status = windows::core::BOOL::default();
            let asked = AccessCheck(
                descriptor,
                copy.0,
                *wanted,
                &mapping,
                Some(privileges.as_mut_ptr().cast::<PRIVILEGE_SET>()),
                &mut length,
                &mut granted,
                &mut status,
            );
            LocalFree(Some(HLOCAL(descriptor.0)));
            asked.ok()?;
            out.push(status.as_bool());
        }
    }
    Some(out)
}

/// Whether Windows' firewall is on for every network the computer is on now: "No
/// network" holds only then.
pub fn firewall_on() -> bool {
    with_com(|| {
        // SAFETY: a COM object of the system's, used on this thread only.
        unsafe {
            let policy: INetFwPolicy2 =
                CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER).ok()?;
            let current = policy.CurrentProfileTypes().ok()?;
            let profiles = [
                NET_FW_PROFILE2_DOMAIN,
                NET_FW_PROFILE2_PRIVATE,
                NET_FW_PROFILE2_PUBLIC,
            ];
            let mut any = false;
            for profile in profiles {
                if current & profile.0 == 0 {
                    continue;
                }
                any = true;
                if !policy.get_FirewallEnabled(profile).ok()?.as_bool() {
                    return Some(false);
                }
            }
            Some(any)
        }
    })
    .unwrap_or(false)
}

fn with_com<T>(work: impl FnOnce() -> Option<T>) -> Option<T> {
    // SAFETY: balanced with CoUninitialize when it succeeded.
    let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let out = work();
    if ready {
        // SAFETY: the CoInitializeEx above succeeded on this thread.
        unsafe { CoUninitialize() };
    }
    out
}

/// Why the administrator's run did not happen or failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevation {
    /// Nobody said yes.
    Declined,
    Failed,
    /// It ran and ended with this code (see [`make_account`]).
    Exited(u32),
}

/// Runs `program` with `arguments` as an administrator: Windows asks the person at the
/// computer. Waits up to `wait` for its exit code 0.
pub fn run_as_admin(
    program: &Path,
    arguments: &str,
    wait: std::time::Duration,
) -> Result<(), Elevation> {
    let file = HSTRING::from(program.as_os_str());
    let params = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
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
        let waited =
            WaitForSingleObject(process, u32::try_from(wait.as_millis()).unwrap_or(INFINITE));
        let mut code = 1u32;
        let got = GetExitCodeProcess(process, &mut code).is_ok();
        let _ = CloseHandle(process);
        if waited != WAIT_OBJECT_0 || !got {
            Err(Elevation::Failed)
        } else if code == 0 {
            Ok(())
        } else {
            Err(Elevation::Exited(code))
        }
    }
}

/// The administrator's run: makes the account `name` with `password`, or sets the
/// password of one already there, hides it from the sign-in screen and, for the account
/// without network, adds its firewall rules. Exit codes: 0 done, 1 bad input, 2 the
/// account, 3 hiding it, 40 and up the firewall's step.
pub fn make_account(name: &str, password: &str) -> u8 {
    if !valid_name(name) || !valid_password(password) {
        return 1;
    }
    let mut wide_name = wide(name);
    let mut wide_password = wide(password);
    let mut comment = wide("Plays the launcher's games apart from your files");
    let info = USER_INFO_1 {
        usri1_name: PWSTR(wide_name.as_mut_ptr()),
        usri1_password: PWSTR(wide_password.as_mut_ptr()),
        usri1_priv: USER_PRIV_USER,
        usri1_comment: PWSTR(comment.as_mut_ptr()),
        usri1_flags: UF_SCRIPT | UF_DONT_EXPIRE_PASSWD | UF_PASSWD_CANT_CHANGE,
        ..Default::default()
    };
    // SAFETY: the structure and its strings live through the calls.
    let added = unsafe { NetUserAdd(PCWSTR::null(), 1, std::ptr::from_ref(&info).cast(), None) };
    let made = if added == NERR_Success {
        true
    } else if added == NERR_UserExists {
        let renew = USER_INFO_1003 {
            usri1003_password: PWSTR(wide_password.as_mut_ptr()),
        };
        // SAFETY: as above.
        let set = unsafe {
            NetUserSetInfo(
                PCWSTR::null(),
                &HSTRING::from(name),
                1003,
                std::ptr::from_ref(&renew).cast(),
                None,
            )
        };
        set == NERR_Success
    } else {
        false
    };
    wide_password.fill(0);
    if !made {
        return 2;
    }
    if !hide(name, true) {
        return 3;
    }
    if name.starts_with(NO_NETWORK_PREFIX)
        && let Err(step) = firewall_rules(name)
    {
        return step;
    }
    0
}

/// The administrator's run: removes the account, its profile folder, its firewall
/// rules and its line in the sign-in screen's list. 0 when nothing of it stays.
pub fn remove_account(name: &str) -> u8 {
    if !valid_name(name) {
        return 1;
    }
    let mut code = 0;
    if let Some(sid) = sid_of(name) {
        // SAFETY: plain strings; a profile never loaded is no error here.
        let _ =
            unsafe { DeleteProfileW(&HSTRING::from(sid.as_str()), PCWSTR::null(), PCWSTR::null()) };
    }
    // SAFETY: a plain string.
    let deleted = unsafe { NetUserDel(PCWSTR::null(), &HSTRING::from(name)) };
    if deleted != NERR_Success && deleted != NERR_UserNotFound {
        code = 2;
    }
    if !hide(name, false) {
        code = 3;
    }
    if name.starts_with(NO_NETWORK_PREFIX) && !remove_firewall_rules(name) {
        code = 4;
    }
    code
}

/// Adds (or with `hidden` false removes) the account in the sign-in screen's list of
/// accounts it does not show.
fn hide(name: &str, hidden: bool) -> bool {
    let mut key = HKEY::default();
    // SAFETY: the key is ours and closed below; the value is a DWORD 0.
    unsafe {
        if RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            HIDDEN_LIST,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let value = HSTRING::from(name);
        let done = if hidden {
            RegSetValueExW(key, &value, None, REG_DWORD, Some(&0u32.to_le_bytes())) == ERROR_SUCCESS
        } else {
            let gone = RegDeleteValueW(key, &value);
            gone == ERROR_SUCCESS || gone.0 == 2
        };
        let _ = RegCloseKey(key);
        done
    }
}

/// Two rules that block everything to and from the network for this account, on every
/// network; loopback stays open, so the game's own LAN world still works on the computer.
/// The no-network account's two block rules. `Err` names the step that failed, as the
/// administrator's run's exit code (40 and up).
fn firewall_rules(name: &str) -> Result<(), u8> {
    let Some(sid) = sid_of(name) else {
        return Err(40);
    };
    let users = BSTR::from(format!("O:LSD:(A;;CC;;;{sid})"));
    let names = rule_names(name);
    let directions: [NET_FW_RULE_DIRECTION; 2] = [NET_FW_RULE_DIR_OUT, NET_FW_RULE_DIR_IN];
    let work = || -> Result<(), u8> {
        // SAFETY: COM objects of the system's, used on this thread only.
        unsafe {
            let policy: INetFwPolicy2 =
                CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER).map_err(|_| 41)?;
            let rules = policy.Rules().map_err(|_| 42)?;
            for (rule_name, direction) in names.iter().zip(directions) {
                let rule_name = BSTR::from(rule_name.as_str());
                let _ = rules.Remove(&rule_name);
                let rule: INetFwRule =
                    CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER).map_err(|_| 43)?;
                rule.SetName(&rule_name).map_err(|_| 44)?;
                rule.SetDirection(direction).map_err(|_| 45)?;
                rule.SetAction(NET_FW_ACTION_BLOCK).map_err(|_| 46)?;
                rule.SetProfiles(NET_FW_PROFILE2_ALL.0).map_err(|_| 47)?;
                rule.cast::<INetFwRule3>()
                    .map_err(|_| 48)?
                    .SetLocalUserAuthorizedList(&users)
                    .map_err(|_| 49)?;
                rule.SetEnabled(true.into()).map_err(|_| 50)?;
                rules.Add(&rule).map_err(|_| 51)?;
            }
            Ok(())
        }
    };
    with_com(|| Some(work())).unwrap_or(Err(52))
}

fn remove_firewall_rules(name: &str) -> bool {
    with_com(|| {
        // SAFETY: COM objects of the system's, used on this thread only.
        unsafe {
            let policy: INetFwPolicy2 =
                CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER).ok()?;
            let rules = policy.Rules().ok()?;
            for rule_name in rule_names(name) {
                let rule_name = BSTR::from(rule_name.as_str());
                if rules.Item(&rule_name).is_ok() {
                    rules.Remove(&rule_name).ok()?;
                }
            }
            Some(())
        }
    })
    .is_some()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `block` (an environment block, `name=value` ends with 0, the block with one more)
/// with `name` set to `value`, any earlier `name` left out.
fn with_variable(block: &[u16], name: &str, value: &[u16]) -> Vec<u16> {
    let key: Vec<u16> = format!("{}=", name.to_ascii_uppercase())
        .encode_utf16()
        .collect();
    let mut out = Vec::with_capacity(block.len() + key.len() + value.len() + 2);
    for entry in block.split(|c| *c == 0).filter(|e| !e.is_empty()) {
        let upper: Vec<u16> = entry
            .iter()
            .take(key.len())
            .map(|c| u8::try_from(*c).map_or(*c, |b| u16::from(b.to_ascii_uppercase())))
            .collect();
        if upper == key {
            continue;
        }
        out.extend_from_slice(entry);
        out.push(0);
    }
    out.extend(name.encode_utf16());
    out.push(b'=' as u16);
    out.extend_from_slice(value);
    out.push(0);
    out.push(0);
    out
}

/// The game's environment: this process's, without the player's own folders and name
/// and without `drop` (the variable that carried the password). [`GAMES_OWN`] name `home`.
pub fn environment_block(drop: &str, home: Option<&Path>) -> Vec<u16> {
    let mut block = Vec::new();
    for (name, value) in std::env::vars_os() {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if upper == drop.to_ascii_uppercase() || PLAYERS_OWN.contains(&upper.as_str()) {
            continue;
        }
        block.extend(name.encode_wide());
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    if let Some(home) = home {
        for name in GAMES_OWN {
            block.extend(name.encode_utf16());
            block.push(b'=' as u16);
            block.extend(home.as_os_str().encode_wide());
            block.push(0);
        }
    }
    block.push(0);
    block
}

/// The start: signs in as `name` and starts `program` with `args` in `dir`, with this
/// process's standard input and output, the environment of [`environment_block`], in
/// a job that ends it and everything it starts when this process ends. Gives the player
/// `player_sid` the right to see and end the game's process (the launcher's stop and
/// its "is it still running"). Returns the game's exit code, or the Windows error of
/// its start plus 0x2000_0000.
pub fn start(
    name: &str,
    password: &str,
    program: &Path,
    args: &[OsString],
    dir: &Path,
    environment: &[u16],
    player_sid: Option<&str>,
) -> u32 {
    const FAILED: u32 = 0x2000_0000;
    if !valid_name(name) {
        return FAILED | 87;
    }
    let (Some(player), Ok(own)) = (player_sid, std::env::current_exe()) else {
        return FAILED | 2;
    };
    // This program again, as the account: it lowers its own token and starts the game,
    // whose own command line goes in the environment (see `LINE_VARIABLE`).
    let mut line = Vec::new();
    for part in [
        own.as_os_str(),
        std::ffi::OsStr::new(LOW_ARG),
        std::ffi::OsStr::new(player),
        std::ffi::OsStr::new("--"),
    ] {
        if !line.is_empty() {
            line.push(b' ' as u16);
        }
        crate::winargs::quote(&part.encode_wide().collect::<Vec<_>>(), &mut line);
    }
    line.push(0);
    let mut game = Vec::new();
    crate::winargs::quote(
        &program.as_os_str().encode_wide().collect::<Vec<_>>(),
        &mut game,
    );
    for arg in args {
        game.push(b' ' as u16);
        crate::winargs::quote(&arg.encode_wide().collect::<Vec<_>>(), &mut game);
    }
    // Windows' own limit of a command line, and of a variable.
    if game.len() >= 32_767 || game.contains(&0) {
        return FAILED | 206;
    }
    let environment = with_variable(environment, LINE_VARIABLE, &game);
    let user = HSTRING::from(name);
    let mut secret = wide(password);
    let directory = HSTRING::from(dir.as_os_str());
    // SAFETY: the strings, the environment block and the structures live through the
    // calls; the handles Windows gives are closed below or kept to the end of the
    // process (the job, which ends the game with it).
    unsafe {
        let startup = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: GetStdHandle(STD_INPUT_HANDLE).unwrap_or_default(),
            hStdOutput: GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default(),
            hStdError: GetStdHandle(STD_ERROR_HANDLE).unwrap_or_default(),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        let started = CreateProcessWithLogonW(
            &user,
            w!("."),
            PCWSTR(secret.as_ptr()),
            LOGON_WITH_PROFILE,
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            CREATE_SUSPENDED
                | CREATE_UNICODE_ENVIRONMENT
                | CREATE_NO_WINDOW
                | PROCESS_CREATION_FLAGS(GetPriorityClass(GetCurrentProcess())),
            Some(environment.as_ptr().cast()),
            &directory,
            &startup,
            &mut process,
        );
        secret.fill(0);
        if let Err(e) = started {
            return FAILED | (e.code().0 as u32 & 0xFFFF);
        }
        let Ok(job) = CreateJobObjectW(None, PCWSTR::null()) else {
            let _ = windows::Win32::System::Threading::TerminateProcess(process.hProcess, 1);
            return FAILED | 1;
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_GLOBALATOMS,
        };
        let in_job = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
        .and_then(|()| {
            SetInformationJobObject(
                job,
                JobObjectBasicUIRestrictions,
                std::ptr::from_ref(&ui).cast(),
                std::mem::size_of_val(&ui) as u32,
            )
        })
        .and_then(|()| AssignProcessToJobObject(job, process.hProcess));
        if in_job.is_err() {
            let _ = windows::Win32::System::Threading::TerminateProcess(process.hProcess, 1);
            let _ = CloseHandle(process.hThread);
            let _ = CloseHandle(process.hProcess);
            let _ = CloseHandle(job);
            return FAILED | 2;
        }
        let _ = let_player_see(process.hProcess, player);
        ResumeThread(process.hThread);
        let _ = CloseHandle(process.hThread);
        let _ = WaitForSingleObject(process.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(process.hProcess, &mut code);
        let _ = CloseHandle(process.hProcess);
        // The job stays open to this process's end: what the game started ends with it.
        let _: HANDLE = job;
        code
    }
}

/// The starter's own run, from its whole command line: `None` unless the first
/// argument is [`START_ARG`]. The password comes in [`SECRET_VARIABLE`]; the game starts
/// in this process's folder. Its exit code, or 2 for a bad command line.
pub fn start_main(argv: &[OsString]) -> Option<i32> {
    if argv.get(1).is_none_or(|a| a != START_ARG) {
        return None;
    }
    let (Some(name), Some(separator), Some(program)) = (
        argv.get(2).and_then(|n| n.to_str()),
        argv.get(3),
        argv.get(4),
    ) else {
        return Some(2);
    };
    let Some(password) = std::env::var(SECRET_VARIABLE)
        .ok()
        .filter(|p| valid_password(p))
    else {
        return Some(2);
    };
    if separator != "--" || !valid_name(name) {
        return Some(2);
    }
    // Kept open while the game runs: the next start leaves its grants alone until then.
    let _hold = std::env::var_os(HOLD_VARIABLE)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .and_then(|p| std::fs::File::open(p).ok());
    let home = std::env::var_os(HOME_VARIABLE)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute());
    // SAFETY: the starter is one thread here, before the game starts.
    unsafe {
        std::env::remove_var(HOLD_VARIABLE);
        std::env::remove_var(HOME_VARIABLE);
    }
    let dir = std::env::current_dir().unwrap_or_default();
    let environment = environment_block(SECRET_VARIABLE, home.as_deref());
    let player = current_user_sid();
    let code = start(
        name,
        &password,
        Path::new(program),
        &argv[5..],
        &dir,
        &environment,
        player.as_deref(),
    );
    Some(code as i32)
}

/// The administrator's run, from its whole command line: `<program>
/// --game-sandbox-accounts make <file>` (the two names and passwords, read and deleted)
/// or `remove <name>…`. `None` unless the first argument is [`ACCOUNTS_ARG`].
pub fn accounts_main(argv: &[OsString]) -> Option<i32> {
    if argv.get(1).is_none_or(|a| a != ACCOUNTS_ARG) {
        return None;
    }
    let rest: Vec<&str> = argv[2..].iter().filter_map(|a| a.to_str()).collect();
    if rest.len() != argv.len() - 2 {
        return Some(1);
    }
    Some(match rest.as_slice() {
        ["make", file] => {
            // Only the launcher's own file, a plain one, opened as itself (not what a
            // link names) and deleted through that handle; and only the accounts of the
            // player who wrote it.
            let Some((text, owner)) = Path::new(file)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| valid_passwords_file_name(n))
                .and_then(|_| read_passwords_file(Path::new(file)))
            else {
                return Some(1);
            };
            // The player's pair, or the servers' account alone.
            let accounts = parse_passwords(&text)
                .map(|pair| pair.to_vec())
                .or_else(|| parse_server_password(&text).map(|one| vec![one]))
                .filter(|accounts| accounts_are_owners(accounts, &owner));
            match accounts {
                Some(accounts) => accounts
                    .iter()
                    .map(|(n, p)| i32::from(make_account(n, p)))
                    .max()
                    .unwrap_or(1),
                None => 1,
            }
        }
        ["remove", names @ ..] if !names.is_empty() && names.len() <= 3 => names
            .iter()
            .map(|n| i32::from(remove_account(n)))
            .max()
            .unwrap_or(0),
        _ => 1,
    })
}

/// Writes the administrator's file at `path`, a new one, owned by the account this
/// process runs as. A process with an administrator's full token (the launcher run as
/// administrator, or with UAC off) makes files owned by Administrators, which the
/// administrator's run refuses as no player's: the owner is set to the player here.
pub fn write_passwords_file(path: &Path, text: &str) -> bool {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Security::Authorization::SetSecurityInfo;
    use windows::Win32::Security::OWNER_SECURITY_INFORMATION;
    use windows::Win32::Storage::FileSystem::{FILE_GENERIC_WRITE, READ_CONTROL, WRITE_OWNER};
    let Some(owner) = current_user_sid().and_then(|sid| OwnedSid::parse(&sid)) else {
        return false;
    };
    let Ok(mut file) = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .access_mode(FILE_GENERIC_WRITE.0 | WRITE_OWNER.0 | READ_CONTROL.0)
        .open(path)
    else {
        return false;
    };
    // SAFETY: the file's own open handle and a SID that live through the call.
    let owned = unsafe {
        SetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(owner.0),
            None,
            None,
            None,
        )
    } == ERROR_SUCCESS;
    owned && file.write_all(text.as_bytes()).is_ok() && file.flush().is_ok()
}

/// The administrator's file: its text and the SID of its owner (the player whose
/// launcher wrote it). Opened as itself, never through a link, and deleted when the
/// handle closes; `None` unless it is a plain file with one name, at most
/// [`MAX_PASSWORDS_FILE`] bytes, owned by a user.
fn read_passwords_file(path: &Path) -> Option<(String, String)> {
    use std::io::Read;
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::FromRawHandle;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
        FILE_SHARE_DELETE, FILE_SHARE_READ, GetFileInformationByHandle, OPEN_EXISTING,
        READ_CONTROL,
    };
    let wide = HSTRING::from(path.as_os_str());
    // SAFETY: `wide` lives across the call; the handle becomes the File below, which
    // closes it (and so deletes the file) once.
    let handle = unsafe {
        CreateFileW(
            &wide,
            FILE_GENERIC_READ.0 | DELETE.0 | READ_CONTROL.0,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_DELETE_ON_CLOSE,
            None,
        )
    }
    .ok()?;
    // SAFETY: a handle just opened and owned by nothing else.
    let mut opened = unsafe { std::fs::File::from_raw_handle(handle.0) };
    let meta = opened.metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        || meta.len() > MAX_PASSWORDS_FILE
    {
        return None;
    }
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the open handle; `info` outlives the call.
    unsafe { GetFileInformationByHandle(handle, &mut info) }.ok()?;
    if info.nNumberOfLinks != 1 {
        return None;
    }
    let owner = open_owner(&opened).filter(|sid| valid_user_sid(sid))?;
    let mut text = String::new();
    (&mut opened)
        .take(MAX_PASSWORDS_FILE + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= MAX_PASSWORDS_FILE).then_some((text, owner))
}

/// The second stage, as the account: `<program> --game-sandbox-low <player SID> --
/// <game…>`. Starts the game with a copy of this process's token at low integrity, so
/// Windows keeps it from sending keys to the player's windows and from writing where
/// it has no low label; gives the player the right to see and end it; ends with its
/// exit code. `None` unless the first argument is [`LOW_ARG`].
pub fn low_main(argv: &[OsString]) -> Option<i32> {
    use windows::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows::Win32::Security::{
        DuplicateTokenEx, SID_AND_ATTRIBUTES, SecurityImpersonation, SetTokenInformation,
        TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL,
        TOKEN_QUERY, TokenIntegrityLevel, TokenPrimary,
    };
    use windows::Win32::System::Threading::{CreateProcessAsUserW, OpenProcessToken};
    const FAILED: i32 = 0x2000_0000;
    if argv.get(1).is_none_or(|a| a != LOW_ARG) {
        return None;
    }
    let (Some(player), Some(separator), None) = (
        argv.get(2).and_then(|n| n.to_str()),
        argv.get(3),
        argv.get(4),
    ) else {
        return Some(2);
    };
    if separator != "--" || !valid_user_sid(player) {
        return Some(2);
    }
    // The game's command line, which its process must not inherit as a variable.
    let Some(game) = std::env::var_os(LINE_VARIABLE).filter(|l| !l.is_empty()) else {
        return Some(2);
    };
    // SAFETY: this stage has one thread so far.
    unsafe {
        std::env::remove_var(LINE_VARIABLE);
        std::env::set_var(LOW_GAME_VARIABLE, "1");
    }
    let mut line: Vec<u16> = game.encode_wide().collect();
    line.push(0);
    let dir = HSTRING::from(std::env::current_dir().unwrap_or_default().as_os_str());
    let low = OwnedSid::parse(LOW_LEVEL)?;
    // SAFETY: our own token and its copy, closed by Owned; the label points into `low`,
    // which outlives the call; the handles of the started game are closed below.
    unsafe {
        let mut own = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ASSIGN_PRIMARY,
            &mut own,
        )
        .is_err()
        {
            return Some(FAILED | 3);
        }
        let own = Owned(own);
        let mut copy = HANDLE::default();
        if DuplicateTokenEx(
            own.0,
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ASSIGN_PRIMARY,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut copy,
        )
        .is_err()
        {
            return Some(FAILED | 4);
        }
        let copy = Owned(copy);
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: low.0,
                Attributes: SE_GROUP_INTEGRITY as u32,
            },
        };
        // The label alone: its SID is behind a pointer, so nothing past it is read.
        let size = std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32;
        if SetTokenInformation(
            copy.0,
            TokenIntegrityLevel,
            std::ptr::from_ref(&label).cast(),
            size,
        )
        .is_err()
        {
            return Some(FAILED | 5);
        }
        let handles = [
            GetStdHandle(STD_INPUT_HANDLE).unwrap_or_default(),
            GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default(),
            GetStdHandle(STD_ERROR_HANDLE).unwrap_or_default(),
        ];
        for handle in handles {
            if !handle.is_invalid() && !handle.0.is_null() {
                let _ = SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT);
            }
        }
        let startup = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: handles[0],
            hStdOutput: handles[1],
            hStdError: handles[2],
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        if CreateProcessAsUserW(
            Some(copy.0),
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | PROCESS_CREATION_FLAGS(GetPriorityClass(GetCurrentProcess())),
            None,
            &dir,
            &startup,
            &mut process,
        )
        .is_err()
        {
            return Some(FAILED | 6);
        }
        let _ = let_player_see(process.hProcess, player);
        let _ = let_player_read_token(process.hProcess, player);
        ResumeThread(process.hThread);
        let _ = CloseHandle(process.hThread);
        let _ = WaitForSingleObject(process.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(process.hProcess, &mut code);
        let _ = CloseHandle(process.hProcess);
        Some(code as i32)
    }
}

/// A user's SID as text: `S-1-5-21-…` or `S-1-12-1-…`, digits and dashes, short.
fn valid_user_sid(text: &str) -> bool {
    text.len() <= 64
        && (text.starts_with("S-1-5-21-") || text.starts_with("S-1-12-1-"))
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'-' || b == b'S')
}

/// Adds the player to the game process's own list: query, wait and end, nothing more.
///
/// # Safety
/// `process` is a handle with WRITE_DAC and READ_CONTROL.
unsafe fn let_player_see(process: HANDLE, sid: &str) -> Result<(), u32> {
    const QUERY_LIMITED: u32 = 0x1000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const TERMINATE: u32 = 0x0001;
    // SAFETY: as the function says.
    unsafe { allow(process, sid, QUERY_LIMITED | SYNCHRONIZE | TERMINATE) }
}

/// Lets the player read which account the game process runs as (TOKEN_QUERY on its
/// token, nothing more): the launcher tells the player's own game at a loopback port
/// from another user's program by it ([`process_user_sid`]).
///
/// # Safety
/// `process` is a handle of a process this account started, with
/// PROCESS_QUERY_INFORMATION.
unsafe fn let_player_read_token(process: HANDLE, sid: &str) -> Result<(), u32> {
    use windows::Win32::Security::{TOKEN_ACCESS_MASK, TOKEN_QUERY};
    use windows::Win32::System::Threading::OpenProcessToken;
    const READ_CONTROL: u32 = 0x0002_0000;
    const WRITE_DAC: u32 = 0x0004_0000;
    let mut token = HANDLE::default();
    // SAFETY: as the function says; the token's handle is closed by Owned.
    unsafe {
        OpenProcessToken(
            process,
            TOKEN_ACCESS_MASK(READ_CONTROL | WRITE_DAC),
            &mut token,
        )
        .map_err(|e| e.code().0 as u32 & 0xFFFF)?;
        let token = Owned(token);
        allow(token.0, sid, TOKEN_QUERY.0)
    }
}

/// The account a process runs as, as a SID, when this account may read the process's
/// token: its own processes, and the games [`low_main`] started for this player.
/// `None` for any other, or when the process is gone.
pub fn process_user_sid(pid: u32) -> Option<String> {
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: both handles are closed by Owned.
    unsafe {
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut token = HANDLE::default();
        OpenProcessToken(process.0, TOKEN_QUERY, &mut token).ok()?;
        let token = Owned(token);
        token_user(token.0)
    }
}

/// Adds an entry for `sid` with `mask` to a kernel object's own list.
///
/// # Safety
/// `object` is a handle with WRITE_DAC and READ_CONTROL.
unsafe fn allow(object: HANDLE, sid: &str, mask: u32) -> Result<(), u32> {
    use windows::Win32::Security::Authorization::{
        GetSecurityInfo, SE_KERNEL_OBJECT, SetSecurityInfo,
    };
    let sid = OwnedSid::parse(sid).ok_or(1u32)?;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: as the function says; Windows allocates the descriptor and the new list,
    // both freed with LocalFree.
    unsafe {
        let got = GetSecurityInfo(
            object,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            Some(&mut descriptor),
        );
        if got != ERROR_SUCCESS {
            return Err(got.0);
        }
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: mask,
            grfAccessMode: GRANT_ACCESS,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_USER,
                ptstrName: PWSTR(sid.0.0.cast()),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut new_dacl: *mut ACL = std::ptr::null_mut();
        let made = SetEntriesInAclW(Some(&[entry]), Some(dacl), &mut new_dacl);
        let result = if made == ERROR_SUCCESS {
            let set = SetSecurityInfo(
                object,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(new_dacl),
                None,
            );
            LocalFree(Some(HLOCAL(new_dacl.cast())));
            if set == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(set.0)
            }
        } else {
            Err(made.0)
        };
        LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

/// The path an open file has now, as Windows resolves it (`\\?\C:\...`), links and
/// junctions on the way followed: so the launcher can tell whether a file it opened by
/// name is the one it checked, whatever a game swapped in on the way since.
pub fn final_path(file: &std::fs::File) -> Option<std::path::PathBuf> {
    path_as(file, windows::Win32::Storage::FileSystem::VOLUME_NAME_DOS)
}

/// Where the open `file` is, on the device that holds it: also on a disk that Windows'
/// list of drives does not know (some encrypted and memory disks).
fn volume_path(file: &std::fs::File) -> Option<std::path::PathBuf> {
    path_as(file, windows::Win32::Storage::FileSystem::VOLUME_NAME_NT)
}

fn path_as(
    file: &std::fs::File,
    volume: windows::Win32::Storage::FileSystem::GETFINALPATHNAMEBYHANDLE_FLAGS,
) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    const MAX: usize = 32_768;
    let handle = HANDLE(file.as_raw_handle());
    let mut buffer = vec![0u16; 1024];
    loop {
        // SAFETY: the handle stays open for the call (`file` is borrowed) and the
        // buffer is as long as the slice the call is given.
        let written = unsafe { GetFinalPathNameByHandleW(handle, &mut buffer, volume) } as usize;
        if written == 0 || written > MAX {
            return None;
        }
        if written < buffer.len() {
            buffer.truncate(written);
            return Some(OsString::from_wide(&buffer).into());
        }
        buffer.resize(written + 1, 0);
    }
}

/// Renames the open `file` (opened with `DELETE`) to the full path `to`, over a file
/// there: the file held, whatever its own path leads to now.
pub fn rename_to(file: &std::fs::File, to: &Path) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Storage::FileSystem::{
        FILE_RENAME_INFO, FILE_RENAME_INFO_0, FileRenameInfo, SetFileInformationByHandle,
    };
    let wide: Vec<u16> = to.as_os_str().encode_wide().collect();
    if wide.is_empty() || wide.len() > 32_767 || wide.contains(&0) {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    let name_bytes = wide.len() * 2;
    let size = std::mem::size_of::<FILE_RENAME_INFO>() + name_bytes;
    // `u64`s: aligned for the structure; its own one-character name and the rest of the
    // buffer, zeroed, end the name with a zero.
    let mut buffer = vec![0u64; size.div_ceil(8)];
    let info: *mut FILE_RENAME_INFO = buffer.as_mut_ptr().cast();
    // SAFETY: `buffer` holds the structure and `wide` after its `FileName`, and lives
    // through the call; the handle stays open (the file is borrowed).
    unsafe {
        (*info).Anonymous = FILE_RENAME_INFO_0 {
            ReplaceIfExists: true,
        };
        (*info).RootDirectory = HANDLE::default();
        (*info).FileNameLength = u32::try_from(name_bytes).unwrap_or(u32::MAX);
        std::ptr::copy_nonoverlapping(
            wide.as_ptr(),
            std::ptr::addr_of_mut!((*info).FileName).cast::<u16>(),
            wide.len(),
        );
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileRenameInfo,
            info.cast_const().cast(),
            u32::try_from(size).unwrap_or(u32::MAX),
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

/// Whether the open `file` is a link of any kind: a reparse point whose tag is a name
/// surrogate (a symbolic link, a junction, an app's alias). A cloud file's placeholder
/// (OneDrive) is a reparse point too, but no link.
pub fn is_link(file: &std::fs::File) -> std::io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FileAttributeTagInfo,
        GetFileInformationByHandleEx,
    };
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: `info` lives on this stack through the call and is as long as said; the
    // handle stays open (the file is borrowed).
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            std::ptr::addr_of_mut!(info).cast(),
            u32::try_from(std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>()).unwrap_or(u32::MAX),
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))?;
    // `IsReparseTagNameSurrogate`: bit 29 of the tag.
    Ok(info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        && info.ReparseTag & 0x2000_0000 != 0)
}

/// The folder at `path` itself, made when missing and held open: nothing takes its place
/// while the caller keeps it. A link there, or a file, is not the launcher's: it goes, and
/// what it leads to stays.
pub fn plain_folder(path: &Path) -> std::io::Result<std::fs::File> {
    use std::io::{Error, ErrorKind};
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
    };
    for _ in 0..2 {
        match std::fs::create_dir(path) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        // With a right that counts for sharing: Windows then keeps the name in place.
        let folder = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0 | FILE_TRAVERSE.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
            .open(path)?;
        if folder.metadata()?.is_dir() && !is_link(&folder)? {
            return Ok(folder);
        }
        drop(folder);
        std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))?;
    }
    Err(Error::from(ErrorKind::NotADirectory))
}

/// Marks the open `file` (opened with `DELETE`) to go when its last handle closes.
pub fn delete_open(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Storage::FileSystem::{
        FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
    };
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: `info` lives on this stack through the call; the handle stays open.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            std::ptr::addr_of!(info).cast(),
            u32::try_from(std::mem::size_of::<FILE_DISPOSITION_INFO>()).unwrap_or(u32::MAX),
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::SYSTEM_MANDATORY_LABEL_ACE;
    use windows::Win32::System::SystemServices::SYSTEM_MANDATORY_LABEL_ACE_TYPE;

    /// Mods build paths of these without asking whether they are there.
    #[test]
    fn the_players_folders_are_named_as_the_games_own() {
        let home = Path::new(r"C:\run\tmp\home");
        let block = environment_block("PATH", Some(home));
        let entries: Vec<String> = block
            .split(|c| *c == 0)
            .filter(|e| !e.is_empty())
            .map(String::from_utf16_lossy)
            .collect();
        for name in PLAYERS_OWN {
            let named: Vec<&str> = entries
                .iter()
                .filter_map(|e| e.split_once('='))
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value)
                .collect();
            if GAMES_OWN.contains(&name) {
                assert_eq!(named, [r"C:\run\tmp\home"], "{name}");
            } else {
                assert!(named.is_empty(), "{name}");
            }
        }
        assert!(
            !entries
                .iter()
                .any(|e| e.to_ascii_uppercase().starts_with("PATH="))
        );
        assert_eq!(block[block.len() - 2..], [0, 0]);
    }

    #[test]
    fn an_open_file_names_its_final_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.png");
        std::fs::write(&path, b"x").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        assert_eq!(
            final_path(&file),
            Some(std::fs::canonicalize(&path).unwrap())
        );
    }

    /// A SID no account has: entries can name it all the same.
    const NOBODY: &str = "S-1-5-21-1111111111-2222222222-3333333333-4242";

    #[test]
    fn a_process_tells_its_account_to_who_may_read_its_token() {
        let own = current_user_sid().expect("this account's SID");
        assert_eq!(process_user_sid(std::process::id()), Some(own.clone()));
        // A child of this account, as the game's start is of its account.
        let mut child = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
            .args(["/c", "ping", "-n", "3", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("a child");
        assert_eq!(process_user_sid(child.id()), Some(own));
        let _ = child.kill();
        let _ = child.wait();
        // The idle process has no token to read.
        assert_eq!(process_user_sid(0), None);
    }

    /// The administrator's file names its writer as its owner, also when the writer
    /// holds an administrator's full token (as our CI runners do), and is read once.
    #[test]
    fn the_accounts_file_is_owned_by_its_writer() {
        let own = current_user_sid().expect("this account's SID");
        let file = std::env::temp_dir().join(format!(
            "launcher-{:08x}-0000-4000-8000-000000000000.tmp",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&file);
        assert!(write_passwords_file(&file, "a b\n"));
        assert!(
            !write_passwords_file(&file, "c d\n"),
            "never over a file there"
        );
        let read = read_passwords_file(&file);
        assert!(!file.exists(), "read once, then gone");
        if valid_user_sid(&own) {
            assert_eq!(read, Some(("a b\n".to_owned(), own)));
        } else {
            // A service account is no player.
            assert_eq!(read, None);
        }
    }

    #[test]
    fn taking_a_grant_back_keeps_the_accounts_denies_and_others_entries() {
        let dir = std::env::temp_dir().join(format!("revoke-check-{}", std::process::id()));
        let inner = dir.join("inner");
        std::fs::create_dir_all(&inner).expect("the check folder");
        std::fs::write(inner.join("file.txt"), "x").expect("the check folder");
        grant(&dir, NOBODY, Entry::Write).expect("the check folder");
        grant(&dir, NOBODY, Entry::DenyWrite).expect("the check folder");
        let entries = |path: &Path, entry: Entry| entries_of(path, NOBODY, entry);
        assert!(entries(&dir, Entry::Write).0);
        assert!(entries(&inner.join("file.txt"), Entry::Write).1);
        revoke(&dir, NOBODY).expect("the check folder");
        assert!(!entries(&dir, Entry::Write).0, "the allowed entry went");
        assert!(entries(&dir, Entry::DenyWrite).0, "the deny stayed");
        assert!(
            !entries(&inner.join("file.txt"), Entry::Write).1,
            "nothing below keeps what it passed on"
        );
        // Nothing to take back: nothing changes, no error.
        revoke(&dir, NOBODY).expect("the check folder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Whether `path` has `sid`'s own `entry`, and whether it has an allowed entry of
    /// `sid` passed on from above.
    fn entries_of(path: &Path, sid: &str, entry: Entry) -> (bool, bool) {
        let sid = OwnedSid::parse(sid).expect("the check folder");
        let wide = HSTRING::from(path.as_os_str());
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: as in `grant`; the descriptor is freed below.
        unsafe {
            let got = GetNamedSecurityInfoW(
                &wide,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut dacl),
                None,
                &mut descriptor,
            );
            assert_eq!(got, ERROR_SUCCESS);
            let own = has_entry(dacl, sid.0, entry, path.is_dir());
            let mut passed_on = false;
            for index in 0..u32::from((*dacl).AceCount) {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace).is_ok() && !ace.is_null() {
                    let header = &*(ace as *const ACE_HEADER);
                    let allowed = &*(ace as *const ACCESS_ALLOWED_ACE);
                    let ace_sid = PSID(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast());
                    if u32::from(header.AceType) == ACCESS_ALLOWED_ACE_TYPE
                        && u32::from(header.AceFlags) & INHERITED_ACE.0 != 0
                        && EqualSid(ace_sid, sid.0).is_ok()
                    {
                        passed_on = true;
                    }
                }
            }
            LocalFree(Some(HLOCAL(descriptor.0)));
            (own, passed_on)
        }
    }

    #[test]
    fn a_file_moved_in_gets_the_folders_grant_at_the_next_start() {
        let dir = std::env::temp_dir().join(format!("pass-on-check-{}", std::process::id()));
        let place = dir.join("place");
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(place.join("inner")).expect("the check folder");
        std::fs::create_dir_all(&elsewhere).expect("the check folder");
        grant(&place, NOBODY, Entry::Read).expect("the check folder");
        // Made elsewhere and moved in, as a download is: it keeps what it inherited there.
        std::fs::write(elsewhere.join("library.jar"), "x").expect("the check folder");
        let moved = place.join("inner").join("library.jar");
        std::fs::rename(elsewhere.join("library.jar"), &moved).expect("the check folder");
        assert!(
            !entries_of(&moved, NOBODY, Entry::Read).1,
            "a moved file keeps the entries of the folder it was made in"
        );
        // A folder below that takes nothing from above, and a file's own deny.
        let protected = place.join("protected");
        std::fs::create_dir_all(&protected).expect("the check folder");
        let shut = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
            .arg(&protected)
            .args(["/inheritance:r", "/grant", "*S-1-5-32-544:(OI)(CI)F", "/q"])
            .status()
            .expect("icacls runs");
        assert!(shut.success(), "the protected folder is made");
        let denied = place.join("inner").join("denied.txt");
        std::fs::write(&denied, "x").expect("the check folder");
        grant(&denied, NOBODY, Entry::DenyWrite).expect("the check folder");
        grant(&place, NOBODY, Entry::Read).expect("the check folder");
        assert!(
            entries_of(&moved, NOBODY, Entry::Read).1,
            "the next grant passes it on"
        );
        assert!(
            !entries_of(&protected, NOBODY, Entry::Read).1,
            "a protected folder below takes nothing"
        );
        assert!(
            own_entries(&denied, NOBODY)
                .iter()
                .any(|&(kind, _, mask)| kind == ACCESS_DENIED_ACE_TYPE && mask & WRITES == WRITES),
            "a file's own deny stays"
        );
        assert!(
            entries_of(&denied, NOBODY, Entry::Read).1,
            "and it takes the place's entry beside it"
        );
        assert!(
            entries_of(&place, NOBODY, Entry::Read).0,
            "one entry on the place"
        );
        // A file that inherited a write grant elsewhere ends with the place's read alone.
        grant(&elsewhere, NOBODY, Entry::Write).expect("the check folder");
        std::fs::write(elsewhere.join("written.jar"), "x").expect("the check folder");
        let written = place.join("inner").join("written.jar");
        std::fs::rename(elsewhere.join("written.jar"), &written).expect("the check folder");
        assert!(
            own_entries(&written, NOBODY)
                .iter()
                .any(|&(_, flags, mask)| flags & INHERITED != 0 && mask == MODIFY),
            "the moved file came with the write grant"
        );
        grant(&place, NOBODY, Entry::Read).expect("the check folder");
        assert_eq!(
            own_entries(&written, NOBODY),
            vec![(ACCESS_ALLOWED_ACE_TYPE, INHERITED, READ_EXEC)],
            "exactly the place's read, nothing of the write"
        );
        // The low label the same way.
        std::fs::write(elsewhere.join("config.txt"), "x").expect("the check folder");
        let config = place.join("config.txt");
        std::fs::rename(elsewhere.join("config.txt"), &config).expect("the check folder");
        label_low(&place).expect("the check folder");
        label_low(&place).expect("the check folder");
        assert!(is_low(&config), "the label is passed on to a moved file");
        // A file the player may only read (a tool set its entries): the label skips it,
        // says so, and still reaches the rest.
        let shut_file = place.join("inner").join("shut.dll");
        std::fs::write(elsewhere.join("shut.dll"), "x").expect("the check folder");
        std::fs::rename(elsewhere.join("shut.dll"), &shut_file).expect("the check folder");
        let shut = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
            .arg(&shut_file)
            .args(["/inheritance:r", "/grant", "*S-1-1-0:R", "/q"])
            .status()
            .expect("icacls runs");
        assert!(shut.success(), "the read-only file is made");
        let later = place.join("later.txt");
        std::fs::write(elsewhere.join("later.txt"), "x").expect("the check folder");
        std::fs::rename(elsewhere.join("later.txt"), &later).expect("the check folder");
        let left = label_low(&place).expect("the place takes the label");
        // An administrator's rights pass over the file's entries.
        if !elevated() {
            assert_eq!(
                left,
                Unlabelled { count: 2, code: 5 },
                "access denied for that file and the protected folder"
            );
            assert!(!is_low(&shut_file), "the game cannot write it");
            assert!(!is_low(&protected), "nor in the protected folder");
        }
        assert!(is_low(&later), "the rest has the label");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Whether this process has an administrator's rights.
    fn elevated() -> bool {
        use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TokenElevation};
        use windows::Win32::System::Threading::OpenProcessToken;
        let mut token = HANDLE::default();
        let mut elevation = TOKEN_ELEVATION::default();
        let mut length = 0;
        // SAFETY: our own process; `elevation` is as long as the call is told.
        unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                windows::Win32::Security::TOKEN_QUERY,
                &mut token,
            )
            .expect("our own token");
            let token = Owned(token);
            GetTokenInformation(
                token.0,
                TokenElevation,
                Some(std::ptr::from_mut(&mut elevation).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut length,
            )
            .expect("our own token");
        }
        elevation.TokenIsElevated != 0
    }

    fn icacls(path: &Path, args: &[&str]) {
        let done = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
            .arg(path)
            .args(args)
            .arg("/q")
            .output()
            .expect("icacls runs");
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(
            done.status.success(),
            "icacls sets the check's entries: {args:?}: {said}"
        );
    }

    /// A data folder on another disk, where the drive gives its users Modify: the player
    /// owns the files but may not label them.
    #[test]
    fn files_on_a_drive_that_gives_modify_alone_take_the_label() {
        println!("label check | an administrator's rights: {}", elevated());
        let dir = std::env::temp_dir().join(format!("drive-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the check folder");
        icacls(&dir, &["/inheritance:r", "/grant", "*S-1-5-11:(OI)(CI)M"]);
        let place = dir.join("game");
        let world = place.join("saves").join("world");
        std::fs::create_dir_all(&world).expect("the check folder");
        let options = place.join("options.txt");
        let level = world.join("level.dat");
        let closed = place.join("closed.txt");
        let stored = dir.join("stored");
        let linked = place.join("linked.jar");
        for file in [&options, &level, &closed, &stored] {
            std::fs::write(file, "x").expect("the check folder");
        }
        std::fs::hard_link(&stored, &linked).expect("the check folder");
        icacls(&closed, &["/inheritance:r", "/grant", "*S-1-5-11:M"]);
        own_fully(&place).expect("the player may");
        assert_eq!(deny_shared_writes(&linked, NOBODY), Ok(true));
        let left = label_low(&place).expect("the place takes the label");
        for path in [&place, &world, &options, &level] {
            assert!(is_low(path), "low: {}", path.display());
        }
        let player = current_user_sid().expect("the player's SID");
        for (path, flags) in [
            (&place, OI | CI),
            (&world, INHERITED | OI | CI),
            (&options, INHERITED),
        ] {
            assert_eq!(
                own_entries(path, &player),
                vec![(ACCESS_ALLOWED_ACE_TYPE, flags, FILE_ALL)],
                "the player's entry on {}",
                path.display()
            );
        }
        own_fully(&place).expect("again");
        assert_eq!(own_entries(&place, &player).len(), 1, "one entry");
        assert_eq!(label_of(&linked).as_deref(), Some(MEDIUM_LEVEL));
        if !elevated() {
            assert_eq!(left, Unlabelled { count: 1, code: 5 });
            assert!(!is_low(&closed), "what the player closed stays closed");
            // The next start finds the labels in place.
            assert_eq!(label_low(&place), Ok(Unlabelled { count: 1, code: 5 }));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Where the drive gives a file's maker everything, the player has it all on their own
    /// folder, but nothing on what the game's account makes there.
    #[test]
    fn a_place_passes_the_players_rights_on_where_makers_have_everything() {
        let dir = std::env::temp_dir().join(format!("maker-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the check folder");
        icacls(
            &dir,
            &[
                "/inheritance:r",
                "/grant",
                "*S-1-5-11:(OI)(CI)M",
                "*S-1-3-0:(OI)(CI)(IO)F",
            ],
        );
        let place = dir.join("game");
        std::fs::create_dir_all(&place).expect("the check folder");
        let player = current_user_sid().expect("the player's SID");
        let own = (ACCESS_ALLOWED_ACE_TYPE, OI | CI, FILE_ALL);
        assert!(!own_entries(&place, &player).contains(&own));
        own_fully(&place).expect("the player may");
        own_fully(&place).expect("again");
        let now = own_entries(&place, &player);
        assert_eq!(now.iter().filter(|entry| **entry == own).count(), 1);
        let file = place.join("options.txt");
        std::fs::write(&file, "x").expect("the check folder");
        assert_eq!(
            own_entries(&file, OWNER_RIGHTS),
            vec![(ACCESS_ALLOWED_ACE_TYPE, INHERITED, READ_CONTROL_RIGHT)]
        );
        // The player's own file stays theirs to change.
        grant(&file, NOBODY, Entry::Read).expect("the player may");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The player's say over a place does not hang on the folder above: once it passes
    /// nothing on (the place was moved elsewhere), the next start still sets its entries.
    #[test]
    fn a_place_stays_the_players_when_the_folder_above_gives_less() {
        let dir = std::env::temp_dir().join(format!("above-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the check folder");
        let player = current_user_sid().expect("the player's SID");
        let everything = format!("*{player}:(OI)(CI)F");
        icacls(&dir, &["/inheritance:r", "/grant", &everything]);
        let place = dir.join("game");
        std::fs::create_dir_all(&place).expect("the check folder");
        assert_eq!(
            own_entries(&place, &player),
            vec![(ACCESS_ALLOWED_ACE_TYPE, INHERITED | OI | CI, FILE_ALL)],
            "only inherited at first"
        );
        own_fully(&place).expect("the player may");
        icacls(&dir, &["/grant", "*S-1-5-11:(OI)(CI)M"]);
        // (`/grant:r` keeps an entry that is passed on otherwise.)
        icacls(&dir, &["/remove:g", &format!("*{player}")]);
        assert_eq!(
            own_entries(&place, &player),
            vec![(ACCESS_ALLOWED_ACE_TYPE, OI | CI, FILE_ALL)],
            "their own entry stays"
        );
        own_fully(&place).expect("the next start");
        grant(&place, NOBODY, Entry::Write).expect("the next start");
        label_low(&place).expect("the next start");
        assert!(entries_of(&place, NOBODY, Entry::Write).0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn stored(path: &Path) -> Stored {
        Stored::of(&open_place(path, READ_CONTROL_RIGHT).expect("it is there")).expect("its list")
    }

    /// Runs `check` as a player has it: a shell that an administrator started may have the
    /// rights to back up and restore on, which open any file whatever its entries say.
    fn without_privileges(check: impl FnOnce()) {
        use windows::Win32::Security::{
            AdjustTokenPrivileges, ImpersonateSelf, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
            RevertToSelf, SE_BACKUP_NAME, SE_RESTORE_NAME, SE_TAKE_OWNERSHIP_NAME,
            SecurityImpersonation, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
            TOKEN_PRIVILEGES_ATTRIBUTES, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};
        let mut token = HANDLE::default();
        // SAFETY: this thread's own token, a copy of the process's, closed when dropped.
        unsafe {
            ImpersonateSelf(SecurityImpersonation).expect("this thread's own token");
            let rights = TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY;
            OpenThreadToken(GetCurrentThread(), rights, true, &mut token).expect("the token");
            let token = Owned(token);
            // Those alone: passing through folders is a privilege too, and players have it.
            for name in [SE_BACKUP_NAME, SE_RESTORE_NAME, SE_TAKE_OWNERSHIP_NAME] {
                let mut off = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES {
                        Attributes: TOKEN_PRIVILEGES_ATTRIBUTES(0),
                        ..Default::default()
                    }],
                };
                LookupPrivilegeValueW(None, name, &mut off.Privileges[0].Luid).expect("its number");
                AdjustTokenPrivileges(token.0, false, Some(&off), 0, None, None)
                    .expect("it is off");
            }
        }
        check();
        // SAFETY: nothing of ours is used after.
        unsafe { RevertToSelf() }.expect("the process's token again");
    }

    fn junction(link: &Path, to: &Path) {
        let made = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(to)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("cmd runs");
        assert!(made.success(), "the junction is made");
    }

    /// What a walk writes is what Windows gives a file made in the folder.
    #[test]
    fn a_walk_passes_on_what_windows_does() {
        let dir = std::env::temp_dir().join(format!("same-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the check folder");
        icacls(
            &dir,
            &[
                "/inheritance:r",
                "/grant",
                "*S-1-5-11:(OI)(CI)M",
                "*S-1-3-0:(OI)(CI)(IO)F",
                "*S-1-5-32-545:(CI)(IO)(GR,GE)",
                "*S-1-5-32-544:(OI)(CI)F",
            ],
        );
        let place = dir.join("game");
        std::fs::create_dir_all(&place).expect("the check folder");
        own_fully(&place).expect("the player may");
        grant(&place, NOBODY, Entry::Write).expect("the player may");
        let folder = place.join("mods");
        std::fs::create_dir_all(&folder).expect("the check folder");
        let file = folder.join("mod.jar");
        std::fs::write(&file, "x").expect("the check folder");
        for (path, above, dir) in [(&folder, &place, true), (&file, &folder, false)] {
            let made = stored(path);
            assert!(made.marked(), "{}", path.display());
            assert_eq!(
                made.renewed(&stored(above).aces, dir, &[]),
                Ok(made.aces.clone()),
                "{}",
                path.display()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder on the way that leads elsewhere by the time its files are written, and a
    /// file that is gone by then.
    #[test]
    fn a_walk_writes_nothing_outside_its_place() {
        let dir = std::env::temp_dir().join(format!("place-check-{}", std::process::id()));
        let place = dir.join("game");
        let elsewhere = dir.join("elsewhere");
        for folder in [&place, &elsewhere, &elsewhere.join("inner")] {
            std::fs::create_dir_all(folder).expect("the check folder");
        }
        let file = elsewhere.join("letter.txt");
        std::fs::write(&file, "x").expect("the check folder");
        junction(&place.join("mods"), &elsewhere);
        let inner = place.join("inner");
        std::fs::create_dir_all(&inner).expect("the check folder");
        let options = inner.join("options.txt");
        std::fs::write(&options, "x").expect("the check folder");
        junction(&place.join("config"), &inner);
        let before = [
            stored(&file).aces,
            stored(&elsewhere).aces,
            stored(&elsewhere.join("inner")).aces,
        ];
        own_fully(&place).expect("the player may");
        grant(&place, NOBODY, Entry::Write).expect("the player may");
        label_low(&place).expect("the player may");
        grant(&place, "S-1-5-21-1-2-3-1002", Entry::Write).expect("the player may");
        revoke(&place, "S-1-5-21-1-2-3-1002").expect("the player may");
        // A place that is a link by now.
        let link = place.join("mods");
        assert_eq!(grant(&link, NOBODY, Entry::Write), Err(12));
        assert_eq!(own_fully(&link), Err(12));
        assert_eq!(label_low(&link), Err(("a low label", 12)));
        for entry in [Entry::Read, Entry::DenyBelow, Entry::DenyWrite] {
            assert_eq!(grant(&link, NOBODY, entry), Err(12), "{entry:?}");
        }
        assert_eq!(revoke(&link, NOBODY), Err(12));
        // As if the link had come after the listing.
        let sid = OwnedSid::parse(NOBODY).expect("a SID");
        // SAFETY: a valid SID, freed when `sid` drops.
        let sids = [unsafe { sid_bytes(sid.0) }];
        let open = open_place(&place, READ_CONTROL_RIGHT).expect("the place");
        for walk in [Walk::Access(&sids), Walk::Label] {
            let top = match walk {
                Walk::Access(_) => Passing::of(walk, stored(&place).aces),
                Walk::Label => read_list(&HSTRING::from(place.as_os_str()), walk)
                    .expect("its label")
                    .expect("it is there")
                    .into(),
            };
            let mut walker = Walker::new(walk, &open, &place, WALK_MAX).expect("the place");
            for (name, dir) in [(r"mods\letter.txt", false), (r"mods\inner", true)] {
                let taken = walker.inherit_anew(&place.join(name), &top, dir);
                assert_eq!(taken.err(), Some(OUTSIDE), "{name}");
            }
            // Another folder of the place is not where the listing said either.
            let nothing = Passing::of(walk, Vec::new());
            let options = place.join(r"config\options.txt");
            let taken = walker.inherit_anew(&options, &nothing, false);
            assert_eq!(taken.err(), Some(OUTSIDE), "another folder of the place");
            let taken = walker.inherit_anew(&place.join("gone.txt"), &top, false);
            assert!(matches!(taken, Ok(None)), "a file that is gone");
        }
        let after = [
            stored(&file).aces,
            stored(&elsewhere).aces,
            stored(&elsewhere.join("inner")).aces,
        ];
        assert!(before == after, "nothing changed elsewhere");
        assert!(!is_low(&file) && !is_low(&elsewhere));
        let _ = std::fs::remove_dir(place.join("mods"));
        let _ = std::fs::remove_dir(place.join("config"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The data folder's refusal reaches what is in it, and the second look at a folder's
    /// top gives a file made there meanwhile, and a folder with all it holds, the entries.
    #[test]
    fn a_walk_gives_what_was_made_meanwhile_its_entries() {
        let dir = std::env::temp_dir().join(format!("late-check-{}", std::process::id()));
        let place = dir.join("game");
        let deep = place.join("saves").join("world");
        std::fs::create_dir_all(&deep).expect("the check folder");
        let files = [place.join("a.txt"), deep.join("level.dat")];
        for file in &files {
            std::fs::write(file, "x").expect("the check folder");
        }
        let sid = OwnedSid::parse(NOBODY).expect("a SID");
        // SAFETY: a valid SID, freed when `sid` drops.
        let sids = [unsafe { sid_bytes(sid.0) }];
        let walk = Walk::Access(&sids);
        let theirs = |file: &Path| {
            let entries = counted(walk, &stored(file).aces);
            entries.iter().map(|ace| ace.kind).collect::<Vec<_>>()
        };
        grant(&place, NOBODY, Entry::DenyBelow).expect("the player may");
        for file in &files {
            assert_eq!(theirs(file), [ACCESS_DENIED_ACE_TYPE], "{}", file.display());
        }
        // The folder alone has the entry, as after a write that these came before.
        let open = open_itself(&place, READ_CONTROL_RIGHT | WRITE_DAC_RIGHT).expect("the place");
        let had = Stored::of(&open).expect("its list");
        remove_own(&place, NOBODY, Entry::DenyBelow, true).expect("the player may");
        let bare = Passing::of(walk, stored(&place).aces);
        let mut walker = Walker::new(walk, &open, &place, WALK_MAX).expect("the place");
        walker.run(&place, &bare).expect("the player may");
        assert!(files.iter().all(|file| theirs(file).is_empty()));
        write_access(&open, &had.aces, had.protected()).expect("the player may");
        walker.late = true;
        let top = Passing::of(walk, stored(&place).aces);
        walker.run(&place, &top).expect("the player may");
        for file in &files {
            assert_eq!(theirs(file), [ACCESS_DENIED_ACE_TYPE], "{}", file.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file of an administrator's on a drive that gives its users Modify: the player may
    /// not change its entries, and the rest of the place is still theirs.
    #[test]
    fn a_file_of_another_owner_does_not_keep_the_place_from_the_player() {
        if !elevated() {
            println!("owner check | not run: it takes an administrator's rights");
            return;
        }
        let dir = std::env::temp_dir().join(format!("other-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the check folder");
        let place = dir.join("game");
        std::fs::create_dir_all(&place).expect("the check folder");
        let theirs = place.join("a.txt");
        let ours = place.join("b.txt");
        std::fs::write(&theirs, "x").expect("the check folder");
        std::fs::write(&ours, "x").expect("the check folder");
        // The owner first: Modify, which the folder gives after, does not let one set it.
        icacls(&theirs, &["/setowner", "*S-1-5-18"]);
        icacls(&dir, &["/inheritance:r", "/grant", "*S-1-5-11:(OI)(CI)M"]);
        let player = current_user_sid().expect("the player's SID");
        for path in [&theirs, &ours] {
            assert!(own_entries(path, &player).is_empty(), "Modify alone");
        }
        let before = stored(&theirs).aces;
        without_privileges(|| {
            let seen = before.iter().filter_map(|ace| Ace::read(ace));
            let seen: Vec<_> = seen.map(|ace| (ace.kind, ace.flags, ace.mask)).collect();
            assert_eq!(
                open_itself(&theirs, WRITE_DAC_RIGHT).err(),
                Some(ERROR_ACCESS_DENIED.0),
                "the player has no say over it: {seen:?}"
            );
            own_fully(&place).expect("the player may");
            // Two starts in a row: the second finds the folder's entry there.
            for start in ["the first start", "the next start"] {
                grant(&place, NOBODY, Entry::Read).expect(start);
            }
            assert!(entries_of(&ours, NOBODY, Entry::Read).1, "ours opens");
            assert_eq!(
                grant(&place, NOBODY, Entry::Write),
                Err(ERROR_ACCESS_DENIED.0),
                "a file the game cannot write stops the start"
            );
        });
        assert!(stored(&theirs).aces == before, "left as it was");
        for (path, flags) in [(&place, OI | CI), (&ours, INHERITED)] {
            assert_eq!(
                own_entries(path, &player),
                vec![(ACCESS_ALLOWED_ACE_TYPE, flags, FILE_ALL)]
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_of_ours_is_never_made_through_a_link() {
        let dir = std::env::temp_dir().join(format!("plain-check-{}", std::process::id()));
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("the check folder");
        let temp = dir.join("tmp");
        junction(&temp, &elsewhere);
        let held = plain_folder(&temp).expect("a folder in the link's place");
        let home = plain_folder(&temp.join("home")).expect("the folder in it");
        assert!(temp.join("home").is_dir());
        assert!(
            std::fs::read_dir(&elsewhere)
                .expect("it stays")
                .next()
                .is_none(),
            "nothing made elsewhere"
        );
        assert!(
            std::fs::rename(&temp, dir.join("moved")).is_err(),
            "nothing takes its place while it is held"
        );
        drop((held, home));
        std::fs::write(temp.join("home").join("kept.txt"), "x").expect("the check folder");
        drop(plain_folder(&temp).expect("again"));
        assert!(temp.join("home").join("kept.txt").is_file(), "it stays");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A data folder under one whose list carries no marks of what it passes on, as a
    /// drive's root: a download moved into the game's folder keeps none either.
    #[test]
    fn a_file_moved_in_without_marks_takes_the_folders_entries() {
        let dir = std::env::temp_dir().join(format!("marks-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the check folder");
        let entry = |who: &str, mask: u32| {
            let sid = OwnedSid::parse(who).expect("a SID");
            Ace {
                kind: ACCESS_ALLOWED_ACE_TYPE,
                flags: OI | CI,
                mask,
                // SAFETY: a valid SID, freed when `sid` drops.
                sid: unsafe { sid_bytes(sid.0) },
            }
            .bytes()
        };
        let passes = [entry("S-1-5-32-544", FILE_ALL), entry("S-1-5-11", MODIFY)];
        let passes: Vec<&[u8]> = passes.iter().map(Vec::as_slice).collect();
        let list = list_of(&passes).expect("a list");
        // SAFETY: `fresh` and `list` live through the calls.
        unsafe {
            let mut fresh = SECURITY_DESCRIPTOR::default();
            let cut_off = PSECURITY_DESCRIPTOR(std::ptr::from_mut(&mut fresh).cast());
            InitializeSecurityDescriptor(cut_off, 1).expect("a descriptor");
            SetSecurityDescriptorControl(cut_off, SE_DACL_PROTECTED, SE_DACL_PROTECTED)
                .expect("a descriptor");
            set_here(
                &HSTRING::from(dir.as_os_str()),
                cut_off,
                list.as_ptr().cast(),
            )
            .expect("its owner may");
        }
        let mods = dir.join("game").join("mods");
        let downloads = dir.join("downloads");
        std::fs::create_dir_all(&mods).expect("the check folder");
        std::fs::create_dir_all(downloads.join("pack")).expect("the check folder");
        let place = dir.join("game");
        own_fully(&place).expect("the player may");
        grant(&place, NOBODY, Entry::Write).expect("the check folder");
        let list = |path: &Path| {
            let sid = OwnedSid::parse(NOBODY).expect("a SID");
            // SAFETY: a valid SID, freed when `sid` drops.
            let sid = unsafe { sid_bytes(sid.0) };
            read_list(&HSTRING::from(path.as_os_str()), Walk::Access(&[sid]))
                .expect("the check folder")
                .expect("it is there")
        };
        for name in ["mod.jar", "closed.jar", r"pack\config.txt"] {
            std::fs::write(downloads.join(name), "x").expect("the check folder");
        }
        let closed = mods.join("closed.jar");
        std::fs::rename(downloads.join("mod.jar"), mods.join("mod.jar")).expect("moved");
        std::fs::rename(downloads.join("closed.jar"), &closed).expect("moved");
        icacls(&closed, &["/inheritance:r", "/grant", "*S-1-1-0:R"]);
        std::fs::rename(downloads.join("pack"), mods.join("pack")).expect("moved");
        assert!(list(&mods.join("mod.jar")).unmarked, "as Windows tells it");
        grant(&place, NOBODY, Entry::Write).expect("the next start");
        label_low(&place).expect("the next start");
        // The place's entries: the drive's two, the game's, the player's own and the owners'.
        let passes_on = list(&mods).passed.len();
        assert_eq!(passes_on, 5);
        for name in ["mod.jar", "pack", r"pack\config.txt"] {
            let path = mods.join(name);
            let list = list(&path);
            assert!(!list.unmarked && !list.protected, "{name}");
            assert_eq!(list.entries.len(), 1, "the game's entry on {name}");
            assert_eq!(list.passed.len(), passes_on, "all of it, on {name}");
            assert_eq!(list.own.len(), 0, "nothing twice on {name}");
            assert!(is_low(&path), "low: {name}");
        }
        assert!(list(&closed).protected, "a closed file stays closed");
        assert!(
            list(&closed).entries.is_empty(),
            "the game gets nothing on it"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The label that holds for `path`: the first in its list, its own before inherited
    /// ones; `None` without one.
    fn label_of(path: &Path) -> Option<String> {
        let wide = HSTRING::from(path.as_os_str());
        let mut sacl: *mut ACL = std::ptr::null_mut();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: as in `grant`; the descriptor is freed below.
        unsafe {
            let got = GetNamedSecurityInfoW(
                &wide,
                SE_FILE_OBJECT,
                LABEL_SECURITY_INFORMATION,
                None,
                None,
                None,
                Some(&mut sacl),
                &mut descriptor,
            );
            assert_eq!(got, ERROR_SUCCESS);
            let mut found = None;
            if !sacl.is_null() {
                for index in 0..u32::from((*sacl).AceCount) {
                    let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                    if GetAce(sacl, index, &mut ace).is_err() || ace.is_null() {
                        continue;
                    }
                    let header = &*(ace as *const ACE_HEADER);
                    if u32::from(header.AceType) != SYSTEM_MANDATORY_LABEL_ACE_TYPE {
                        continue;
                    }
                    let label = &*(ace as *const SYSTEM_MANDATORY_LABEL_ACE);
                    let ace_sid = PSID(std::ptr::addr_of!(label.SidStart).cast_mut().cast());
                    found = [LOW_LEVEL, MEDIUM_LEVEL]
                        .into_iter()
                        .find(|level| {
                            OwnedSid::parse(level)
                                .is_some_and(|sid| EqualSid(ace_sid, sid.0).is_ok())
                        })
                        .map(str::to_owned);
                    break;
                }
            }
            LocalFree(Some(HLOCAL(descriptor.0)));
            found
        }
    }

    /// Whether `path` carries the low label.
    fn is_low(path: &Path) -> bool {
        let low = OwnedSid::parse(LOW_LEVEL).expect("the check folder");
        let wide = HSTRING::from(path.as_os_str());
        let mut sacl: *mut ACL = std::ptr::null_mut();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: as in `grant`; the descriptor is freed below.
        unsafe {
            let got = GetNamedSecurityInfoW(
                &wide,
                SE_FILE_OBJECT,
                LABEL_SECURITY_INFORMATION,
                None,
                None,
                None,
                Some(&mut sacl),
                &mut descriptor,
            );
            assert_eq!(got, ERROR_SUCCESS);
            let mut found = false;
            if !sacl.is_null() {
                for index in 0..u32::from((*sacl).AceCount) {
                    let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                    if GetAce(sacl, index, &mut ace).is_err() || ace.is_null() {
                        continue;
                    }
                    let header = &*(ace as *const ACE_HEADER);
                    if u32::from(header.AceType) != SYSTEM_MANDATORY_LABEL_ACE_TYPE {
                        continue;
                    }
                    let label = &*(ace as *const SYSTEM_MANDATORY_LABEL_ACE);
                    let ace_sid = PSID(std::ptr::addr_of!(label.SidStart).cast_mut().cast());
                    found |= EqualSid(ace_sid, low.0).is_ok();
                }
            }
            LocalFree(Some(HLOCAL(descriptor.0)));
            found
        }
    }

    /// `sid`'s entries on `path`, own and inherited: (type, flags, mask).
    fn own_entries(path: &Path, sid: &str) -> Vec<(u32, u32, u32)> {
        let sid = OwnedSid::parse(sid).expect("the check folder");
        let wide = HSTRING::from(path.as_os_str());
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let mut found = Vec::new();
        // SAFETY: as in `grant`; the descriptor is freed below.
        unsafe {
            let got = GetNamedSecurityInfoW(
                &wide,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut dacl),
                None,
                &mut descriptor,
            );
            assert_eq!(got, ERROR_SUCCESS);
            for index in 0..u32::from((*dacl).AceCount) {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace).is_err() || ace.is_null() {
                    continue;
                }
                let header = &*(ace as *const ACE_HEADER);
                let allowed = &*(ace as *const ACCESS_ALLOWED_ACE);
                let ace_sid = PSID(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast());
                if EqualSid(ace_sid, sid.0).is_ok() {
                    found.push((
                        u32::from(header.AceType),
                        u32::from(header.AceFlags),
                        allowed.Mask,
                    ));
                }
            }
            LocalFree(Some(HLOCAL(descriptor.0)));
        }
        found
    }

    #[test]
    fn a_file_with_two_names_is_denied_to_the_account_and_the_deny_comes_off() {
        let dir = std::env::temp_dir().join(format!("link-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the check folder");
        let alone = dir.join("alone.jar");
        let stored = dir.join("stored");
        let linked = dir.join("linked.jar");
        std::fs::write(&alone, "x").expect("the check folder");
        std::fs::write(&stored, "x").expect("the check folder");
        std::fs::hard_link(&stored, &linked).expect("the check folder");
        assert_eq!(link_count(&alone), Some(1));
        assert_eq!(link_count(&linked), Some(2));
        assert_eq!(deny_shared_writes(&alone, NOBODY), Ok(false));
        assert_eq!(deny_shared_writes(&linked, NOBODY), Ok(true));
        let denied = |path: &Path| {
            own_entries(path, NOBODY)
                .iter()
                .any(|&(kind, flags, mask)| {
                    kind == ACCESS_DENIED_ACE_TYPE && flags == 0 && mask & WRITES == WRITES
                })
        };
        assert!(!denied(&alone));
        assert!(denied(&linked), "the link has the deny");
        assert!(denied(&stored), "and so has every other name of the file");
        // The low label a game folder passes down does not reach it.
        label_low(&dir).expect("the check folder");
        assert_eq!(
            label_of(&linked).as_deref(),
            Some(MEDIUM_LEVEL),
            "the link stays medium"
        );
        assert_eq!(
            label_of(&alone).as_deref(),
            Some(LOW_LEVEL),
            "a file of its own is low"
        );
        // Again: nothing more.
        assert_eq!(deny_shared_writes(&linked, NOBODY), Ok(true));
        assert_eq!(own_entries(&linked, NOBODY).len(), 1);
        remove_file_deny(&stored, NOBODY).expect("the check folder");
        assert!(!denied(&linked), "taking it off one name takes it off all");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_data_folders_denies_stay_whole_across_starts() {
        let data = std::env::temp_dir().join(format!("deny-check-{}", std::process::id()));
        let place = data.join("shared").join("maven");
        std::fs::create_dir_all(&place).expect("the check folder");
        // Two starts in a row, in the order `closed_in` gives the entries.
        for start in 0..2 {
            grant(&place, NOBODY, Entry::Read).expect("the check folder");
            grant(&data.join("shared"), NOBODY, Entry::List).expect("the check folder");
            grant(&data, NOBODY, Entry::List).expect("the check folder");
            grant(&data, NOBODY, Entry::DenyHere).expect("the check folder");
            grant(&data, NOBODY, Entry::DenyBelow).expect("the check folder");
            let entries = own_entries(&data, NOBODY);
            #[allow(clippy::print_stdout)]
            {
                println!("deny check | start {start} | {entries:x?}");
            }
            let shape = OBJECT_INHERIT_ACE.0 | CONTAINER_INHERIT_ACE.0 | INHERIT_ONLY_ACE.0;
            assert!(
                entries
                    .iter()
                    .any(|&(kind, flags, mask)| kind == ACCESS_DENIED_ACE_TYPE
                        && flags == shape
                        && mask == FILE_ALL),
                "the deny below is whole after start {start}"
            );
            assert!(
                entries
                    .iter()
                    .any(|&(kind, flags, mask)| kind == ACCESS_DENIED_ACE_TYPE
                        && flags == 0
                        && mask == FILE_ALL & !LIST_ONLY),
                "the deny here is whole after start {start}"
            );
            assert!(
                entries.iter().all(|&(_, _, mask)| mask != 0),
                "no empty entry after start {start}"
            );
        }
        let _ = std::fs::remove_dir_all(&data);
    }

    fn block(entries: &[&str]) -> Vec<u16> {
        let mut out = Vec::new();
        for entry in entries {
            out.extend(entry.encode_utf16());
            out.push(0);
        }
        out.push(0);
        out
    }

    #[test]
    fn the_games_line_replaces_any_earlier_one_and_the_block_stays_whole() {
        let line: Vec<u16> = "\"java\" -cp a;b x".encode_utf16().collect();
        let old = block(&["PATH=c:\\w", "launcher_game_line=old", "A=1"]);
        let new = with_variable(&old, LINE_VARIABLE, &line);
        assert_eq!(
            new,
            block(&["PATH=c:\\w", "A=1", "LAUNCHER_GAME_LINE=\"java\" -cp a;b x"])
        );
        assert_eq!(
            with_variable(&[0], LINE_VARIABLE, &line),
            block(&["LAUNCHER_GAME_LINE=\"java\" -cp a;b x"])
        );
    }
}
