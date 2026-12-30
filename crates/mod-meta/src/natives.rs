//! The native libraries a mod's jar carries and the systems they are for
//! (stage 7): the same rule in the mods catalog, which reads every jar it keeps, and in
//! the launcher, which reads the jars in an installation's mods folder.
//!
//! A mod with native code ships one library per system and processor (`.dll` for
//! Windows, `.dylib` or `.jnilib` for macOS, `.so` for Linux and Android). On ARM,
//! the ELF machine alone is not enough: a desktop Linux ARM `.so` linked against
//! `glibc`, `musl` or X11 fails to load on Android's Bionic linker, and a 32-bit
//! ARM `.so` cannot load in a 64-bit Android process.
//!
//! For non-ARM libraries only the first [`HEAD`] bytes are read. For ARM/AArch64
//! ELFs the program headers, dynamic dependencies (`DT_NEEDED`), interpreter and
//! ABI notes are inspected within strict byte budgets to tell desktop Linux ARM
//! apart from Android Bionic and check `PT_LOAD` 16 KB page alignment. Jars come
//! from anywhere, so everything here takes junk safely without unsafe code.

use std::collections::BTreeSet;
use std::io::{Cursor, Read, Seek, SeekFrom};

/// The bytes of a library's start that [`walk`] reads for quick header detection
/// (large enough for PE COFF headers and universal Mach-O fat_arch tables).
pub const HEAD: usize = 512;
/// Minimum ELF header prefix needed to read class, endianness and `e_machine`.
const ELF_HEAD: usize = 20;

/// Minimum `PT_LOAD` alignment required by Android 15+ 16 KB page-size devices.
const PAGE_16K: u64 = 16 * 1024;

/// The largest jar read at all: a larger one is left unread before its index is parsed.
const MAX_JAR: u64 = 1024 * 1024 * 1024;
/// Entries of one archive looked at; past it the rest is left out.
const MAX_ENTRIES: usize = 100_000;
/// Libraries whose start is read, in one jar and the jars inside it.
const MAX_LIBRARIES: usize = 4096;
/// Largest single ARM ELF read in full for ABI and alignment inspection.
const MAX_ARM_ELF: u64 = 32 * 1024 * 1024;
/// Total ARM ELF bytes read across one jar and its nested jars.
const MAX_ARM_ELF_TOTAL: u64 = 128 * 1024 * 1024;
/// Jars inside: the largest read, how many, all their bytes, how deep.
const MAX_NESTED_SIZE: u64 = 32 * 1024 * 1024;
const MAX_NESTED: usize = 256;
const MAX_NESTED_TOTAL: u64 = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 3;
/// The longest entry name looked at.
const MAX_NAME: usize = 512;

/// Bounds on ELF table walks so crafted files cannot stall scanning.
const MAX_PHDRS: usize = 512;
const MAX_SHDRS: usize = 1024;
const MAX_DYN: usize = 1024;
const MAX_NEEDED: usize = 256;
const MAX_NOTES: usize = 64;
const MAX_CSTR: usize = 256;

const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;

const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_TYPE_ARM64: u32 = 0x0100_000C;

const EM_ARM: u16 = 40;
const EM_X86_64: u16 = 62;
const EM_AARCH64: u16 = 183;

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const PT_NOTE: u32 = 4;

const SHT_STRTAB: u32 = 3;
const SHT_DYNAMIC: u32 = 6;

const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;
const DT_STRTAB: u64 = 5;
const DT_STRSZ: u64 = 10;

const NT_GNU_ABI_TAG: u32 = 1;

/// Allowed manual server-side OS incompatibility override words (`project_incompatible_os`).
pub const OVERRIDE_TARGETS: &[&str] = &[
    "windows",
    "windows-arm64",
    "macos",
    "macos-arm64",
    "macos-x64",
    "linux",
    "linux-arm64",
    "android",
];

/// Android CPU ABI target for matching ARM native libraries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AndroidArch {
    /// 64-bit ARM (`arm64-v8a` / `aarch64`).
    Arm64,
    /// 32-bit ARM (`armeabi-v7a` / `arm`).
    Arm32,
}

impl AndroidArch {
    /// The Android architecture to match on this build.
    pub fn current() -> Self {
        #[cfg(target_arch = "arm")]
        {
            Self::Arm32
        }
        #[cfg(not(target_arch = "arm"))]
        {
            Self::Arm64
        }
    }
}

/// The OS and CPU architecture a launcher is running on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostTarget {
    WindowsX64,
    WindowsArm64,
    MacosArm64,
    MacosX64,
    LinuxX64,
    LinuxArm64,
    AndroidArm64,
    AndroidArm32,
}

