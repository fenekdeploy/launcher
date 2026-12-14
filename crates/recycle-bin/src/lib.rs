//! The Recycle Bin for "Not enough space", on Windows: how much it holds, and
//! emptying it. Emptying asks Windows' own question ("Are you sure you want to
//! permanently delete these items?"), so nothing goes without the person saying yes
//! in Windows' window. The launcher's core forbids unsafe code; this crate holds the
//! two Windows calls. Elsewhere both answer "nothing".

/// What emptying ended in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emptied {
    /// The bin is empty now.
    Done,
    /// The person said no in Windows' question, or Windows refused.
    NotDone,
}

/// The bytes in every drive's Recycle Bin of this user; `None` when Windows did not say
/// or on another system.
pub fn size() -> Option<u64> {
    imp::size()
}

/// Empties every drive's Recycle Bin after Windows' own question, its window owned by
/// `owner` (a window handle as a number, or 0). Blocks until the person answers.
pub fn empty(owner: isize) -> Emptied {
    imp::empty(owner)
}

#[cfg(windows)]
mod imp {
    use super::Emptied;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW};
    use windows::core::PCWSTR;

    pub fn size() -> Option<u64> {
        let mut info = SHQUERYRBINFO {
            cbSize: u32::try_from(std::mem::size_of::<SHQUERYRBINFO>()).ok()?,
            ..Default::default()
        };
        #[allow(unsafe_code)]
        // SAFETY: a null root asks about every drive; `info` is a valid, writable
        // SHQUERYRBINFO with its size set, as the call requires.
        let asked = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) };
        asked.ok()?;
        u64::try_from(info.i64Size).ok()
    }

    pub fn empty(owner: isize) -> Emptied {
        let hwnd = (owner != 0).then_some(HWND(owner as *mut core::ffi::c_void));
        #[allow(unsafe_code)]
        // SAFETY: a null root means every drive; flags 0 keep Windows' question, its
        // progress and its sound. `hwnd` is the launcher's own window or none.
        let done = unsafe { SHEmptyRecycleBinW(hwnd, PCWSTR::null(), 0) };
        if done.is_ok() {
            Emptied::Done
        } else {
            Emptied::NotDone
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Emptied;

    pub fn size() -> Option<u64> {
        None
    }

    pub fn empty(_owner: isize) -> Emptied {
        Emptied::NotDone
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn other_systems_have_no_bin() {
        if !cfg!(windows) {
            assert_eq!(super::size(), None);
            assert_eq!(super::empty(0), super::Emptied::NotDone);
        }
    }
}
