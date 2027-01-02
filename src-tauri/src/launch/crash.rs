//! What made the game stop, in words a player can act on.
//!
//! All crash classification rules live in the shared `crash-analyze` crate
//! (`shared/crash-analyze`) so Fenek Launcher, `crashlog.dev`, and browser WASM
//! never drift. This module wraps [`crash_analyze::CoreDiagnosis`] with
//! launcher-only fields (`fix`, `changes`, `in_world`) and Android helpers.

use std::collections::BTreeMap;

use regex::Regex;
use serde::{Deserialize, Serialize};

pub mod files;
pub mod fix;
pub mod world;

pub use crash_analyze::{
    ANALYZER_VERSION, CLOSED_BY_PLAYER, CONSOLE_QUESTION_LIMIT, CoreDiagnosis, CrashAction,
    CrashInput, CrashKind, CrashNote, ExitInfo, RunFile, SkinsFault, closed_by_its_window,
    driver_vendor, is_console_question,
};
#[cfg(test)]
use crash_analyze::{
    CrashPattern, MAX_EVIDENCE, MAX_EVIDENCE_CHARS, SIGNED_KINDS, SIGNED_MOD_KINDS,
    SIGNED_NEEDS_KINDS, heap_options,
};
pub use fix::CrashFix;

/// Kept in a run's log folder after a crash.
pub const DIAGNOSIS_FILE: &str = "diagnosis.json";
pub const REPORT_COPY: &str = "crash-report.txt";
pub const JVM_ERROR_COPY: &str = "jvm-error.log";
/// Why Android ended a phone's game (stage 10): words and file names only.
pub const PHONE_EXIT_COPY: &str = "phone-exit.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashDiagnosis {
    pub kind: CrashKind,
    /// Values for the explanation: mods, versions, files, Java versions.
    pub details: BTreeMap<String, String>,
    /// The lines that show the cause, as the game printed them.
    pub evidence: Vec<String>,
    /// Mods the crash report or stack trace points at.
    pub suspects: Vec<String>,
    /// The crash report or JVM error file of this run, by file name.
    pub report: Option<String>,
    pub actions: Vec<CrashAction>,
    pub notes: Vec<CrashNote>,
    /// Groups reports and statistics of this failure.
    #[serde(default)]
    pub signature: String,
    /// What the one-click fixes among `actions` change.
    #[serde(default, skip_serializing_if = "CrashFix::is_empty")]
    pub fix: CrashFix,
    /// Our own code is in the failure: the skins mod, its agents or the
    /// frames counter (`to.fenek.*`). Such groups are fixed first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ours: bool,
    /// The skins mod itself ended the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skins_fault: Option<SkinsFault>,
    /// What the launcher took from the mod for the next game because of it
    /// ([`crate::skins_ease`]): the crash window says it, not the cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skins_eased: Option<crate::skins_ease::Step>,
    /// What changed in the installation since its last good game: none
    /// without a record of both launches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<super::fingerprint::RunChanges>,
    /// A crash in the world: the world and the mod it points at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_world: Option<world::InWorld>,
}

impl From<CoreDiagnosis> for CrashDiagnosis {
    fn from(core: CoreDiagnosis) -> Self {
        Self {
            kind: core.kind,
            details: core.details,
            evidence: core.evidence,
            suspects: core.suspects,
            report: core.report,
            actions: core.actions,
            notes: core.notes,
            signature: core.signature,
            fix: CrashFix::default(),
            ours: core.ours,
            skins_fault: core.skins_fault,
            skins_eased: None,
            changes: None,
            in_world: None,
        }
    }
}

impl CrashDiagnosis {
    /// The console's line for this diagnosis: the cause, the mods it points at,
    /// the report and the first line that shows it. Details stay out: they may hold
    /// paths.
    pub fn console_line(&self) -> String {
        let mut text = format!("Crash: {}", crate::console::name(&self.kind));
        if !self.suspects.is_empty() {
            text.push_str(&format!("; mods: {}", self.suspects.join(", ")));
        }
        if let Some(report) = &self.report {
            text.push_str(&format!("; report {report}"));
        }
        if let Some(line) = self
            .evidence
            .iter()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
        {
            let mut end = line.len().min(300);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            text.push_str(&format!("; shown by: {}", &line[..end]));
        }
        text
    }

    /// Groups reports and statistics of the same failure: the cause and
    /// the details that tell one failure from another, never paths or numbers
    /// that change from run to run.
    pub fn compute_signature(&self) -> String {
        crash_analyze::compute_signature(self.kind, self.ours, &self.details, &self.evidence)
    }
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("crash pattern")
}