impl HostTarget {
    /// The host target compiled into this binary.
    pub fn current() -> Self {
        #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
        {
            Self::WindowsArm64
        }
        #[cfg(all(target_os = "windows", not(target_arch = "aarch64")))]
        {
            Self::WindowsX64
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            Self::MacosArm64
        }
        #[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
        {
            Self::MacosX64
        }
        #[cfg(all(target_os = "android", target_arch = "arm"))]
        {
            Self::AndroidArm32
        }
        #[cfg(all(target_os = "android", not(target_arch = "arm")))]
        {
            Self::AndroidArm64
        }
        #[cfg(all(
            not(any(target_os = "windows", target_os = "macos", target_os = "android")),
            target_arch = "aarch64"
        ))]
        {
            Self::LinuxArm64
        }
        #[cfg(all(
            not(any(target_os = "windows", target_os = "macos", target_os = "android")),
            not(target_arch = "aarch64")
        ))]
        {
            Self::LinuxX64
        }
    }

    /// Its fixed word (`windows-x64`, `macos-arm64`, etc.).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WindowsX64 => "windows-x64",
            Self::WindowsArm64 => "windows-arm64",
            Self::MacosArm64 => "macos-arm64",
            Self::MacosX64 => "macos-x64",
            Self::LinuxX64 => "linux-x64",
            Self::LinuxArm64 => "linux-arm64",
            Self::AndroidArm64 => "android-arm64",
            Self::AndroidArm32 => "android-arm32",
        }
    }

    /// Coarse OS family (`windows`, `macos`, `linux`, `android`).
    pub fn os_family(self) -> &'static str {
        match self {
            Self::WindowsX64 | Self::WindowsArm64 => "windows",
            Self::MacosArm64 | Self::MacosX64 => "macos",
            Self::LinuxX64 | Self::LinuxArm64 => "linux",
            Self::AndroidArm64 | Self::AndroidArm32 => "android",
        }
    }

    pub fn is_android(self) -> bool {
        matches!(self, Self::AndroidArm64 | Self::AndroidArm32)
    }

    /// Whether a server-side override word (`OVERRIDE_TARGETS`) applies to this host.
    pub fn matches_override(self, tag: &str) -> bool {
        match tag {
            "windows" => matches!(self, Self::WindowsX64 | Self::WindowsArm64),
            "windows-arm64" => self == Self::WindowsArm64,
            "macos" => matches!(self, Self::MacosArm64 | Self::MacosX64),
            "macos-arm64" => self == Self::MacosArm64,
            "macos-x64" => self == Self::MacosX64,
            "linux" => matches!(self, Self::LinuxX64 | Self::LinuxArm64),
            "linux-arm64" => self == Self::LinuxArm64,
            "android" => self.is_android(),
            _ => false,
        }
    }
}

/// Compatibility verdict for a mod's native libraries on a [`HostTarget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeCompat {
    /// No native libraries, or at least one library matches the host.
    Compatible,
    /// Native libraries exist and none match the host (or a server override applies).
    /// `strong` is true on Android, when the libraries for the host's OS are all for
    /// another processor and the mod needs one everywhere (only `macos-x64`, or
    /// every desktop system's, on Apple Silicon), or when a manual
    /// server override matched. Libraries for other systems alone say nothing: a mod
    /// often needs them only there (CraftPresence's Discord link, which Windows
    /// makes without one).
    Incompatible {
        platforms: Vec<&'static str>,
        strong: bool,
    },
}

/// Whom a native library is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Platform {
    /// 64-bit x86 Windows PE (`IMAGE_FILE_MACHINE_AMD64`).
    WindowsX64,
    /// 64-bit ARM Windows PE (`IMAGE_FILE_MACHINE_ARM64`).
    WindowsArm64,
    /// Legacy `"windows"` or PE with another/short machine header.
    Windows,
    /// 64-bit Apple Silicon macOS Mach-O (`CPU_TYPE_ARM64`).
    MacosArm64,
    /// 64-bit Intel macOS Mach-O (`CPU_TYPE_X86_64`).
    MacosX64,
    /// Legacy `"macos"` or Mach-O with another/short CPU header.
    Macos,
    /// 64-bit x86 Linux ELF (`EM_X86_64`).
    LinuxX64,
    /// Legacy `"linux"` or non-ARM/non-x86_64 Linux ELF.
    Linux,
    /// Desktop Linux on 64-bit ARM (glibc, musl, X11, desktop GL).
    LinuxArm64,
    /// Desktop Linux on 32-bit ARM (glibc, musl, X11, desktop GL).
    LinuxArm32,
    /// Android-compatible 64-bit ARM ELF (`arm64-v8a`).
    AndroidArm64,
    /// Android-compatible 32-bit ARM ELF (`armeabi-v7a`).
    AndroidArm32,
    /// Legacy `"arm"` word stored before ABI inspection (`NATIVES_RULES < 2`).
    Arm,
}

