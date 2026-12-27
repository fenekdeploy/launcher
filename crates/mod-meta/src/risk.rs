//! Static `.class` constant-pool risk scanner for Android compatibility (Layer 3).
//!
//! Pure-Java mods have no native `.so`/`.dll` libraries, yet some rely on desktop-only
//! graphics or UI APIs (Vulkan, OpenGL 4.5+ DSA, Swing/JavaFX/CEF) or download native
//! libraries at runtime. This module inspects only the constant pool of `.class` files
//! inside a jar (and nested jars) without executing any bytecode or adding dependencies.
//!
//! Flags are soft risk signals:
//! - High-precision flags (`vulkan_only`, `desktop_gui`) can surface an unverified hint on
//!   phones when no phone lab verdict exists yet.
//! - Broader flags (`desktop_gl`, `runtime_native_dl`) boost priority in the nightly phone
//!   lab queue so real phones verify them first without causing false alarms in the UI.

use std::collections::BTreeSet;
use std::io::{Cursor, Read, Seek, SeekFrom};

use crate::natives::is_library_name;

/// Largest jar scanned at all.
const MAX_JAR: u64 = 1024 * 1024 * 1024;
/// Entries looked at in one archive.
const MAX_ENTRIES: usize = 100_000;
/// Maximum `.class` entries scanned across a jar and its nested jars.
const MAX_CLASSES: usize = 50_000;
/// Largest single `.class` file read.
const MAX_CLASS_BYTES: u64 = 2 * 1024 * 1024;
/// Total `.class` bytes read across a jar and its nested jars.
const MAX_TOTAL_CLASS_BYTES: u64 = 128 * 1024 * 1024;
/// Nested jar bounds matching [`crate::natives`].
const MAX_NESTED_SIZE: u64 = 32 * 1024 * 1024;
const MAX_NESTED: usize = 256;
const MAX_NESTED_TOTAL: u64 = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 3;
const MAX_NAME: usize = 512;
/// Longest UTF-8 constant pool entry inspected.
const MAX_UTF8: usize = 4096;

/// Soft Android compatibility risk flags detected from `.class` constant pools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PhoneRisk {
    /// References LWJGL Vulkan or VulkanMod classes.
    VulkanOnly,
    /// References desktop GUI toolkits (Swing, AWT Desktop, JavaFX, MCEF/CEF).
    DesktopGui,
    /// References desktop-only OpenGL 4.5+/GLX/WGL/native GLFW APIs.
    DesktopGl,
    /// Loads native libraries via absolute path + HTTP/URL references without bundled natives.
    RuntimeNativeDl,
}

impl PhoneRisk {
    /// Fixed wire/storage word for this risk flag.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VulkanOnly => "vulkan_only",
            Self::DesktopGui => "desktop_gui",
            Self::DesktopGl => "desktop_gl",
            Self::RuntimeNativeDl => "runtime_native_dl",
        }
    }

    /// Parse a stored risk word; unknown words return `None`.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "vulkan_only" => Some(Self::VulkanOnly),
            "desktop_gui" => Some(Self::DesktopGui),
            "desktop_gl" => Some(Self::DesktopGl),
            "runtime_native_dl" => Some(Self::RuntimeNativeDl),
            _ => None,
        }
    }

    /// Whether this flag has low enough false-positive rate to show as a soft UI hint.
    pub fn is_user_facing(self) -> bool {
        matches!(self, Self::VulkanOnly | Self::DesktopGui)
    }
}

/// Set of soft Android compatibility risks found in a mod jar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhoneRisks(BTreeSet<PhoneRisk>);

impl PhoneRisks {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has(&self, risk: PhoneRisk) -> bool {
        self.0.contains(&risk)
    }

    pub fn insert(&mut self, risk: PhoneRisk) {
        self.0.insert(risk);
    }

