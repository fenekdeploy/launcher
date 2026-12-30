//! What the window asks of Windows besides drawing: a folder picker, links,
//! free space, the theme, the language, the title bar's colors, the taskbar's
//! progress and the window's icon.

use std::ffi::c_void;
use std::path::Path;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::{COLORREF, FILETIME, HWND, SYSTEMTIME};
use windows::Win32::Globalization::{
    DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, GetUserDefaultUILanguage,
    GetUserPreferredUILanguages, LCIDToLocaleName, MUI_LANGUAGE_NAME, TIME_NOSECONDS,
};
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{
    BusTypeMmc, BusTypeSd, BusTypeUsb, CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, OPEN_EXISTING,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
    STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PSCoerceToCanonicalValue};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    IShellItem, IShellLinkW, ITaskbarList3, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    ShellExecuteW, ShellLink, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL,
    TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
    SW_SHOWNORMAL,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

use crate::help::When;
use crate::sys;
use crate::ui::Color;
use crate::ui::text::Lang;

/// Asks for a folder; `None` when the player cancels.
pub fn pick_folder(owner: HWND, title: &str, start: &str) -> Option<String> {
    // SAFETY: COM is initialized on this thread by `run`; the returned name is freed
    // with CoTaskMemFree after it is copied.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        let _ = dialog.SetTitle(&HSTRING::from(title));
        // Opens where the folder is, or the nearest folder above it that exists.
        let mut at = std::path::Path::new(start);
        while !at.is_dir() {
            match at.parent() {
                Some(parent) => at = parent,
                None => break,
            }
        }
        if let Ok(item) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(at.as_os_str()), None)
        {
            let _ = dialog.SetFolder(&item);
        }
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const c_void));
        text
    }
}