impl Platform {
    /// Its fixed word, as the catalog stores it and the launcher reads it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WindowsX64 => "windows-x64",
            Self::WindowsArm64 => "windows-arm64",
            Self::Windows => "windows",
            Self::MacosArm64 => "macos-arm64",
            Self::MacosX64 => "macos-x64",
            Self::Macos => "macos",
            Self::LinuxX64 => "linux-x64",
            Self::Linux => "linux",
            Self::LinuxArm64 => "linux-arm64",
            Self::LinuxArm32 => "linux-arm32",
            Self::AndroidArm64 => "android-arm64",
            Self::AndroidArm32 => "android-arm32",
            Self::Arm => "arm",
        }
    }

    /// The platform of a word [`Self::as_str`] gave; any other word is none.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "windows-x64" => Some(Self::WindowsX64),
            "windows-arm64" => Some(Self::WindowsArm64),
            "windows" => Some(Self::Windows),
            "macos-arm64" => Some(Self::MacosArm64),
            "macos-x64" => Some(Self::MacosX64),
            "macos" => Some(Self::Macos),
            "linux-x64" => Some(Self::LinuxX64),
            "linux" => Some(Self::Linux),
            "linux-arm64" => Some(Self::LinuxArm64),
            "linux-arm32" => Some(Self::LinuxArm32),
            "android-arm64" => Some(Self::AndroidArm64),
            "android-arm32" => Some(Self::AndroidArm32),
            "arm" => Some(Self::Arm),
            _ => None,
        }
    }

    /// Whether a library for this platform can load on the given Android ABI.
    pub fn supports_android(self, arch: AndroidArch) -> bool {
        match self {
            Self::Arm => true,
            Self::AndroidArm64 => arch == AndroidArch::Arm64,
            Self::AndroidArm32 => arch == AndroidArch::Arm32,
            Self::WindowsX64
            | Self::WindowsArm64
            | Self::Windows
            | Self::MacosArm64
            | Self::MacosX64
            | Self::Macos
            | Self::LinuxX64
            | Self::Linux
            | Self::LinuxArm64
            | Self::LinuxArm32 => false,
        }
    }

    /// Whether a library for this platform can load on `host`.
    /// Legacy coarse words (`windows`, `macos`, `linux`, `arm`) match their whole OS
    /// family so older cached catalog rows never trigger false warnings during rollout.
    pub fn supports(self, host: HostTarget) -> bool {
        matches!(
            (self, host),
            (Self::WindowsX64, HostTarget::WindowsX64)
                | (Self::WindowsArm64, HostTarget::WindowsArm64)
                | (
                    Self::Windows,
                    HostTarget::WindowsX64 | HostTarget::WindowsArm64
                )
                | (Self::MacosArm64, HostTarget::MacosArm64)
                | (Self::MacosX64, HostTarget::MacosX64)
                | (Self::Macos, HostTarget::MacosArm64 | HostTarget::MacosX64)
                | (Self::LinuxX64, HostTarget::LinuxX64)
                | (Self::LinuxArm64, HostTarget::LinuxArm64)
                | (Self::Linux, HostTarget::LinuxX64 | HostTarget::LinuxArm64)
                | (Self::AndroidArm64, HostTarget::AndroidArm64)
                | (Self::AndroidArm32, HostTarget::AndroidArm32)
                | (
                    Self::Arm,
                    HostTarget::AndroidArm64 | HostTarget::AndroidArm32
                )
        )
    }

    /// Coarse OS family (`windows`, `macos`, `linux`, `android`).
    pub fn os_family(self) -> &'static str {
        match self {
            Self::WindowsX64 | Self::WindowsArm64 | Self::Windows => "windows",
            Self::MacosArm64 | Self::MacosX64 | Self::Macos => "macos",
            Self::LinuxX64 | Self::Linux | Self::LinuxArm64 | Self::LinuxArm32 => "linux",
            Self::AndroidArm64 | Self::AndroidArm32 | Self::Arm => "android",
        }
    }

    /// The user-facing desktop platform word (`windows`, `macos`, `linux`) for `pcOnly`.
    pub fn pc_display(self) -> Option<&'static str> {
        match self {
            Self::WindowsX64 | Self::WindowsArm64 | Self::Windows => Some("windows"),
            Self::MacosArm64 | Self::MacosX64 | Self::Macos => Some("macos"),
            Self::LinuxX64 | Self::Linux | Self::LinuxArm64 | Self::LinuxArm32 => Some("linux"),
            Self::AndroidArm64 | Self::AndroidArm32 | Self::Arm => None,
        }
    }
}

/// Whether an entry is named like a native library, so its [`HEAD`] is worth reading:
/// `.dll`, `.dylib`, `.jnilib`, `.so` or a versioned `.so.1`. The name may be a path.
pub fn is_library_name(name: &str) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if file.len() > 255 {
        return false;
    }
    let lower = file.to_ascii_lowercase();
    if [".dll", ".dylib", ".jnilib", ".so"]
        .iter()
        .any(|end| lower.ends_with(end) && lower.len() > end.len())
    {
        return true;
    }
    // libfoo.so.1, libfoo.so.1.2.3
    match lower.find(".so.") {
        Some(at) if at > 0 => lower[at + 4..].split('.').all(|part| {
            !part.is_empty() && part.len() <= 6 && part.bytes().all(|b| b.is_ascii_digit())
        }),
        _ => false,
    }
}

/// Result of inspecting a native library's bytes (universal Mach-O can hold multiple slices).
#[derive(Debug, Clone, PartialEq, Eq)]
struct LibraryScan {
    platforms: Vec<Platform>,
    /// True when an Android 64-bit ARM ELF has a `PT_LOAD` segment aligned below 16 KB.
    align_4k: bool,
}

impl LibraryScan {
    fn one(platform: Platform, align_4k: bool) -> Self {
        Self {
            platforms: vec![platform],
            align_4k,
        }
    }
}

/// Whom a library is for, by its header or full ELF bytes: a Windows PE (`MZ`), a
/// Mach-O (thin in either byte order, or universal), or an ELF by its machine and
/// (when full bytes are passed) dynamic ABI. Returns the first platform found for
/// universal binaries; use [`Natives::entry`] to record every slice of a universal binary.
pub fn platform_of(bytes: &[u8]) -> Option<Platform> {
    inspect_library(bytes).and_then(|scan| scan.platforms.into_iter().next())
}

fn inspect_library(bytes: &[u8]) -> Option<LibraryScan> {
    if bytes.starts_with(b"MZ") {
        return Some(LibraryScan::one(inspect_pe(bytes), false));
    }
    let magic = bytes.get(..4)?;
    // 32- and 64-bit thin Mach-O in both byte orders.
    if let Some(le) = match magic {
        [0xFE, 0xED, 0xFA, 0xCE] | [0xFE, 0xED, 0xFA, 0xCF] => Some(false),
        [0xCE, 0xFA, 0xED, 0xFE] | [0xCF, 0xFA, 0xED, 0xFE] => Some(true),
        _ => None,
    } {
        let platform = read_u32(bytes, 4, le).map_or(Platform::Macos, macho_cpu_platform);
        return Some(LibraryScan::one(platform, false));
    }
    // Universal Mach-O (32-bit `fat_arch` = 20B stride, 64-bit `fat_arch_64` = 32B stride).
    // Starts like a Java class: told apart by the slice count where a class has its version (45+).
    if let Some(stride) = match magic {
        [0xCA, 0xFE, 0xBA, 0xBE] => Some(20usize),
        [0xCA, 0xFE, 0xBA, 0xBF] => Some(32usize),
        _ => None,
    } {
        let parts = read_u32(bytes, 4, false)?;
        if !(1..=8).contains(&parts) {
            return None;
        }
        let mut platforms = Vec::new();
        for i in 0..parts as usize {
            let off = 8 + i * stride;
            let Some(cpu) = read_u32(bytes, off, false) else {
                break;
            };
            let p = macho_cpu_platform(cpu);
            if !platforms.contains(&p) {
                platforms.push(p);
            }
        }
        if platforms.is_empty() {
            platforms.push(Platform::Macos);
        }
        return Some(LibraryScan {
            platforms,
            align_4k: false,
        });
    }
    if magic == [0x7F, b'E', b'L', b'F'] && bytes.len() >= ELF_HEAD {
        return inspect_elf(bytes);
    }
    None
}

