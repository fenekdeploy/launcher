//! The current thread's stack as offsets into the modules it runs in, for a panic
//! in a launcher built without symbols (stage 3).
//! The players' launcher carries no names, so its own
//! backtrace says only `<unknown>`; an offset into the module, with the symbols
//! the Package workflow kept for that build, gives the function, file and line
//! back on the server.
//!
//! Each frame is `module+0xoffset`, newest first: `self` is the module this code is
//! in (the launcher, or its library on Android), any other is the file's own name
//! without its folder (`ntdll.dll`, `libc.so.6`). The offset is from the module's
//! start in memory: an RVA on Windows; on Linux and Android the address in the file,
//! whose first part starts at 0; on macOS the address in the file less its
//! `__TEXT` start.
//!
//! - Windows: `RtlCaptureStackBackTrace`, and `GetModuleHandleExW` for the module.
//! - Linux, Android, macOS (x86-64 and ARM64): the unwinder's `_Unwind_Backtrace`,
//!   and `dladdr` for the module.
//!
//! Other systems give no frames. The launcher's core forbids unsafe code; this
//! crate holds these calls. It allocates only the list it gives back, before it
//! walks the stack.

/// The most frames kept: the newest ones say where it happened.
pub const MAX_FRAMES: usize = 62;

/// The current thread's stack, newest first, as `module+0xoffset`.
pub fn capture() -> Vec<String> {
    let anchor = capture as fn() -> Vec<String> as usize;
    let own = imp::module(anchor).map(|(base, _)| base);
    imp::addresses()
        .into_iter()
        .map(|ip| match imp::module(ip) {
            Some((base, _)) if Some(base) == own => format!("self+0x{:x}", ip - base),
            Some((base, name)) => format!("{}+0x{:x}", clean(&name), ip - base),
            None => format!("?+0x{ip:x}"),
        })
        .collect()
}