fn diagnosis(kind: CrashKind, details: &[(&str, String)], lines: Vec<String>) -> CrashDiagnosis {
    const MAX_EVIDENCE: usize = 5;
    const MAX_EVIDENCE_CHARS: usize = 300;
    CrashDiagnosis {
        kind,
        details: details
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
        evidence: lines
            .iter()
            .take(MAX_EVIDENCE)
            .map(|l| {
                let line = l.trim();
                if line.chars().count() > MAX_EVIDENCE_CHARS {
                    let cut: String = line.chars().take(MAX_EVIDENCE_CHARS).collect();
                    format!("{cut}…")
                } else {
                    line.to_owned()
                }
            })
            .collect(),
        suspects: Vec::new(),
        report: None,
        actions: Vec::new(),
        notes: Vec::new(),
        signature: String::new(),
        fix: CrashFix::default(),
        ours: false,
        skins_fault: None,
        skins_eased: None,
        changes: None,
        in_world: None,
    }
}

/// Explains why a run ended, or `None` when it simply ended.
pub fn diagnose(input: &CrashInput<'_>) -> Option<CrashDiagnosis> {
    diagnose_with(input, &crate::signed_data::crash_patterns::entries())
}

/// [`diagnose`] with the signed patterns given.
fn diagnose_with(
    input: &CrashInput<'_>,
    patterns: &[crash_analyze::CrashPattern],
) -> Option<CrashDiagnosis> {
    crash_analyze::diagnose_with(input, patterns).map(CrashDiagnosis::from)
}

/// A crash on a phone (stage 10), with why Android ended the game when it left no
/// exit code: Android's own reason and, for a crash below Java, the crashing thread's
/// first frames. The computer's causes that speak of a computer become the phone's.
///
/// A Java heap that ran out asks for more memory only up to the phone's own share
/// (`recommended_heap_mib`, a quarter of it, more for a large pack): more makes Android end the game sooner. Other
/// kinds of running out (Metaspace, an array too big) get no number at all, and a game
/// that died with no reason from Android is not said to be force-closed.
pub fn on_phone(
    diagnosis: Option<CrashDiagnosis>,
    exit: Option<&super::phone::PhoneExit>,
    max_heap_mib: u32,
    recommended_heap_mib: Option<u32>,
) -> Option<CrashDiagnosis> {
    // The VM's own fatal-error file names the faulting library and the Java frames
    // (gamehost.c leaves faults to the VM): it says more than Android's record of the end.
    let below_java = |d: &CrashDiagnosis| {
        matches!(
            d.kind,
            CrashKind::Killed | CrashKind::NativeCrash | CrashKind::Unknown | CrashKind::Terminated
        ) && !(d.kind == CrashKind::NativeCrash && d.report.is_some())
    };
    let mut d = match (diagnosis, exit) {
        (Some(d), Some(exit)) if below_java(&d) => phone_exit(exit, max_heap_mib).unwrap_or(d),
        (None, Some(exit)) => phone_exit(exit, max_heap_mib)?,
        (d, _) => d?,
    };
    // The exit of a game Android ended stands in for a kill (signal 9) when Android kept
    // no reason for it (android.rs, try_wait): nothing says what ended it.
    if d.kind == CrashKind::Killed && exit.is_none() {
        d = self::diagnosis(CrashKind::Unknown, &[], Vec::new());
        // Android 10 and older tell nobody why: counted apart from a reason that got lost
        // and from a game that ended by itself.
        let old = super::phone::device().is_some_and(|d| (1..30).contains(&d.android));
        let word = if old { "old" } else { "none" };
        d.details.insert("android".to_owned(), word.to_owned());
    }
    if d.kind == CrashKind::OutOfMemory {
        phone_heap(&mut d, max_heap_mib, recommended_heap_mib);
    }
    match d.kind {
        CrashKind::SystemMemory => d.kind = CrashKind::PhoneMemory,
        CrashKind::GraphicsDriver => d.kind = CrashKind::PhoneGraphics,
        CrashKind::NativeCrash => d.kind = CrashKind::PhoneCrash,
        _ => {}
    }
    if let Some(exit) = exit {
        d.details.insert("android".to_owned(), exit.reason.clone());
        // What the game took when Android last measured it, and how much Android cared
        // to keep it: numbers and a fixed word for the report, never in the signature.
        if exit.pss_mib > 0 {
            d.details
                .insert("exitPss".to_owned(), exit.pss_mib.to_string());
        }
        if exit.rss_mib > 0 {
            d.details
                .insert("exitRss".to_owned(), exit.rss_mib.to_string());
        }
        if !exit.importance.is_empty() {
            d.details
                .insert("importance".to_owned(), exit.importance.clone());
        }
    }
    // Named for the phone's cause, as the statistics server and the crash fixes read it:
    // the computer's signature (or none, for a cause from Android's reason alone) was
    // counted with nothing.
    d.signature = d.compute_signature();
    Some(d)
}