fn inspect_pe(bytes: &[u8]) -> Platform {
    let Some(pe_off) = read_u32(bytes, 0x3C, true).and_then(|v| usize::try_from(v).ok()) else {
        return Platform::Windows;
    };
    if bytes.get(pe_off..pe_off + 4) != Some(b"PE\0\0") {
        return Platform::Windows;
    }
    match read_u16(bytes, pe_off + 4, true) {
        Some(IMAGE_FILE_MACHINE_AMD64) => Platform::WindowsX64,
        Some(IMAGE_FILE_MACHINE_ARM64) => Platform::WindowsArm64,
        _ => Platform::Windows,
    }
}

fn macho_cpu_platform(cpu: u32) -> Platform {
    match cpu {
        CPU_TYPE_ARM64 => Platform::MacosArm64,
        CPU_TYPE_X86_64 => Platform::MacosX64,
        _ => Platform::Macos,
    }
}

fn elf_machine(head: &[u8]) -> Option<(u8, bool, u16)> {
    if head.len() < ELF_HEAD || &head[..4] != b"\x7FELF" {
        return None;
    }
    let class = head[4];
    let le = match head[5] {
        1 => true,
        2 => false,
        _ => return None,
    };
    let machine = read_u16(head, 18, le)?;
    Some((class, le, machine))
}

fn is_arm_elf_head(head: &[u8]) -> bool {
    matches!(elf_machine(head), Some((_, _, EM_ARM | EM_AARCH64)))
}

#[derive(Debug, Clone, Copy)]
struct LoadSeg {
    vaddr: u64,
    offset: u64,
    filesz: u64,
}

fn inspect_elf(bytes: &[u8]) -> Option<LibraryScan> {
    let (class, le, machine) = elf_machine(bytes)?;
    let is_arm64 = match machine {
        EM_AARCH64 => true,
        EM_ARM => false,
        EM_X86_64 => return Some(LibraryScan::one(Platform::LinuxX64, false)),
        _ => return Some(LibraryScan::one(Platform::Linux, false)),
    };
    let is_64 = match class {
        1 => false,
        2 => true,
        _ => {
            // Unrecognized ELF class on a header-only or truncated snippet: fall back
            // to the architecture implied by e_machine.
            return Some(LibraryScan::one(
                if is_arm64 {
                    Platform::AndroidArm64
                } else {
                    Platform::AndroidArm32
                },
                false,
            ));
        }
    };
    let header_len = if is_64 { 64 } else { 52 };
    if bytes.len() < header_len {
        return Some(LibraryScan::one(
            if is_arm64 {
                Platform::AndroidArm64
            } else {
                Platform::AndroidArm32
            },
            false,
        ));
    }

    let (phoff, shoff, phentsize, phnum, shentsize, shnum) = if is_64 {
        (
            read_u64(bytes, 32, le)?,
            read_u64(bytes, 40, le)?,
            usize::from(read_u16(bytes, 54, le)?),
            usize::from(read_u16(bytes, 56, le)?),
            usize::from(read_u16(bytes, 58, le)?),
            usize::from(read_u16(bytes, 60, le)?),
        )
    } else {
        (
            u64::from(read_u32(bytes, 28, le)?),
            u64::from(read_u32(bytes, 32, le)?),
            usize::from(read_u16(bytes, 42, le)?),
            usize::from(read_u16(bytes, 44, le)?),
            usize::from(read_u16(bytes, 46, le)?),
            usize::from(read_u16(bytes, 48, le)?),
        )
    };

    let min_phent = if is_64 { 56 } else { 32 };
    let mut loads = Vec::new();
    let mut dynamic_seg: Option<(usize, usize)> = None;
    let mut align_4k = false;
    let mut desktop_needed = false;
    let mut desktop_marker = false;
    let mut android_marker = false;
    let mut plain_libc = false;

    if phoff > 0 && phentsize >= min_phent && phnum > 0 {
        for i in 0..phnum.min(MAX_PHDRS) {
            let Some(off) = phoff
                .checked_add((i as u64).saturating_mul(phentsize as u64))
                .and_then(|v| usize::try_from(v).ok())
            else {
                break;
            };
            let Some(ph) = bytes.get(off..off.saturating_add(min_phent)) else {
                break;
            };
            let (p_type, p_offset, p_vaddr, p_filesz, p_align) = if is_64 {
                (
                    read_u32(ph, 0, le)?,
                    read_u64(ph, 8, le)?,
                    read_u64(ph, 16, le)?,
                    read_u64(ph, 32, le)?,
                    read_u64(ph, 48, le)?,
                )
            } else {
                (
                    read_u32(ph, 0, le)?,
                    u64::from(read_u32(ph, 4, le)?),
                    u64::from(read_u32(ph, 8, le)?),
                    u64::from(read_u32(ph, 16, le)?),
                    u64::from(read_u32(ph, 28, le)?),
                )
            };

            match p_type {
                PT_LOAD => {
                    if is_arm64 && p_align > 0 && p_align < PAGE_16K {
                        align_4k = true;
                    }
                    loads.push(LoadSeg {
                        vaddr: p_vaddr,
                        offset: p_offset,
                        filesz: p_filesz,
                    });
                }
                PT_DYNAMIC => {
                    if let (Ok(o), Ok(sz)) = (usize::try_from(p_offset), usize::try_from(p_filesz))
                    {
                        dynamic_seg = Some((o, sz));
                    }
                }
                PT_INTERP => {
                    if let Some(interp) =
                        slice_range(bytes, p_offset, p_filesz).and_then(|s| read_cstr(s, 0))
                    {
                        if is_desktop_interp(interp) {
                            desktop_needed = true;
                        } else if interp.contains("/system/bin/linker") {
                            android_marker = true;
                        }
                    }
                }
                PT_NOTE => {
                    if let Some(note_bytes) = slice_range(bytes, p_offset, p_filesz) {
                        inspect_notes(note_bytes, le, &mut android_marker, &mut desktop_marker);
                    }
                }
                _ => {}
            }
        }
    }

    // Inspect DT_NEEDED entries from PT_DYNAMIC (preferring PT_LOAD vaddr->offset
    // translation for stripped ELFs, falling back to section headers when needed).
    let (dyn_slice, fallback_strtab) = match dynamic_seg.and_then(|(o, sz)| {
        bytes
            .get(o..o.saturating_add(sz).min(bytes.len()))
            .filter(|s| !s.is_empty())
    }) {
        Some(slice) => (
            Some(slice),
            find_section_dynstr(bytes, is_64, le, shoff, shentsize, shnum),
        ),
        None => find_section_dynamic(bytes, is_64, le, shoff, shentsize, shnum),
    };

    if let Some(dyn_bytes) = dyn_slice {
        inspect_dynamic(
            bytes,
            dyn_bytes,
            is_64,
            le,
            &loads,
            fallback_strtab,
            &mut desktop_needed,
            &mut android_marker,
            &mut plain_libc,
        );
    }

    // musl names its one library `libc.so`, as Android does. A build for Android shows
    // itself otherwise too: by the NDK's note, or by `libdl.so` and `libm.so`, which musl
    // does not have.
    let musl = plain_libc && !android_marker;
    let is_desktop = desktop_needed || musl || (desktop_marker && !android_marker);
    let platform = match (is_arm64, is_desktop) {
        (true, true) => Platform::LinuxArm64,
        (false, true) => Platform::LinuxArm32,
        (true, false) => Platform::AndroidArm64,
        (false, false) => Platform::AndroidArm32,
    };

    Some(LibraryScan::one(
        platform,
        platform == Platform::AndroidArm64 && align_4k,
    ))
}