/// Opens a page of ours in the browser.
pub fn open_url(owner: HWND, url: &str) {
    // The address is fixed in the program, never from outside; at most a file's hash
    // counted here is in it.
    if !url.starts_with("https://") {
        return;
    }
    // SAFETY: the strings live through the call.
    unsafe {
        ShellExecuteW(
            Some(owner),
            w!("open"),
            &HSTRING::from(url),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// Opens Windows' own page for freeing disk space.
pub fn open_storage(owner: HWND) {
    // SAFETY: the strings live through the call.
    unsafe {
        ShellExecuteW(
            Some(owner),
            w!("open"),
            w!("ms-settings:storagesense"),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// The launcher's name for Windows, as its package writes it into the shortcuts: Windows
/// shows notifications only from a program whose shortcut has it.
const APP_ID: &str = "to.fenek.launcher";

/// Puts the launcher's shortcut into `folder`, named as the package names it.
pub fn make_shortcut(folder: &Path, exe: &Path) -> windows::core::Result<()> {
    let at = folder.join(format!("{}.lnk", crate::plan::PRODUCT_DIR));
    // SAFETY: COM calls on objects made here; the strings live through each call.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        let store: IPropertyStore = link.cast()?;
        // As the key's own kind of text, not the BSTR it is made as.
        let mut id = PROPVARIANT::from(APP_ID);
        PSCoerceToCanonicalValue(&PKEY_AppUserModel_ID, &mut id)?;
        store.SetValue(&PKEY_AppUserModel_ID, &id)?;
        store.Commit()?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

/// Opens a folder in Explorer: only a real folder, never a file that would run.
pub fn open_folder(owner: HWND, path: &str) {
    let real = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.is_symlink());
    if !real {
        return;
    }
    // SAFETY: the strings live through the call.
    unsafe {
        ShellExecuteW(
            Some(owner),
            w!("explore"),
            &HSTRING::from(path),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// The drive's letter and the bytes free there for this user.
pub fn free_space(path: &str) -> Option<(char, u64)> {
    let drive = path
        .chars()
        .next()
        .filter(char::is_ascii_alphabetic)?
        .to_ascii_uppercase();
    let root = HSTRING::from(format!("{drive}:\\"));
    let mut free = 0u64;
    // SAFETY: writes one u64.
    unsafe { GetDiskFreeSpaceExW(&root, Some(&mut free), None, None) }.ok()?;
    Some((drive, free))
}

/// `GetDriveTypeW`'s answer for a fixed drive.
const DRIVE_FIXED: u32 = 3;

/// The fixed drives inside this computer, with the bytes free there for this user:
/// no removable, network or optical drive, and no fixed one on USB or a card reader
/// (an external disk, unplugged tomorrow). A drive that does not answer is left out.
pub fn inner_drives() -> Vec<(char, u64)> {
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, letter)| letter)
        .filter(|&letter| {
            let root = HSTRING::from(format!("{letter}:\\"));
            // SAFETY: a NUL-terminated root path.
            let kind = unsafe { GetDriveTypeW(&root) };
            kind == DRIVE_FIXED && inside(letter)
        })
        .filter_map(|letter| free_space(&format!("{letter}:\\")))
        .collect()
}

/// Whether the drive's disk sits inside the computer: its bus is not USB, SD or MMC.
fn inside(letter: char) -> bool {
    let volume = HSTRING::from(format!("\\\\.\\{letter}:"));
    // SAFETY: opened with no access rights, only to ask the storage driver; closed below.
    let Ok(handle) = (unsafe {
        CreateFileW(
            &volume,
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }) else {
        return false;
    };
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut descriptor = STORAGE_DEVICE_DESCRIPTOR::default();
    let mut returned = 0u32;
    // SAFETY: both buffers live through the call and their sizes are given; the
    // answer is only the descriptor's fixed head, which is all that is read.
    let asked = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(std::ptr::from_ref(&query).cast::<c_void>()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(std::ptr::from_mut(&mut descriptor).cast::<c_void>()),
            size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32,
            Some(&mut returned),
            None,
        )
    };
    // SAFETY: the handle was opened above and is closed once.
    let _ = unsafe { CloseHandle(handle) };
    asked.is_ok()
        && returned as usize >= size_of::<STORAGE_DEVICE_DESCRIPTOR>()
        && ![BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&descriptor.BusType)
}

/// Apps in dark mode (Settings → Personalization → Colors).
pub fn dark_mode() -> bool {
    sys::reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(0)
}

/// The language of Windows' own interface: reads the ordered preferred UI
/// language list (supports non-LCID locales and MUI fallback order on Windows
/// 10/11), falling back to the single-LCID API if the list cannot be queried.
pub fn system_lang() -> Lang {
    let preferred = preferred_ui_languages();
    if !preferred.is_empty() {
        return Lang::from_locales(preferred);
    }
    // SAFETY: no arguments.
    let id = unsafe { GetUserDefaultUILanguage() };
    let mut name = [0u16; 85];
    // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH (85) long, as the length says.
    let len = unsafe { LCIDToLocaleName(u32::from(id), Some(&mut name), 0) };
    let len = usize::try_from(len)
        .unwrap_or(0)
        .saturating_sub(1)
        .min(name.len());
    Lang::from_locale(&String::from_utf16_lossy(&name[..len]))
}

fn preferred_ui_languages() -> Vec<String> {
    let mut count: u32 = 0;
    let mut len: u32 = 0;
    // SAFETY: passing None asks Windows for the required UTF-16 buffer length.
    let ok = unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut len) }
        .is_ok();
    if !ok || len == 0 || len > 4096 {
        return Vec::new();
    }
    let Ok(cap) = usize::try_from(len) else {
        return Vec::new();
    };
    let mut buf = vec![0u16; cap];
    // SAFETY: `buf` is initialized with `len` UTF-16 code units as requested.
    let ok = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    }
    .is_ok();
    if !ok {
        return Vec::new();
    }
    let used = usize::try_from(len).unwrap_or(0).min(buf.len());
    buf[..used]
        .split(|&ch| ch == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn colorref(c: Color) -> COLORREF {
    let rgb = c.0;
    COLORREF(((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff))
}

/// The title bar in the window's colors: dark on dark, and the ground's color on
/// Windows 11 (earlier Windows keeps its own).
pub fn title_bar(hwnd: HWND, dark: bool, caption: Color, border: Color) {
    const DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);
    const BORDER_COLOR: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(34);
    const CAPTION_COLOR: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(35);
    let on = i32::from(dark);
    let caption = colorref(caption);
    let border = colorref(border);
    // SAFETY: each value is the size the attribute takes; failures leave the default.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DARK_MODE, (&raw const on).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, CAPTION_COLOR, (&raw const caption).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, BORDER_COLOR, (&raw const border).cast(), 4);
    }
}

/// The taskbar button's progress.
pub struct Taskbar(Option<ITaskbarList3>);

impl Taskbar {
    pub fn new() -> Self {
        // SAFETY: COM is initialized on this thread.
        let list = unsafe {
            CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
        }
        .ok();
        let list = list.filter(|l| unsafe { l.HrInit() }.is_ok());
        Self(list)
    }

    /// `Some(share)`, `None` for «working, share unknown», or off.
    pub fn show(&self, hwnd: HWND, progress: Option<Option<f32>>) {
        let Some(list) = &self.0 else { return };
        // SAFETY: plain calls on a live COM object for our own window.
        unsafe {
            let _ = match progress {
                None => list.SetProgressState(hwnd, TBPF_NOPROGRESS),
                Some(None) => list.SetProgressState(hwnd, TBPF_INDETERMINATE),
                Some(Some(v)) => list.SetProgressState(hwnd, TBPF_NORMAL).and_then(|()| {
                    list.SetProgressValue(hwnd, (v.clamp(0.0, 1.0) * 1000.0) as u64, 1000)
                }),
            };
        }
    }
}

impl Taskbar {
    /// A red full bar: the install stopped on an error.
    pub fn error(&self, hwnd: HWND) {
        let Some(list) = &self.0 else { return };
        // SAFETY: plain calls on a live COM object for our own window.
        unsafe {
            let _ = list.SetProgressValue(hwnd, 1, 1);
            let _ = list.SetProgressState(hwnd, TBPF_ERROR);
        }
    }
}

/// The app's icon, `size` pixels square, from the exe's own icon resource (`build.rs`
/// puts src-tauri/icons/icon.ico there, made by scripts/app-icon.mjs): the window's icon
/// and, as pixels, the logo it draws.
pub fn app_icon(size: u32) -> Option<HICON> {
    let size = i32::try_from(size).ok()?;
    // SAFETY: our own module's icon group 1; the handle is owned by the caller.
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let icon = LoadImageW(
            Some(module.into()),
            // MAKEINTRESOURCE(1): the id as the pointer.
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        Some(HICON(icon.0))
    }
}

/// The frame `app_icon_pixels` shrinks from: the icon's largest.
const SOURCE: u32 = 256;

/// The app's icon as premultiplied BGRA pixels, rows from the top, `size` square (at
/// most 256). It is shrunk from the 256 px frame by averaging, so the logo stays sharp
/// at every size and DPI: Windows' own scaling of an icon to a size it lacks is coarse.
pub fn app_icon_pixels(size: u32) -> Option<Vec<u8>> {
    if size == 0 || size > SOURCE {
        return None;
    }
    let icon = app_icon(SOURCE)?;
    let side = SOURCE as i32;
    let mut pixels = vec![0u8; (SOURCE as usize) * (SOURCE as usize) * 4];
    // SAFETY: GetIconInfo hands over two bitmaps, deleted here with the icon; GetDIBits
    // writes at most `SOURCE` rows of `SOURCE` 32-bit pixels, what `pixels` holds.
    let rows = unsafe {
        let mut info = ICONINFO::default();
        let rows = if GetIconInfo(icon, &mut info).is_ok() {
            let screen = GetDC(None);
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: side,
                    biHeight: -side,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let rows = GetDIBits(
                screen,
                info.hbmColor,
                0,
                SOURCE,
                Some(pixels.as_mut_ptr().cast::<c_void>()),
                &mut header,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, screen);
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            rows
        } else {
            0
        };
        let _ = DestroyIcon(icon);
        rows
    };
    if u32::try_from(rows).ok()? != SOURCE {
        return None;
    }
    premultiply(&mut pixels);
    Some(shrink(&pixels, SOURCE, size))
}

/// Premultiplied BGRA `from` pixels square to `to` (no larger): each new pixel is the
/// average of the source area it covers, partly covered pixels by their share.
fn shrink(pixels: &[u8], from: u32, to: u32) -> Vec<u8> {
    let (from, to) = (from as usize, to as usize);
    if to == from {
        return pixels.to_vec();
    }
    // For each new column (and row): the source pixels it covers, with their shares.
    let step = from as f64 / to as f64;
    let spans: Vec<Vec<(usize, f64)>> = (0..to)
        .map(|i| {
            let (start, end) = (i as f64 * step, (i + 1) as f64 * step);
            let mut span = Vec::new();
            let mut at = start.floor() as usize;
            while (at as f64) < end && at < from {
                let share = (end.min(at as f64 + 1.0) - start.max(at as f64)) / step;
                if share > 0.0 {
                    span.push((at, share));
                }
                at += 1;
            }
            span
        })
        .collect();
    // Columns first, into floats, then rows.
    let mut wide = vec![0f64; from * to * 4];
    for y in 0..from {
        for (x, span) in spans.iter().enumerate() {
            for &(sx, share) in span {
                let s = (y * from + sx) * 4;
                let d = (y * to + x) * 4;
                for c in 0..4 {
                    wide[d + c] += f64::from(pixels[s + c]) * share;
                }
            }
        }
    }
    let mut out = vec![0u8; to * to * 4];
    for (y, span) in spans.iter().enumerate() {
        for x in 0..to {
            let mut sum = [0f64; 4];
            for &(sy, share) in span {
                let s = (sy * to + x) * 4;
                for c in 0..4 {
                    sum[c] += wide[s + c] * share;
                }
            }
            let d = (y * to + x) * 4;
            for c in 0..4 {
                out[d + c] = sum[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// BGRA with straight alpha (an icon's) to the premultiplied form Direct2D draws.
fn premultiply(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}

/// The text on the clipboard, at most `limit` UTF-16 units of it, for a paste into a
/// field of ours.
pub fn clipboard_text(hwnd: HWND, limit: usize) -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    let format = u32::from(CF_UNICODETEXT.0);
    // SAFETY: the clipboard is opened for this window and closed on every way out; the
    // memory is read only while locked, within the size Windows gives for it.
    unsafe {
        IsClipboardFormatAvailable(format).ok()?;
        OpenClipboard(Some(hwnd)).ok()?;
        let text = (|| {
            let handle = GetClipboardData(format).ok()?;
            let memory = HGLOBAL(handle.0);
            let units = (GlobalSize(memory) / 2).min(limit);
            let data = GlobalLock(memory).cast::<u16>();
            if data.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(data, units);
            let end = all.iter().position(|&u| u == 0).unwrap_or(units);
            let text = String::from_utf16_lossy(&all[..end]);
            let _ = GlobalUnlock(memory);
            Some(text)
        })();
        let _ = CloseClipboard();
        text
    }
}

/// `secs` since 1970 on this computer's clock.
fn local_time(secs: i64) -> Option<SYSTEMTIME> {
    /// Windows counts from 1601, in tenths of a microsecond.
    const FROM_1601: i64 = 11_644_473_600;
    let ticks = secs.checked_add(FROM_1601)?.checked_mul(10_000_000)?;
    let ticks = u64::try_from(ticks).ok()?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: plain structures of ours, read and written during the calls.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

/// When `secs` since 1970 was, seen from `now`, in the way the language `tag` writes it.
pub fn when(secs: i64, now: i64, tag: &str) -> Option<When> {
    let (then, today) = (local_time(secs)?, local_time(now)?);
    let day = |t: &SYSTEMTIME| {
        crate::help::days(i64::from(t.wYear), i64::from(t.wMonth), i64::from(t.wDay))
    };
    let tag = HSTRING::from(tag);
    let mut text = [0u16; 80];
    let recent = day(&today) - day(&then);
    // SAFETY: the time and the buffer live through the calls.
    let n = unsafe {
        if matches!(recent, 0 | 1) {
            GetTimeFormatEx(&tag, TIME_NOSECONDS, Some(&then), None, Some(&mut text))
        } else {
            let none = PCWSTR::null();
            GetDateFormatEx(
                &tag,
                DATE_SHORTDATE,
                Some(&then),
                none,
                Some(&mut text),
                none,
            )
        }
    };
    let n = usize::try_from(n).ok()?.checked_sub(1)?;
    let text = String::from_utf16_lossy(text.get(..n)?);
    Some(match recent {
        0 => When::Today(text),
        1 => When::Yesterday(text),
        _ => When::Date(text),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_pixels_are_premultiplied() {
        let mut p = vec![255, 128, 0, 128, 10, 20, 30, 255, 200, 200, 200, 0];
        premultiply(&mut p);
        assert_eq!(p, vec![128, 64, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn a_shrunk_icon_averages_what_each_pixel_covers() {
        // 4 x 4 to 2 x 2: each new pixel is the mean of a 2 x 2 block.
        let mut p = Vec::new();
        for y in 0..4u8 {
            for x in 0..4u8 {
                let v = if (x < 2) == (y < 2) { 200 } else { 0 };
                p.extend([v, v / 2, 10 * x, 255 - 60 * y]);
            }
        }
        let s = shrink(&p, 4, 2);
        assert_eq!(s.len(), 2 * 2 * 4);
        assert_eq!(&s[0..4], &[200, 100, 5, 225]);
        assert_eq!(&s[4..8], &[0, 0, 25, 225]);
        assert_eq!(&s[8..12], &[0, 0, 5, 105]);
        // 3 x 3 of one colour to 2 x 2: still that colour, nothing lost at the edges.
        let flat = [40u8, 80, 120, 255].repeat(9);
        assert_eq!(shrink(&flat, 3, 2), [40u8, 80, 120, 255].repeat(4));
        // The same size is a copy.
        assert_eq!(shrink(&flat, 3, 3), flat);
    }
}