/// The memory a phone's Java heap that ran out may ask for: the phone's own share when
/// that is a real raise, else none (the words then say the phone has no more to give).
/// A heap set by the installation's JVM options is moved back to that share too.
fn phone_heap(d: &mut CrashDiagnosis, max_heap_mib: u32, recommended_heap_mib: Option<u32>) {
    let options = d.details.contains_key("options");
    let heap = options || HEAP_AREAS.contains(&d.details.get("area").map_or("", String::as_str));
    let raise = recommended_heap_mib
        .filter(|r| heap && (options || *r >= max_heap_mib.saturating_add(MIN_PHONE_RAISE_MIB)));
    match raise {
        Some(mib) => {
            d.details.insert("suggested".to_owned(), mib.to_string());
        }
        // The JVM option's words name a number: theirs stays when the phone has none.
        None if options => {}
        None => {
            d.details.remove("suggested");
        }
    }
}

/// What Java names when the heap itself ran out, not the memory beside it.
const HEAP_AREAS: &[&str] = &["Java heap space", "GC overhead limit exceeded"];

/// Less than this more memory on a phone is not worth asking for.
const MIN_PHONE_RAISE_MIB: u32 = 512;

/// The cause from Android's reason alone; None when it tells nothing more than the exit.
fn phone_exit(exit: &super::phone::PhoneExit, max_heap_mib: u32) -> Option<CrashDiagnosis> {
    match exit.reason.as_str() {
        "low_memory" => {
            let mut d = diagnosis(
                CrashKind::PhoneMemory,
                &[("memory", max_heap_mib.to_string())],
                Vec::new(),
            );
            d.actions = vec![CrashAction::MemorySettings];
            Some(d)
        }
        "crash_native" => {
            let named = |frame: &&String| frame.as_str() != "?";
            if let Some((module, vendor)) = exit
                .frames
                .iter()
                .filter(named)
                .find_map(|f| driver_vendor(f).map(|v| (f.clone(), v)))
            {
                return Some(diagnosis(
                    CrashKind::PhoneGraphics,
                    &[("module", module), ("vendor", vendor.to_owned())],
                    Vec::new(),
                ));
            }
            let module = exit.frames.iter().find(named).cloned().unwrap_or_default();
            let signal = match exit.signal {
                4 => "SIGILL",
                6 => "SIGABRT",
                7 => "SIGBUS",
                8 => "SIGFPE",
                9 => "SIGKILL",
                11 => "SIGSEGV",
                31 => "SIGSYS",
                _ => "",
            }
            .to_owned();
            Some(diagnosis(
                CrashKind::PhoneCrash,
                &[("module", module), ("signal", signal)],
                Vec::new(),
            ))
        }
        _ => None,
    }
}

/// Builds the anonymous `phone_mod_crash` event word `<gpu>/<kind>/<mod_id>` from a crash
/// diagnosis on Android, or `None` when no valid culprit mod ID is identified.
pub fn phone_mod_crash_word(diagnosis: &CrashDiagnosis, gpu_family: &str) -> Option<String> {
    let mod_id = diagnosis
        .details
        .get("modId")
        .map(String::as_str)
        .filter(|id| crate::stats::usage::mod_id_fine(id))
        .or_else(|| {
            diagnosis
                .suspects
                .iter()
                .map(String::as_str)
                .find(|id| crate::stats::usage::mod_id_fine(id))
        })?;
    let has_glibc = diagnosis
        .details
        .get("area")
        .is_some_and(|area| area == "android_native")
        || diagnosis.evidence.iter().any(|line| {
            line.contains("libc.so.6") || line.contains("ld-linux") || line.contains("GLIBC_")
        });
    let kind = if has_glibc {
        "glibc"
    } else {
        match diagnosis.kind {
            CrashKind::PhoneGraphics | CrashKind::OpenglUnsupported | CrashKind::GraphicsDriver => {
                "gl"
            }
            CrashKind::PhoneCrash | CrashKind::NativeCrash | CrashKind::MissingNativeLibrary => {
                "native"
            }
            CrashKind::MixinFailed => "mixin",
            CrashKind::OutOfMemory
            | CrashKind::PhoneMemory
            | CrashKind::SystemMemory
            | CrashKind::PackNeedsMemory => "oom",
            CrashKind::ModFailedToLoad
            | CrashKind::MissingDependency
            | CrashKind::WrongDependencyVersion
            | CrashKind::WrongMinecraftVersion
            | CrashKind::LoaderTooOld
            | CrashKind::IncompatibleMods
            | CrashKind::DuplicateMods
            | CrashKind::ModForOtherLoader
            | CrashKind::CorruptModFile => "early",
            _ => "other",
        }
    };
    let gpu = crate::stats::usage::PHONE_GPUS
        .iter()
        .find(|&&family| family == gpu_family)
        .copied()
        .unwrap_or("other");
    Some(format!("{gpu}/{kind}/{mod_id}"))
}

#[cfg(test)]
mod tests;