fn inspect_notes(notes: &[u8], le: bool, android_marker: &mut bool, desktop_marker: &mut bool) {
    let mut pos = 0usize;
    for _ in 0..MAX_NOTES {
        if pos.saturating_add(12) > notes.len() {
            break;
        }
        let Some(namesz) = read_u32(notes, pos, le).map(|n| n as usize) else {
            break;
        };
        let Some(descsz) = read_u32(notes, pos + 4, le).map(|n| n as usize) else {
            break;
        };
        let Some(note_type) = read_u32(notes, pos + 8, le) else {
            break;
        };
        let name_start = pos + 12;
        let Some(name_end) = name_start.checked_add(namesz) else {
            break;
        };
        let Some(name) = notes.get(name_start..name_end) else {
            break;
        };
        if name == b"Android\0" || name == b"Android" {
            *android_marker = true;
        } else if (name == b"GNU\0" || name == b"GNU") && note_type == NT_GNU_ABI_TAG {
            // Only NT_GNU_ABI_TAG (1) indicates GNU/Linux ABI; Android NDK binaries
            // routinely carry NT_GNU_BUILD_ID (3).
            *desktop_marker = true;
        }
        let next = align4(name_end)
            .and_then(|v| v.checked_add(descsz))
            .and_then(align4);
        match next {
            Some(n) if n > pos && n <= notes.len() => pos = n,
            _ => break,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn inspect_dynamic(
    elf: &[u8],
    dyn_bytes: &[u8],
    is_64: bool,
    le: bool,
    loads: &[LoadSeg],
    fallback_strtab: Option<&[u8]>,
    desktop_needed: &mut bool,
    android_marker: &mut bool,
    plain_libc: &mut bool,
) {
    let entry_size = if is_64 { 16 } else { 8 };
    let mut needed = Vec::new();
    let mut strtab_vaddr: Option<u64> = None;
    let mut strtab_size: Option<u64> = None;

    for i in 0..(dyn_bytes.len() / entry_size).min(MAX_DYN) {
        let off = i * entry_size;
        let (tag, val) = if is_64 {
            let (Some(t), Some(v)) = (
                read_u64(dyn_bytes, off, le),
                read_u64(dyn_bytes, off + 8, le),
            ) else {
                break;
            };
            (t, v)
        } else {
            let (Some(t), Some(v)) = (
                read_u32(dyn_bytes, off, le),
                read_u32(dyn_bytes, off + 4, le),
            ) else {
                break;
            };
            (u64::from(t), u64::from(v))
        };
        match tag {
            DT_NULL => break,
            DT_NEEDED => {
                if needed.len() < MAX_NEEDED {
                    needed.push(val);
                }
            }
            DT_STRTAB => strtab_vaddr = Some(val),
            DT_STRSZ => strtab_size = Some(val),
            _ => {}
        }
    }

    if needed.is_empty() {
        return;
    }

    let strtab = strtab_vaddr
        .and_then(|vaddr| vaddr_to_offset(loads, vaddr))
        .and_then(|file_off| {
            let start = usize::try_from(file_off).ok()?;
            if start >= elf.len() {
                return None;
            }
            let end = strtab_size
                .and_then(|sz| usize::try_from(sz).ok())
                .and_then(|sz| start.checked_add(sz))
                .map(|e| e.min(elf.len()))
                .unwrap_or(elf.len());
            elf.get(start..end)
        })
        .or(fallback_strtab);

    let Some(strtab) = strtab else {
        return;
    };

    for off in needed {
        let Ok(off) = usize::try_from(off) else {
            continue;
        };
        let Some(soname) = read_cstr(strtab, off) else {
            continue;
        };
        if is_desktop_linux_soname(soname) {
            *desktop_needed = true;
        } else if soname == "libc.so" {
            *plain_libc = true;
        } else if is_android_soname(soname) {
            *android_marker = true;
        }
    }
}

fn find_section_dynamic(
    elf: &[u8],
    is_64: bool,
    le: bool,
    shoff: u64,
    shentsize: usize,
    shnum: usize,
) -> (Option<&[u8]>, Option<&[u8]>) {
    let min_shent = if is_64 { 64 } else { 40 };
    if shoff == 0 || shentsize < min_shent || shnum == 0 {
        return (None, None);
    }
    for i in 0..shnum.min(MAX_SHDRS) {
        let Some((sh_type, sh_offset, sh_size, sh_link)) =
            read_shdr(elf, is_64, le, shoff, shentsize, i)
        else {
            break;
        };
        if sh_type == SHT_DYNAMIC {
            let dyn_slice = slice_range(elf, sh_offset, sh_size);
            let strtab = read_shdr(elf, is_64, le, shoff, shentsize, sh_link as usize)
                .filter(|(t, _, _, _)| *t == SHT_STRTAB)
                .and_then(|(_, o, sz, _)| slice_range(elf, o, sz));
            return (dyn_slice, strtab);
        }
    }
    (None, None)
}

fn find_section_dynstr(
    elf: &[u8],
    is_64: bool,
    le: bool,
    shoff: u64,
    shentsize: usize,
    shnum: usize,
) -> Option<&[u8]> {
    find_section_dynamic(elf, is_64, le, shoff, shentsize, shnum).1
}

fn read_shdr(
    elf: &[u8],
    is_64: bool,
    le: bool,
    shoff: u64,
    shentsize: usize,
    index: usize,
) -> Option<(u32, u64, u64, u32)> {
    let min_shent = if is_64 { 64 } else { 40 };
    let off = shoff
        .checked_add((index as u64).checked_mul(shentsize as u64)?)
        .and_then(|v| usize::try_from(v).ok())?;
    let sh = elf.get(off..off.checked_add(min_shent)?)?;
    if is_64 {
        Some((
            read_u32(sh, 4, le)?,
            read_u64(sh, 24, le)?,
            read_u64(sh, 32, le)?,
            read_u32(sh, 40, le)?,
        ))
    } else {
        Some((
            read_u32(sh, 4, le)?,
            u64::from(read_u32(sh, 16, le)?),
            u64::from(read_u32(sh, 20, le)?),
            read_u32(sh, 24, le)?,
        ))
    }
}

fn vaddr_to_offset(loads: &[LoadSeg], vaddr: u64) -> Option<u64> {
    for seg in loads {
        let end = seg.vaddr.checked_add(seg.filesz)?;
        if vaddr >= seg.vaddr && vaddr < end {
            return seg.offset.checked_add(vaddr - seg.vaddr);
        }
    }
    None
}

fn slice_range(bytes: &[u8], offset: u64, len: u64) -> Option<&[u8]> {
    let start = usize::try_from(offset).ok()?;
    let size = usize::try_from(len).ok()?;
    let end = start.checked_add(size)?;
    bytes.get(start..end)
}

fn read_cstr(bytes: &[u8], start: usize) -> Option<&str> {
    let tail = bytes.get(start..)?;
    let limit = tail.len().min(MAX_CSTR);
    let end = tail[..limit].iter().position(|&b| b == 0).unwrap_or(limit);
    std::str::from_utf8(&tail[..end]).ok()
}

fn is_desktop_interp(interp: &str) -> bool {
    interp.contains("ld-linux") || interp.contains("ld-musl")
}

fn is_desktop_linux_soname(soname: &str) -> bool {
    let base = soname.rsplit('/').next().unwrap_or(soname);
    // Any numbered C library is a computer's: glibc's 6, FreeBSD's 7.
    if base.starts_with("libc.so.") {
        return true;
    }
    if matches!(
        base,
        "libm.so.6"
            | "libdl.so.2"
            | "libpthread.so.0"
            | "librt.so.1"
            | "libresolv.so.2"
            | "libutil.so.1"
            | "libcrypt.so.1"
            | "libanl.so.1"
            | "libstdc++.so.6"
            | "libgcc_s.so.1"
            | "ld-linux-aarch64.so.1"
            | "ld-linux-armhf.so.3"
            | "ld-linux.so.3"
            | "libGL.so.1"
            | "libGLX.so.0"
            | "libGLU.so.1"
            | "libasound.so.2"
            | "libpulse.so.0"
            | "libdbus-1.so.3"
    ) {
        return true;
    }
    [
        "ld-musl-",
        "libX11.so",
        "libXext.so",
        "libXrandr.so",
        "libXcursor.so",
        "libXi.so",
        "libXxf86vm.so",
        "libxcb.so",
        "libwayland-client.so",
        "libgtk-",
        "libgdk-",
    ]
    .iter()
    .any(|prefix| base.starts_with(prefix))
}

fn is_android_soname(soname: &str) -> bool {
    let base = soname.rsplit('/').next().unwrap_or(soname);
    matches!(
        base,
        "libm.so"
            | "libdl.so"
            | "liblog.so"
            | "libandroid.so"
            | "libc++_shared.so"
            | "libOpenSLES.so"
            | "libaaudio.so"
            | "libGLESv2.so"
            | "libGLESv3.so"
            | "libEGL.so"
            | "libjnigraphics.so"
            | "libmediandk.so"
            | "libcamera2ndk.so"
    )
}

fn align4(v: usize) -> Option<usize> {
    v.checked_add(3).map(|n| n & !3)
}

fn read_u16(bytes: &[u8], off: usize, le: bool) -> Option<u16> {
    let b: [u8; 2] = bytes.get(off..off + 2)?.try_into().ok()?;
    Some(if le {
        u16::from_le_bytes(b)
    } else {
        u16::from_be_bytes(b)
    })
}

fn read_u32(bytes: &[u8], off: usize, le: bool) -> Option<u32> {
    let b: [u8; 4] = bytes.get(off..off + 4)?.try_into().ok()?;
    Some(if le {
        u32::from_le_bytes(b)
    } else {
        u32::from_be_bytes(b)
    })
}

fn read_u64(bytes: &[u8], off: usize, le: bool) -> Option<u64> {
    let b: [u8; 8] = bytes.get(off..off + 8)?.try_into().ok()?;
    Some(if le {
        u64::from_le_bytes(b)
    } else {
        u64::from_be_bytes(b)
    })
}

/// The platforms of the native libraries found in a jar, plus Android alignment metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Natives {
    platforms: BTreeSet<Platform>,
    align_4k: bool,
}

impl Natives {
    /// Notes an entry: its name and its header (or full ELF bytes for ARM `.so` files).
    /// An entry not named like a library, or whose bytes are no library, adds nothing.
    pub fn entry(&mut self, name: &str, bytes: &[u8]) {
        if is_library_name(name)
            && let Some(scan) = inspect_library(bytes)
        {
            for platform in scan.platforms {
                self.platforms.insert(platform);
            }
            self.align_4k |= scan.align_4k;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.platforms.is_empty()
    }

    pub fn has(&self, platform: Platform) -> bool {
        self.platforms.contains(&platform)
    }

    /// True when at least one Android 64-bit ARM library had a `PT_LOAD` segment with
    /// `p_align < 16384` (compatibility warning on Android 15+ 16 KB page-size devices).
    pub fn align_4k(&self) -> bool {
        self.align_4k
    }

    /// Whether this jar's native libraries can load on the given Android ABI (or it has
    /// no native libraries at all).
    pub fn supports_android(&self, arch: AndroidArch) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|p| p.supports_android(arch))
    }

    /// Whether this jar's native libraries can load on `host` (or it has no native
    /// libraries at all).
    pub fn supports(&self, host: HostTarget) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|p| p.supports(host))
    }

    /// Compatibility verdict for `host` based solely on the libraries inside the jar.
    pub fn compatibility(&self, host: HostTarget) -> NativeCompat {
        if self.supports(host) {
            return NativeCompat::Compatible;
        }
        let host_family = host.os_family();
        let same_os_wrong_arch = self.platforms.iter().any(|p| p.os_family() == host_family);
        if host.is_android() {
            let mut platforms = self.pc_only_words();
            for p in &self.platforms {
                if p.os_family() == "android" {
                    let word = p.as_str();
                    if !platforms.contains(&word) {
                        platforms.push(word);
                    }
                }
            }
            return NativeCompat::Incompatible {
                platforms,
                strong: true,
            };
        }
        // Wrong-processor libraries count when the mod plainly needs one on every
        // system: all of them for this one, or some for each desktop system.
        let desktop: BTreeSet<&str> = self
            .platforms
            .iter()
            .filter_map(|p| p.pc_display())
            .collect();
        let strong = same_os_wrong_arch
            && (self.platforms.iter().all(|p| p.os_family() == host_family)
                || ["windows", "macos", "linux"]
                    .iter()
                    .all(|f| desktop.contains(f)));
        let platforms = self.display_platforms_for_host(host, same_os_wrong_arch);
        NativeCompat::Incompatible { platforms, strong }
    }

    /// Compatibility verdict for `host`, also applying server-side manual OS
    /// incompatibility overrides (`project_incompatible_os`).
    pub fn compatibility_with_overrides(
        &self,
        host: HostTarget,
        overrides: &[&str],
    ) -> NativeCompat {
        if overrides.iter().any(|tag| host.matches_override(tag)) {
            let host_family = host.os_family();
            let same_os_wrong_arch = self
                .platforms
                .iter()
                .any(|p| p.os_family() == host_family && !p.supports(host));
            let platforms = self.display_platforms_for_host(host, same_os_wrong_arch);
            return NativeCompat::Incompatible {
                platforms,
                strong: true,
            };
        }
        self.compatibility(host)
    }

    /// Formats the available platforms for an incompatibility notice on `host`:
    /// preserves exact arch tags for `host`'s OS family when only another arch of the
    /// same OS is shipped (e.g. `macos-x64` on Apple Silicon), while folding other
    /// desktop OSes into coarse names (`windows`, `macos`, `linux`).
    fn display_platforms_for_host(
        &self,
        host: HostTarget,
        keep_host_family_arch: bool,
    ) -> Vec<&'static str> {
        let host_family = host.os_family();
        let mut out = Vec::new();
        for p in &self.platforms {
            let word = if keep_host_family_arch && p.os_family() == host_family {
                Some(p.as_str())
            } else {
                p.pc_display().or_else(|| {
                    (p.os_family() == "android" && !host.is_android()).then_some("android")
                })
            };
            if let Some(w) = word
                && !out.contains(&w)
            {
                out.push(w);
            }
        }
        out
    }

    /// Native libraries, and none compatible with `arch`: the mod will not start there.
    pub fn computers_only_for(&self, arch: AndroidArch) -> bool {
        !self.supports_android(arch)
    }

    /// Native libraries, and none for the current Android target architecture.
    pub fn computers_only(&self) -> bool {
        self.computers_only_for(AndroidArch::current())
    }

    /// Desktop platform words (`windows`, `macos`, `linux`) for `pcOnly` display, folding
    /// `linux-arm64` and `linux-arm32` into `"linux"` for backward compatibility.
    pub fn pc_only_words(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        for p in &self.platforms {
            if let Some(word) = p.pc_display()
                && !out.contains(&word)
            {
                out.push(word);
            }
        }
        out
    }

    /// Android-compatible ABI words present in this jar (`android-arm64`, `android-arm32`).
    pub fn android_arch_words(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.platforms.contains(&Platform::AndroidArm64) {
            out.push("android-arm64");
        }
        if self.platforms.contains(&Platform::AndroidArm32) {
            out.push("android-arm32");
        }
        out
    }

    /// The platforms and metadata words found, in a fixed order, as stored in the catalog.
    pub fn words(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self.platforms.iter().map(|p| p.as_str()).collect();
        if self.align_4k {
            out.push("align-4k");
        }
        out
    }

    /// The platforms of the words a store kept; unknown words are left out.
    pub fn from_words<'a>(words: impl IntoIterator<Item = &'a str>) -> Self {
        let mut out = Self::default();
        for word in words {
            if word == "align-4k" {
                out.align_4k = true;
            } else if let Some(platform) = Platform::parse(word) {
                out.platforms.insert(platform);
            }
        }
        out
    }
}