/// A module's file name, without its folder and with only plain characters.
fn clean(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
        .take(64)
        .collect();
    if name.is_empty() {
        "?".to_owned()
    } else {
        name
    }
}

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]

    use std::ffi::c_void;

    const FROM_ADDRESS: u32 = 0x4;
    const UNCHANGED_REFCOUNT: u32 = 0x2;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn RtlCaptureStackBackTrace(
            skip: u32,
            count: u32,
            frames: *mut *mut c_void,
            hash: *mut u32,
        ) -> u16;
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    }

    pub fn addresses() -> Vec<usize> {
        let mut frames = vec![std::ptr::null_mut::<c_void>(); super::MAX_FRAMES];
        // SAFETY: the list holds MAX_FRAMES entries and the call writes at most that
        // many; the hash is not asked for.
        let got = unsafe {
            RtlCaptureStackBackTrace(
                0,
                super::MAX_FRAMES as u32,
                frames.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        frames
            .into_iter()
            .take(usize::from(got))
            .map(|ip| ip as usize)
            .filter(|ip| *ip != 0)
            .collect()
    }

    /// The module holding `ip`: its start and its file.
    pub fn module(ip: usize) -> Option<(usize, String)> {
        let mut module = std::ptr::null_mut::<c_void>();
        // SAFETY: with FROM_ADDRESS the name is read as an address inside a module;
        // UNCHANGED_REFCOUNT leaves nothing to release.
        let found = unsafe {
            GetModuleHandleExW(
                FROM_ADDRESS | UNCHANGED_REFCOUNT,
                ip as *const u16,
                &mut module,
            )
        };
        if found == 0 || module.is_null() {
            return None;
        }
        let mut name = [0u16; 512];
        // SAFETY: the buffer's size is given; the call writes no more than that.
        let len = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) };
        let name = String::from_utf16_lossy(&name[..(len as usize).min(name.len())]);
        Some((module as usize, name))
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "android", target_os = "macos"),
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod imp {
    #![allow(unsafe_code)]

    use std::ffi::{CStr, c_char, c_int, c_void};

    /// The unwinder's answers: go on, or stop here.
    const NO_REASON: c_int = 0;
    const END_OF_STACK: c_int = 5;

    #[repr(C)]
    struct DlInfo {
        fname: *const c_char,
        fbase: *mut c_void,
        sname: *const c_char,
        saddr: *mut c_void,
    }

    unsafe extern "C" {
        fn _Unwind_Backtrace(
            trace: extern "C" fn(*mut c_void, *mut c_void) -> c_int,
            data: *mut c_void,
        ) -> c_int;
        fn _Unwind_GetIP(context: *mut c_void) -> usize;
        fn dladdr(address: *const c_void, info: *mut DlInfo) -> c_int;
    }

    extern "C" fn step(context: *mut c_void, data: *mut c_void) -> c_int {
        // SAFETY: `data` is the list `addresses` passed, alive for the whole walk.
        let list = unsafe { &mut *data.cast::<Vec<usize>>() };
        // SAFETY: the unwinder gives a context valid during this call.
        let ip = unsafe { _Unwind_GetIP(context) };
        if ip != 0 {
            list.push(ip);
        }
        if list.len() >= super::MAX_FRAMES {
            END_OF_STACK
        } else {
            NO_REASON
        }
    }

    pub fn addresses() -> Vec<usize> {
        let mut list: Vec<usize> = Vec::with_capacity(super::MAX_FRAMES);
        // SAFETY: `step` only pushes into the list, which has room for every frame
        // it keeps, and the list outlives the walk.
        unsafe {
            _Unwind_Backtrace(step, (&raw mut list).cast());
        }
        list
    }

    /// The module holding `ip`: its start and its file.
    pub fn module(ip: usize) -> Option<(usize, String)> {
        let mut info = DlInfo {
            fname: std::ptr::null(),
            fbase: std::ptr::null_mut(),
            sname: std::ptr::null(),
            saddr: std::ptr::null_mut(),
        };
        // SAFETY: dladdr only reads the loader's lists and fills `info`.
        if unsafe { dladdr(ip as *const c_void, &mut info) } == 0 || info.fbase.is_null() {
            return None;
        }
        let name = if info.fname.is_null() {
            String::new()
        } else {
            // SAFETY: the loader's file name is a C string that lives as long as
            // the module.
            unsafe { CStr::from_ptr(info.fname) }
                .to_string_lossy()
                .into_owned()
        };
        Some((info.fbase as usize, name))
    }
}

#[cfg(not(any(
    windows,
    all(
        any(target_os = "linux", target_os = "android", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
mod imp {
    pub fn addresses() -> Vec<usize> {
        Vec::new()
    }

    pub fn module(_ip: usize) -> Option<(usize, String)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[inline(never)]
    fn deeper() -> Vec<String> {
        capture()
    }

    #[test]
    fn frames_are_module_offsets_and_start_in_this_module() {
        let frames = deeper();
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            assert!(frames.len() > 3, "{frames:?}");
            assert!(frames.len() <= MAX_FRAMES);
            assert!(frames[0].starts_with("self+0x"), "{frames:?}");
        }
        for frame in &frames {
            let (module, offset) = frame.split_once("+0x").expect("module+0xoffset");
            assert!(!module.is_empty() && module.len() <= 64, "{frame}");
            assert!(u64::from_str_radix(offset, 16).is_ok(), "{frame}");
        }
    }

    #[test]
    fn module_names_lose_their_folder_and_odd_characters() {
        assert_eq!(clean("C:\\Users\\Someone\\launcher.exe"), "launcher.exe");
        assert_eq!(clean("/usr/lib/x86_64-linux-gnu/libc.so.6"), "libc.so.6");
        assert_eq!(clean("/tmp/.mount_x/usr/bin/launcher"), "launcher");
        assert_eq!(clean("C:\\x\\имя файла;rm.dll"), "rm.dll");
        assert_eq!(clean(""), "?");
        assert_eq!(clean(&"a".repeat(300)).len(), 64);
    }
}