    /// Fixed-order wire words for storage and API output.
    pub fn words(&self) -> Vec<&'static str> {
        self.0.iter().map(|r| r.as_str()).collect()
    }

    /// Parse stored risk words, ignoring unknown entries.
    pub fn from_words<'a>(words: impl IntoIterator<Item = &'a str>) -> Self {
        Self(words.into_iter().filter_map(PhoneRisk::parse).collect())
    }
}

/// Scan a jar (and its nested jars) for soft Android bytecode risk signals.
pub fn phone_risks<R: Read + Seek>(mut jar: R) -> PhoneRisks {
    match jar.seek(SeekFrom::End(0)) {
        Ok(size) if size <= MAX_JAR => {}
        _ => return PhoneRisks::default(),
    }
    if jar.rewind().is_err() {
        return PhoneRisks::default();
    }
    let mut budget = Budget {
        classes: MAX_CLASSES,
        class_bytes: MAX_TOTAL_CLASS_BYTES,
        jars: MAX_NESTED,
        jar_bytes: MAX_NESTED_TOTAL,
    };
    let mut state = ScanState::default();
    if let Ok(mut zip) = crate::archive::open(jar) {
        walk(&mut zip, 0, &mut budget, &mut state);
    }
    state.finish()
}

/// Convenience helper for scanning in-memory jar bytes.
pub fn phone_risks_bytes(jar: &[u8]) -> PhoneRisks {
    phone_risks(Cursor::new(jar))
}

pub(crate) struct Budget {
    pub(crate) classes: usize,
    pub(crate) class_bytes: u64,
    pub(crate) jars: usize,
    pub(crate) jar_bytes: u64,
}

#[derive(Default)]
pub(crate) struct ScanState {
    risks: PhoneRisks,
    has_bundled_native: bool,
    has_runtime_dl_class: bool,
}

impl ScanState {
    pub(crate) fn finish(mut self) -> PhoneRisks {
        if self.has_runtime_dl_class && !self.has_bundled_native {
            self.risks.insert(PhoneRisk::RuntimeNativeDl);
        }
        self.risks
    }
}

pub(crate) fn walk<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    depth: usize,
    budget: &mut Budget,
    state: &mut ScanState,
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
            state.has_bundled_native = true;
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".class") {
            let size = entry.size();
            if budget.classes == 0
                || !(10..=MAX_CLASS_BYTES).contains(&size)
                || size > budget.class_bytes
            {
                continue;
            }
            budget.classes -= 1;
            // The claimed size is paid before inflating: an entry that lies about its size
            // or breaks off still inflated up to its claim, and must not do it for free.
            budget.class_bytes -= size;
            let mut bytes = Vec::with_capacity(size.min(64 * 1024) as usize);
            match (&mut entry).take(size + 1).read_to_end(&mut bytes) {
                Ok(n) if n as u64 <= size => {}
                _ => continue,
            }
            scan_class_bytes(&bytes, state);
        } else if lower.ends_with(".jar") && depth + 1 < MAX_DEPTH {
            let size = entry.size();
            if budget.jars == 0 || size > MAX_NESTED_SIZE || size > budget.jar_bytes {
                continue;
            }
            budget.jars -= 1;
            budget.jar_bytes -= size;
            let mut bytes = Vec::new();
            match (&mut entry).take(size + 1).read_to_end(&mut bytes) {
                Ok(n) if n as u64 <= size => {}
                _ => continue,
            }
            drop(entry);
            if let Ok(mut inner) = crate::archive::open(Cursor::new(bytes)) {
                walk(&mut inner, depth + 1, budget, state);
            }
        }
    }
}