/// The native libraries in a jar and the jars inside it. One that is no archive, or
/// is larger than [`MAX_JAR`], carries none.
pub fn natives<R: Read + Seek>(mut jar: R) -> Natives {
    let mut found = Natives::default();
    match jar.seek(SeekFrom::End(0)) {
        Ok(size) if size <= MAX_JAR => {}
        _ => return found,
    }
    if jar.rewind().is_err() {
        return found;
    }
    let mut budget = Budget {
        libraries: MAX_LIBRARIES,
        elf_bytes: MAX_ARM_ELF_TOTAL,
        jars: MAX_NESTED,
        bytes: MAX_NESTED_TOTAL,
    };
    if let Ok(mut zip) = crate::archive::open(jar) {
        walk(&mut zip, 0, &mut budget, &mut found);
    }
    found
}

pub fn natives_bytes(jar: &[u8]) -> Natives {
    natives(Cursor::new(jar))
}

/// The ARM ELF and nested jar bytes one walk of `jar` charges to its budget.
#[cfg(test)]
pub(crate) fn charged(jar: &[u8]) -> (u64, u64) {
    let mut budget = Budget {
        libraries: MAX_LIBRARIES,
        elf_bytes: MAX_ARM_ELF_TOTAL,
        jars: MAX_NESTED,
        bytes: MAX_NESTED_TOTAL,
    };
    if let Ok(mut zip) = crate::archive::open(Cursor::new(jar)) {
        walk(&mut zip, 0, &mut budget, &mut Natives::default());
    }
    (
        MAX_ARM_ELF_TOTAL - budget.elf_bytes,
        MAX_NESTED_TOTAL - budget.bytes,
    )
}

struct Budget {
    libraries: usize,
    elf_bytes: u64,
    jars: usize,
    bytes: u64,
}

fn walk<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    depth: usize,
    budget: &mut Budget,
    found: &mut Natives,
) {
    for i in 0..zip.len().min(MAX_ENTRIES) {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        if crate::is_folder(&entry) {
            continue;
        }
        let Some(name) = entry
            .name()
            .ok()
            .map(|n| crate::entry_name(&n).to_string())
            .filter(|n| n.len() <= MAX_NAME)
        else {
            continue;
        };
        if is_library_name(&name) {
            if budget.libraries == 0 {
                continue;
            }
            budget.libraries -= 1;
            let entry_size = entry.size();
            let mut buf = Vec::with_capacity(HEAD);
            if (&mut entry)
                .take(HEAD as u64)
                .read_to_end(&mut buf)
                .is_err()
            {
                continue;
            }
            if is_arm_elf_head(&buf)
                && entry_size > HEAD as u64
                && entry_size <= MAX_ARM_ELF
                && entry_size <= budget.elf_bytes
            {
                let rest = entry_size.saturating_sub(buf.len() as u64);
                let before = buf.len();
                let read = (&mut entry).take(rest + 1).read_to_end(&mut buf);
                // What was inflated is charged whether or not the read held up: an entry
                // that fails its check at the end (a bad CRC) cost as much as one that
                // passed, and must not be free to repeat.
                budget.elf_bytes = budget.elf_bytes.saturating_sub(buf.len() as u64);
                if read.is_err() || (buf.len() - before) as u64 > rest {
                    buf.truncate(HEAD);
                }
            }
            found.entry(&name, &buf);
        } else if name.to_ascii_lowercase().ends_with(".jar") && depth + 1 < MAX_DEPTH {
            let size = entry.size();
            if budget.jars == 0 || size > MAX_NESTED_SIZE || size > budget.bytes {
                continue;
            }
            budget.jars -= 1;
            let mut bytes = Vec::new();
            let read = (&mut entry).take(size + 1).read_to_end(&mut bytes);
            // Charged on failure too, like the libraries above.
            budget.bytes = budget.bytes.saturating_sub(bytes.len() as u64);
            match read {
                Ok(n) if n as u64 <= size => {}
                _ => continue,
            }
            drop(entry);
            if let Ok(mut inner) = crate::archive::open(Cursor::new(bytes)) {
                walk(&mut inner, depth + 1, budget, found);
            }
        }
    }
}