/// Inspect a single JVM `.class` constant pool for desktop-only API references.
fn scan_class_bytes(bytes: &[u8], risks: &mut ScanState) {
    if bytes.len() < 10 || bytes[0..4] != [0xCA, 0xFE, 0xBA, 0xBE] {
        return;
    }
    let cp_count = u16::from_be_bytes([bytes[8], bytes[9]]) as usize;
    if cp_count <= 1 {
        return;
    }

    let mut pos = 10usize;
    let mut idx = 1usize;
    let mut saw_system_load = false;
    let mut saw_load_method = false;
    let mut saw_http = false;
    let mut saw_native_ext = false;

    while idx < cp_count && pos < bytes.len() {
        let tag = bytes[pos];
        pos += 1;
        match tag {
            // CONSTANT_Utf8
            1 => {
                let Some(len_bytes) = bytes.get(pos..pos + 2) else {
                    break;
                };
                let len = u16::from_be_bytes([len_bytes[0], len_bytes[1]]) as usize;
                pos += 2;
                let Some(raw) = bytes.get(pos..pos + len) else {
                    break;
                };
                pos += len;
                if len <= MAX_UTF8
                    && let Ok(text) = std::str::from_utf8(raw)
                {
                    classify_utf8(
                        text,
                        &mut risks.risks,
                        &mut saw_system_load,
                        &mut saw_load_method,
                        &mut saw_http,
                        &mut saw_native_ext,
                    );
                }
            }
            // Integer, Float, Fieldref, Methodref, InterfaceMethodref, NameAndType, Dynamic, InvokeDynamic
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => {
                pos = pos.saturating_add(4);
            }
            // Long, Double (occupy two constant pool slots)
            5 | 6 => {
                pos = pos.saturating_add(8);
                idx += 1;
            }
            // Class, String, MethodType, Module, Package
            7 | 8 | 16 | 19 | 20 => {
                pos = pos.saturating_add(2);
            }
            // MethodHandle
            15 => {
                pos = pos.saturating_add(3);
            }
            _ => break,
        }
        idx += 1;
    }

    if saw_system_load && saw_load_method && saw_http && saw_native_ext {
        risks.has_runtime_dl_class = true;
    }
}

fn classify_utf8(
    text: &str,
    risks: &mut PhoneRisks,
    saw_system_load: &mut bool,
    saw_load_method: &mut bool,
    saw_http: &mut bool,
    saw_native_ext: &mut bool,
) {
    // High-precision: VulkanMod / LWJGL Vulkan bindings
    if text.contains("org/lwjgl/vulkan/") || text.contains("net/vulkanmod/") {
        risks.insert(PhoneRisk::VulkanOnly);
    }

    // High-precision: desktop GUI frameworks / embedded Chromium (MCEF)
    if text.contains("javax/swing/JFrame")
        || text.contains("javax/swing/JDialog")
        || text.contains("javax/swing/JOptionPane")
        || text.contains("java/awt/Desktop")
        || text.contains("javafx/")
        || text.contains("org/cef/")
    {
        risks.insert(PhoneRisk::DesktopGui);
    }

    // Queue-priority: desktop-only OpenGL 4.5+ / GLX / WGL / native GLFW
    if text.contains("org/lwjgl/opengl/GL45")
        || text.contains("org/lwjgl/opengl/GL46")
        || text.contains("org/lwjgl/opengl/ARBDirectStateAccess")
        || text.contains("org/lwjgl/opengl/NVMeshShader")
        || text.contains("org/lwjgl/opengl/GLX")
        || text.contains("org/lwjgl/opengl/WGL")
        || text.contains("org/lwjgl/glfw/GLFWNativeWin32")
        || text.contains("org/lwjgl/glfw/GLFWNativeX11")
        || text.contains("org/lwjgl/glfw/GLFWNativeCocoa")
    {
        risks.insert(PhoneRisk::DesktopGl);
    }

    // Queue-priority: runtime native library downloader heuristic (must co-occur in one class
    // of a jar with no bundled native libraries)
    if text == "java/lang/System" || text == "java/lang/Runtime" {
        *saw_system_load = true;
    } else if text == "load" {
        *saw_load_method = true;
    } else if text.contains("java/net/URL")
        || text.contains("java/net/http/HttpClient")
        || text.contains("okhttp3/")
        || text.contains("org/apache/http/")
    {
        *saw_http = true;
    } else if text.ends_with(".dll")
        || text.ends_with(".dylib")
        || text.ends_with(".so")
        || text.contains("/natives/")
    {
        *saw_native_ext = true;
    }
}
