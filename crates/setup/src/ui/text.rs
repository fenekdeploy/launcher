//! The installer's words in every language of the launcher. Each language
//! has a catalog in `crates/setup/texts/<tag>.json`, built into the installer: fixed words
//! by name, and the words with numbers or names as templates with `{name}` and
//! `{n, plural, one {# world} other {# worlds}}`, in the launcher's own catalogs' syntax.
//! `en` is the source and the fallback of a word another catalog lacks.

mod help;

pub use help::{
    HelpWords, checked, cure, doubt, found_nothing, frames, marked, of_antiviruses, others_clean,
    played, with_name,
};

use std::collections::BTreeMap;
use std::sync::{LazyLock, OnceLock};

use i18n_fmt::{Arg, fill};

use super::layout::Code;
use super::{Action, Span};
use crate::found::{Found, Launcher};
use crate::winpath::PathProblem;

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

/// The launcher's languages: tag, source name, own name and direction.
const LANGUAGES_JSON: &str = include_str!("../../../../shared/launcher-languages.json");

/// A language the installer has a catalog for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lang(u8);

struct Entry {
    tag: &'static str,
    name: &'static str,
    rtl: bool,
    text: &'static str,
    catalog: OnceLock<Catalog>,
}

/// Supported languages in catalog order; a language without a catalog here is left out.
static TABLE: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let listed: serde_json::Value =
        serde_json::from_str(LANGUAGES_JSON).expect("shared/launcher-languages.json is JSON");
    let mut known: Vec<(String, String, bool)> = vec![
        ("en".into(), "English".into(), false),
        ("ru".into(), "Русский".into(), false),
    ];
    if let Some(map) = listed.get("languages").and_then(|v| v.as_object()) {
        for (tag, row) in map {
            let own = row.get(1).and_then(|v| v.as_str()).unwrap_or(tag);
            let rtl = row.get(2).and_then(|v| v.as_str()) == Some("rtl");
            known.push((tag.clone(), own.to_owned(), rtl));
        }
    }
    known
        .into_iter()
        .filter_map(|(tag, name, rtl)| {
            let &(tag, text) = CATALOGS.iter().find(|(t, _)| *t == tag)?;
            Some(Entry {
                tag,
                name: leak(name),
                rtl,
                text,
                catalog: OnceLock::new(),
            })
        })
        .collect()
});

static LANG_LIST: LazyLock<Vec<Lang>> = LazyLock::new(|| {
    (0..TABLE.len())
        .filter_map(|i| u8::try_from(i).ok().map(Lang))
        .collect()
});

/// Every language the installer speaks, in the order its list shows them.
pub fn langs() -> &'static [Lang] {
    &LANG_LIST
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[allow(non_upper_case_globals)]
impl Lang {
    pub const En: Lang = Lang(0);
    #[cfg(test)]
    pub const Ru: Lang = Lang(1);
    /// The first of the launcher's own list (a test holds it there).
    #[cfg(test)]
    pub const Ar: Lang = Lang(2);

    fn entry(self) -> &'static Entry {
        &TABLE[usize::from(self.0).min(TABLE.len() - 1)]
    }

    /// The tag the launcher's settings use (`--lang`, install-choices.json).
    pub fn tag(self) -> &'static str {
        self.entry().tag
    }

    /// Its place in `langs()`.
    pub fn index(self) -> u8 {
        self.0
    }

    /// The language at `index` in `langs()`.
    pub fn at(index: u8) -> Option<Self> {
        langs().get(usize::from(index)).copied()
    }

    /// Its name in the language `ui` (`pl` as `ui` names it);
    /// its own name when no catalog has one.
    pub fn name_in(self, ui: Lang) -> &'static str {
        let key = format!("name.{}", self.tag());
        ui.catalog().map.get(&key).copied().unwrap_or(self.name())
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        langs().iter().copied().find(|l| l.tag() == tag)
    }

    /// From the ordered list of Windows' preferred UI locales:
    /// the first matching supported catalog language, or the default fallback.
    pub fn from_locales<I, S>(names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for name in names {
            let tag = i18n_fmt::normalize_tag(name.as_ref());
            if tag.is_empty() {
                continue;
            }
            if let Some(found) = langs()
                .iter()
                .copied()
                .find(|l| l.tag().eq_ignore_ascii_case(&tag))
            {
                return found;
            }
        }
        Lang::En
    }

    /// From the name of Windows' interface language ("pt-BR", "zh-TW", "sr-Latn-RS"):
    /// the closest supported catalog language, or the default fallback.
    pub fn from_locale(name: &str) -> Self {
        Self::from_locales([name])
    }

    pub fn rtl(self) -> bool {
        self.entry().rtl
    }

    /// Its own name, as the language list shows it.
    pub fn name(self) -> &'static str {
        self.entry().name
    }

    fn catalog(self) -> &'static Catalog {
        let e = self.entry();
        e.catalog.get_or_init(|| Catalog::read(e.tag, e.text))
    }

    /// Whether the launcher's own fonts draw this language (else Windows' font does).
    pub fn own_font(self) -> bool {
        self.catalog().own_font
    }

    pub fn words(self) -> &'static Words {
        &self.catalog().words
    }

    pub fn un(self) -> &'static UnWords {
        &self.catalog().un
    }

    /// A template filled in: this language's, else the default catalog's.
    fn say(self, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        let own = self.catalog().map.get(key).copied();
        own.and_then(|t| fill(self.tag(), t, args))
            .or_else(|| {
                let en = Lang::En.catalog().map.get(key).copied()?;
                fill(Lang::En.tag(), en, args)
            })
            .unwrap_or_default()
    }

    /// "1,5" or "1.5".
    fn decimal(self, value: f64) -> String {
        let t = format!("{value:.1}");
        match self.catalog().map.get("decimal") {
            Some(sep) if *sep != "." => t.replace('.', sep),
            _ => t,
        }
    }
}

struct Catalog {
    map: BTreeMap<String, &'static str>,
    own_font: bool,
    words: Words,
    un: UnWords,
}

impl Catalog {
    fn read(tag: &str, text: &str) -> Self {
        let parsed: BTreeMap<String, String> = serde_json::from_str(text).unwrap_or_default();
        let mut map: BTreeMap<String, &'static str> =
            parsed.into_iter().map(|(k, v)| (k, leak(v))).collect();
        if tag != "en" {
            // A word this catalog lacks is said in the source language.
            for (k, v) in &Lang::En.catalog().map {
                map.entry(k.clone()).or_insert(v);
            }
        }
        let c = Reader(&map);
        let words = c.words();
        let un = c.un();
        let own_font = map.values().all(|t| crate::fonts::covers(t));
        Catalog {
            map,
            own_font,
            words,
            un,
        }
    }
}

/// The catalog's fixed words by name.
struct Reader<'a>(&'a BTreeMap<String, &'static str>);

impl Reader<'_> {
    fn word(&self, key: &str) -> &'static str {
        self.0.get(key).copied().unwrap_or("")
    }
}

impl Reader<'_> {
    fn words(&self) -> Words {
        let c = self;
        Words {
            caption: c.word("caption"),
            title: c.word("title"),
            title_webview: c.word("title_webview"),
            game_title_any: c.word("game_title_any"),
            game_working_any: c.word("game_working_any"),
            lead: c.word("lead"),
            lead_update: c.word("lead_update"),
            webview_bold: c.word("webview_bold"),
            webview_rest: c.word("webview_rest"),
            install: c.word("install"),
            update: c.word("update"),
            settings: c.word("settings"),
            terms: c.word("terms"),
            privacy: c.word("privacy"),
            back: c.word("back"),
            games: c.word("games"),
            games_hint: c.word("games_hint"),
            program: c.word("program"),
            program_kept: c.word("program_kept"),
            change: c.word("change"),
            stats: c.word("stats"),
            stats_hint: c.word("stats_hint"),
            stats_info: c.word("stats_info"),
            desktop: c.word("desktop"),
            portable: c.word("portable"),
            portable_hint: c.word("portable_hint"),
            portable_marker: c.word("portable_marker"),
            autostart: c.word("autostart"),
            working: c.word("working"),
            working_update: c.word("working_update"),
            phase_files: c.word("phase_files"),
            phase_webview: c.word("phase_webview"),
            webview_note: c.word("webview_note"),
            next: c.word("next"),
            found_bold: c.word("found_bold"),
            and: c.word("and"),
            cancel: c.word("cancel"),
            minimize: c.word("minimize"),
            language: c.word("language"),
            lang_search: c.word("lang_search"),
            lang_search_label: c.word("lang_search_label"),
            lang_none: c.word("lang_none"),
            lang_help: c.word("lang_help"),
            close: c.word("close"),
            report: c.word("report"),
            report_failed: c.word("report_failed"),
            report_sent_rest: c.word("report_sent_rest"),
            discord: c.word("discord"),
            retry: c.word("retry"),
            open_again: c.word("open_again"),
            opening_title: c.word("opening_title"),
            opening_lead: c.word("opening_lead"),
            not_opened_title: c.word("not_opened_title"),
            not_opened: c.word("not_opened"),
            failed_title: c.word("failed_title"),
            failed_folder: c.word("failed_folder"),
            failed_no_package: c.word("failed_no_package"),
            failed_choices: c.word("failed_choices"),
            dl_heading: c.word("dl_heading"),
            inst_heading: c.word("inst_heading"),
            files_heading: c.word("files_heading"),
            step_download: c.word("step_download"),
            step_install: c.word("step_install"),
            step_files: c.word("step_files"),
            step_open: c.word("step_open"),
            usually: c.word("usually"),
            webview_what: c.word("webview_what"),
            install_note: c.word("install_note"),
            slow_bold: c.word("slow_bold"),
            slow_rest: c.word("slow_rest"),
            fail_download: c.word("fail_download"),
            fail_signature: c.word("fail_signature"),
            fail_install: c.word("fail_install"),
            no_connection: c.word("no_connection"),
            not_signed: c.word("not_signed"),
            step_failed: c.word("step_failed"),
            offline_bold: c.word("offline_bold"),
            offline_rest: c.word("offline_rest"),
            disk_full: c.word("disk_full"),
            signature_text: c.word("signature_text"),
            manual: c.word("manual"),
            problem_not_absolute: c.word("problem_not_absolute"),
            problem_network: c.word("problem_network"),
            problem_too_long: c.word("problem_too_long"),
            problem_bad_name: c.word("problem_bad_name"),
            problem_system: c.word("problem_system"),
            problem_locked: c.word("problem_locked"),
            problem_java: c.word("problem_java"),
            program_not_empty: c.word("program_not_empty"),
            data_not_empty: c.word("data_not_empty"),
            data_already_there: c.word("data_already_there"),
            overlap: c.word("overlap"),
            pick_program: c.word("pick_program"),
            pick_data: c.word("pick_data"),
            reinstall: c.word("reinstall"),
            open: c.word("open"),
            same_lead: c.word("same_lead"),
            open_bold: c.word("open_bold"),
            open_rest_update: c.word("open_rest_update"),
            open_rest_again: c.word("open_rest_again"),
            game_bold: c.word("game_bold"),
            game_rest: c.word("game_rest"),
            waiting_bold: c.word("waiting_bold"),
            waiting_rest: c.word("waiting_rest"),
            old_title: c.word("old_title"),
            old_note: c.word("old_note"),
            admin_hint: c.word("admin_hint"),
            admin_declined: c.word("admin_declined"),
            already_running_background: c.word("already_running_background"),
            already_running_hung: c.word("already_running_hung"),
            direct2d_missing: c.word("direct2d_missing"),
            window_open_failed: c.word("window_open_failed"),
        }
    }

    fn un(&self) -> UnWords {
        let c = self;
        UnWords {
            caption: c.word("un.caption"),
            title: c.word("un.title"),
            lead: c.word("un.lead"),
            everything: c.word("un.everything"),
            keep_hint: c.word("un.keep_hint"),
            counting: c.word("un.counting"),
            no_return: c.word("un.no_return"),
            no_return_plain: c.word("un.no_return_plain"),
            accounts: c.word("un.accounts"),
            open_folder: c.word("un.open_folder"),
            remove: c.word("un.remove"),
            remove_all: c.word("un.remove_all"),
            game_bold: c.word("un.game_bold"),
            game_before: c.word("un.game_before"),
            game_wait: c.word("un.game_wait"),
            working: c.word("un.working"),
            phase_program: c.word("un.phase_program"),
            phase_data: c.word("un.phase_data"),
            phase_accounts: c.word("un.phase_accounts"),
            done_title: c.word("un.done_title"),
            erased: c.word("un.erased"),
            steam_open: c.word("un.steam_open"),
            game_accounts: c.word("un.game_accounts"),
            failed_title: c.word("un.failed_title"),
            not_installed: c.word("un.not_installed"),
            why: [c.word("un.why.0"), c.word("un.why.1")],
            leave: [
                c.word("un.leave.crash"),
                c.word("un.leave.slow"),
                c.word("un.leave.sign_in"),
                c.word("un.leave.friends"),
                c.word("un.leave.virus"),
                c.word("un.leave.hard"),
                c.word("un.leave.missing"),
                c.word("un.leave.other_launcher"),
                c.word("un.leave.temporary"),
            ],
            hint: c.word("un.hint.any"),
            hints: [
                c.word("un.hint.crash"),
                c.word("un.hint.slow"),
                c.word("un.hint.sign_in"),
                c.word("un.hint.friends"),
                c.word("un.hint.virus"),
                c.word("un.hint.hard"),
                c.word("un.hint.missing"),
                c.word("un.hint.other_launcher"),
            ],
            logs: c.word("un.logs"),
            logs_help: [
                c.word("un.logs_help.0"),
                c.word("un.logs_help.1"),
                c.word("un.logs_help.2"),
            ],
            done: c.word("un.done"),
            sending: c.word("un.sending"),
            check: [c.word("un.check.title"), c.word("un.check.status")],
            broken_title: c.word("un.broken.title"),
            broken_missing: c.word("un.broken.missing"),
            broken_damaged: c.word("un.broken.damaged"),
            broken_webview: c.word("un.broken.webview"),
            fix: c.word("un.broken.fix"),
            space_title: c.word("un.space.title"),
            space_free: c.word("un.space.free"),
            mend_title: c.word("un.mend.title"),
            mend_find: c.word("un.mend.find"),
            mend_put: c.word("un.mend.put"),
            mend_webview: c.word("un.mend.webview"),
            stuck_download: [
                c.word("un.stuck.download.title"),
                c.word("un.stuck.download.lead"),
            ],
            stuck_put: [c.word("un.stuck.put.title"), c.word("un.stuck.put.lead")],
            stuck_open: [c.word("un.stuck.open.title"), c.word("un.stuck.open.lead")],
            stuck_still: [
                c.word("un.stuck.still.title"),
                c.word("un.stuck.still.lead"),
            ],
            told_sent: [c.word("un.told.sent.title"), c.word("un.told.sent.lead")],
            told_failed: [
                c.word("un.told.failed.title"),
                c.word("un.told.failed.lead"),
            ],
            restart: c.word("un.stuck.restart"),
            mended_title: c.word("un.mended.title"),
            mended_lead: c.word("un.mended.lead"),
            shortcut_title: c.word("un.shortcut.title"),
            shortcut_lead: c.word("un.shortcut.lead"),
            shortcut_restore: c.word("un.shortcut.restore"),
            help: c.help(),
        }
    }
}

/// Fixed words; the ones with numbers or names are functions below.
pub struct Words {
    pub caption: &'static str,
    pub title: &'static str,
    pub title_webview: &'static str,
    /// The game look's titles with no version (`look.rs`).
    pub game_title_any: &'static str,
    pub game_working_any: &'static str,
    pub lead: &'static str,
    pub lead_update: &'static str,
    pub webview_bold: &'static str,
    pub webview_rest: &'static str,
    pub install: &'static str,
    pub update: &'static str,
    pub settings: &'static str,
    pub terms: &'static str,
    pub privacy: &'static str,
    pub back: &'static str,
    pub games: &'static str,
    pub games_hint: &'static str,
    pub program: &'static str,
    pub program_kept: &'static str,
    pub change: &'static str,
    pub stats: &'static str,
    pub stats_hint: &'static str,
    pub stats_info: &'static str,
    pub desktop: &'static str,
    /// Portable: the data beside the program.
    pub portable: &'static str,
    /// Under the games' folder while portable is on.
    pub portable_hint: &'static str,
    /// Contents of `portable.txt` beside the installed launcher.
    pub portable_marker: &'static str,
    /// Start with Windows, into the tray.
    pub autostart: &'static str,
    pub working: &'static str,
    pub working_update: &'static str,
    pub phase_files: &'static str,
    pub phase_webview: &'static str,
    pub webview_note: &'static str,
    pub next: &'static str,
    pub found_bold: &'static str,
    pub and: &'static str,
    pub cancel: &'static str,
    pub minimize: &'static str,
    /// The language list's name for screen readers.
    pub language: &'static str,
    pub lang_search: &'static str,
    pub lang_search_label: &'static str,
    pub lang_none: &'static str,
    pub lang_help: &'static str,
    pub close: &'static str,
    /// "Tell us" on a failure (`report.rs`), its failure, and "Open Discord" after.
    pub report: &'static str,
    pub report_failed: &'static str,
    pub report_sent_rest: &'static str,
    pub discord: &'static str,
    pub retry: &'static str,
    pub open_again: &'static str,
    pub opening_title: &'static str,
    pub opening_lead: &'static str,
    pub not_opened_title: &'static str,
    pub not_opened: &'static str,
    pub failed_title: &'static str,
    pub failed_folder: &'static str,
    pub failed_no_package: &'static str,
    pub failed_choices: &'static str,
    pub dl_heading: &'static str,
    pub inst_heading: &'static str,
    pub files_heading: &'static str,
    pub step_download: &'static str,
    pub step_install: &'static str,
    pub step_files: &'static str,
    pub step_open: &'static str,
    pub usually: &'static str,
    pub webview_what: &'static str,
    pub install_note: &'static str,
    pub slow_bold: &'static str,
    pub slow_rest: &'static str,
    pub fail_download: &'static str,
    pub fail_signature: &'static str,
    pub fail_install: &'static str,
    pub no_connection: &'static str,
    pub not_signed: &'static str,
    pub step_failed: &'static str,
    pub offline_bold: &'static str,
    pub offline_rest: &'static str,
    pub disk_full: &'static str,
    pub signature_text: &'static str,
    pub manual: &'static str,
    pub problem_not_absolute: &'static str,
    pub problem_network: &'static str,
    pub problem_too_long: &'static str,
    pub problem_bad_name: &'static str,
    pub problem_system: &'static str,
    pub problem_locked: &'static str,
    pub problem_java: &'static str,
    pub program_not_empty: &'static str,
    pub data_not_empty: &'static str,
    pub data_already_there: &'static str,
    pub overlap: &'static str,
    pub pick_program: &'static str,
    pub pick_data: &'static str,
    pub reinstall: &'static str,
    pub open: &'static str,
    pub same_lead: &'static str,
    pub open_bold: &'static str,
    pub open_rest_update: &'static str,
    pub open_rest_again: &'static str,
    pub game_bold: &'static str,
    pub game_rest: &'static str,
    pub waiting_bold: &'static str,
    pub waiting_rest: &'static str,
    pub old_title: &'static str,
    pub old_note: &'static str,
    pub admin_hint: &'static str,
    pub admin_declined: &'static str,
    pub already_running_background: &'static str,
    pub already_running_hung: &'static str,
    pub direct2d_missing: &'static str,
    pub window_open_failed: &'static str,
}

/// "a, b and c" with the language's own separator and "and".
fn list(lang: Lang, parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => {
            let sep = lang.say("list_sep", &[]);
            format!("{}{}{last}", rest.join(&sep), lang.words().and)
        }
    }
}

/// "3 versions", "12 worlds", from a `count_*` template; None for nothing.
fn count(lang: Lang, key: &str, n: u32) -> Option<String> {
    (n > 0).then(|| lang.say(key, &[("n", Arg::Number(u64::from(n)))]))
}

/// "3 versions, 12 worlds" for one launcher.
fn counts(lang: Lang, f: &Found) -> String {
    let parts: Vec<String> = [
        count(lang, "count_versions", f.versions),
        count(lang, "count_instances", f.instances),
        count(lang, "count_worlds", f.worlds),
    ]
    .into_iter()
    .flatten()
    .collect();
    parts.join(&lang.say("list_sep", &[]))
}

fn launcher_name(l: Launcher) -> &'static str {
    match l {
        Launcher::Official => "Minecraft Launcher",
        Launcher::Prism => "Prism Launcher",
        Launcher::CurseForge => "CurseForge",
    }
}

/// "Found on this computer: Minecraft Launcher (3 versions, 12 worlds) and Prism …".
pub fn found(lang: Lang, found: &[Found]) -> Vec<Span> {
    let names: Vec<String> = found
        .iter()
        .map(|f| format!("{} ({})", launcher_name(f.launcher), counts(lang, f)))
        .collect();
    let rest = lang.say("found_rest", &[("list", Arg::Text(&list(lang, &names)))]);
    vec![Span::bold(lang.words().found_bold), Span::plain(rest)]
}

/// A size's number and whether it is in GB: "41", "1.5" (in the language's own way).
fn amount(lang: Lang, bytes: u64) -> (String, bool) {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    let (value, gb) = if b >= GB {
        (b / GB, true)
    } else {
        (b / MB, false)
    };
    let text = if value >= 10.0 || value.fract() < 0.05 {
        format!("{value:.0}")
    } else {
        lang.decimal(value)
    };
    (text, gb)
}

fn with_unit(lang: Lang, number: &str, gb: bool) -> String {
    let key = if gb { "size_gb" } else { "size_mb" };
    lang.say(key, &[("n", Arg::Text(number))])
}

/// "41 GB", "120 MB".
/// "64 languages", under the language list.
pub fn lang_count(lang: Lang, n: usize) -> String {
    lang.say("lang_count", &[("n", Arg::Number(n as u64))])
}

pub fn size(lang: Lang, bytes: u64) -> String {
    let (number, gb) = amount(lang, bytes);
    with_unit(lang, &number, gb)
}

/// Under the games' folder when it is a poor place for them, in the
/// launcher's own words (`settings.dataPlace.pickCloud`, `pickNetwork`).
pub fn place_risk(lang: Lang, risk: data_place::Risk) -> Option<String> {
    use data_place::{Cloud, Risk};
    let cloud = match risk {
        Risk::Cloud(cloud) => cloud,
        Risk::Network => return Some(lang.say("risk_network", &[])),
        Risk::ReadOnly => return None,
    };
    let key = match cloud {
        Cloud::OneDrive => "cloud_onedrive",
        Cloud::Dropbox => "cloud_dropbox",
        Cloud::ICloud => "cloud_icloud",
        Cloud::GoogleDrive => "cloud_google",
        Cloud::YandexDisk => "cloud_yandex",
        Cloud::Box => "cloud_box",
        Cloud::Other => "cloud_other",
    };
    let place = lang.say(key, &[]);
    Some(lang.say("risk_cloud", &[("place", Arg::Text(&place))]))
}

/// "Free on D: 412 GB."
pub fn free(lang: Lang, drive: char, bytes: u64) -> String {
    let drive = drive.to_string();
    let size = size(lang, bytes);
    lang.say(
        "free",
        &[("drive", Arg::Text(&drive)), ("size", Arg::Text(&size))],
    )
}

/// A drive's letter with its colon, kept left to right inside a right-to-left line.
fn drive_name(drive: char) -> String {
    format!("\u{2066}{drive}:\u{2069}")
}

/// The fast path's note when the games go on a roomier drive: the bold start and
/// the rest.
pub fn roomier(lang: Lang, from: (char, u64), to: (char, u64)) -> (String, String) {
    let (from_name, to_name) = (drive_name(from.0), drive_name(to.0));
    let (from_size, to_size) = (size(lang, from.1), size(lang, to.1));
    (
        lang.say("roomier_bold", &[("to", Arg::Text(&to_name))]),
        lang.say(
            "roomier_rest",
            &[
                ("from", Arg::Text(&from_name)),
                ("from_size", Arg::Text(&from_size)),
                ("to", Arg::Text(&to_name)),
                ("to_size", Arg::Text(&to_size)),
            ],
        ),
    )
}

/// The fast path's warning when the games' drive is nearly full and no other drive
/// has room: the bold start and the rest.
pub fn low(lang: Lang, drive: char, free: u64) -> (String, String) {
    let name = drive_name(drive);
    let size = size(lang, free);
    (
        lang.say(
            "low_bold",
            &[("drive", Arg::Text(&name)), ("size", Arg::Text(&size))],
        ),
        lang.say("low_rest", &[]),
    )
}

/// "64% · 2 s left".
pub fn percent(lang: Lang, value: f32, eta: Option<u32>) -> String {
    let p = (value * 100.0).clamp(0.0, 100.0).floor() as u64;
    let p = lang.say("percent", &[("n", Arg::Number(p))]);
    match eta {
        Some(s) if s > 0 => {
            let left = lang.say("seconds_left", &[("n", Arg::Number(u64::from(s)))]);
            format!("{p} · {left}")
        }
        _ => p,
    }
}

/// "86 of 205 MB", both in the same unit.
pub fn of_size(lang: Lang, got: u64, total: Option<u64>) -> String {
    let Some(total) = total.filter(|&t| t > 0) else {
        return size(lang, got);
    };
    let (number, gb) = amount(lang, total);
    let k: f64 = if gb {
        1024.0 * 1024.0 * 1024.0
    } else {
        1024.0 * 1024.0
    };
    let part = ((got.min(total) as f64 / k).floor() as u64).to_string();
    let total = with_unit(lang, &number, gb);
    lang.say(
        "of_size",
        &[("part", Arg::Text(&part)), ("total", Arg::Text(&total))],
    )
}

/// "4.1 MB/s · about 30 s left".
pub fn speed(lang: Lang, per_sec: Option<u64>, eta: Option<u32>) -> String {
    let rate = per_sec
        .filter(|&b| b > 0)
        .map(|b| lang.say("per_second", &[("size", Arg::Text(&size(lang, b)))]));
    let left = eta.map(|s| {
        let t = short_time(lang, u64::from(s));
        lang.say("about_left", &[("time", Arg::Text(&t))])
    });
    [rate, left]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// "3 s" under a minute, "1:12" from there.
fn short_time(lang: Lang, secs: u64) -> String {
    if secs < 60 {
        lang.say("seconds", &[("n", Arg::Number(secs))])
    } else {
        clock(secs)
    }
}

fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// "done, 3 s".
pub fn done_in(lang: Lang, secs: u64) -> String {
    let t = short_time(lang, secs);
    lang.say("done_in", &[("time", Arg::Text(&t))])
}

/// " The 86 MB downloaded will not be lost.": after a break, what stays for the resume.
pub fn kept(lang: Lang, bytes: u64) -> String {
    lang.say("kept", &[("size", Arg::Text(&size(lang, bytes)))])
}

/// "0:47 so far".
pub fn elapsed(lang: Lang, secs: u64) -> String {
    lang.say("elapsed", &[("time", Arg::Text(&clock(secs)))])
}

/// A version or a name inside right-to-left text, held left to right, else
/// «0.3.0-beta.1» comes apart around its hyphen.
fn ltr(lang: Lang, text: &str) -> String {
    if lang.rtl() {
        format!("\u{200e}{text}\u{200e}")
    } else {
        text.to_owned()
    }
}

/// A version as shown: its hyphen does not break the line.
pub fn version(v: &str) -> String {
    v.replace('-', "\u{2011}")
}

fn with_version(lang: Lang, key: &str, version: &str) -> String {
    lang.say(key, &[("version", Arg::Text(&ltr(lang, version)))])
}

/// The game look's words for the version the player came for (`look.rs`): the first
/// screen's title and lead, the install's title and what comes next.
pub fn game_title(lang: Lang, version: &str) -> String {
    with_version(lang, "game_title", version)
}

pub fn game_lead(lang: Lang, version: &str) -> String {
    with_version(lang, "game_lead", version)
}

pub fn game_working(lang: Lang, version: &str) -> String {
    with_version(lang, "game_working", version)
}

pub fn game_next(lang: Lang, version: &str) -> String {
    with_version(lang, "game_next", version)
}

/// "Report sent, number 3F2A-91C4." in bold, then what comes next.
pub fn report_sent(lang: Lang, number: &str) -> Vec<Span> {
    let bold = lang.say(
        "report_sent_bold",
        &[("number", Arg::Text(&ltr(lang, number)))],
    );
    vec![Span::bold(bold), Span::plain(lang.words().report_sent_rest)]
}

/// "Update the launcher to 0.2.0".
pub fn update_title(lang: Lang, ours: &str) -> String {
    with_version(lang, "update_title", ours)
}

/// "Now installed: 0.1.0. Your installations… stay as they are."
pub fn update_lead(lang: Lang, installed: Option<&str>) -> String {
    let rest = lang.words().lead_update;
    match installed {
        None => rest.to_owned(),
        Some(v) => format!("{} {rest}", with_version(lang, "update_lead", v)),
    }
}

/// The same version is installed.
pub fn same_title(lang: Lang, version: &str) -> String {
    with_version(lang, "same_title", version)
}

/// A newer version is installed.
pub fn newer_title(lang: Lang, version: Option<&str>) -> String {
    match version {
        Some(v) => with_version(lang, "newer_title_version", v),
        None => lang.say("newer_title", &[]),
    }
}

pub fn newer_lead(lang: Lang, ours: &str) -> String {
    with_version(lang, "newer_lead", ours)
}

/// "This computer has Windows 8.1."
pub fn old_lead(lang: Lang, name: &str) -> String {
    let windows = ltr(lang, &format!("Windows {name}"));
    lang.say("old_lead", &[("windows", Arg::Text(&windows))])
}

/// The legal line with the button's name and its two links.
pub fn legal(lang: Lang, button: &str) -> Vec<Span> {
    const TERMS: &str = "\u{1}";
    const PRIVACY: &str = "\u{2}";
    let w = lang.words();
    let line = lang.say(
        "legal",
        &[
            ("button", Arg::Text(button)),
            ("terms", Arg::Text(TERMS)),
            ("privacy", Arg::Text(PRIVACY)),
        ],
    );
    let mut spans = Vec::new();
    let mut rest = line.as_str();
    while let Some(at) =
        rest.find([TERMS.chars().next(), PRIVACY.chars().next()].map(Option::unwrap))
    {
        if at > 0 {
            spans.push(Span::plain(&rest[..at]));
        }
        if rest[at..].starts_with(TERMS) {
            spans.push(Span::link(w.terms, Action::Terms));
        } else {
            spans.push(Span::link(w.privacy, Action::Privacy));
        }
        rest = &rest[at + 1..];
    }
    if !rest.is_empty() {
        spans.push(Span::plain(rest));
    }
    spans
}

/// "Microsoft's installer ended with code 1603, and the component did not appear. …"
pub fn webview_failed(lang: Lang, code: Option<i32>) -> String {
    let code = code.map_or_else(|| "?".to_owned(), |c| c.to_string());
    lang.say("install_failed", &[("code", Arg::Text(&code))])
}

/// "Couldn't copy the files. Error code: 2."
pub fn package_failed(lang: Lang, code: Option<i32>) -> String {
    match code {
        Some(c) => lang.say("failed_package", &[("code", Arg::Text(&c.to_string()))]),
        None => lang.say("failed_package_plain", &[]),
    }
}

pub fn problem(lang: Lang, p: PathProblem) -> &'static str {
    let w = lang.words();
    match p {
        PathProblem::NotAbsolute | PathProblem::DriveRoot => w.problem_not_absolute,
        PathProblem::Network => w.problem_network,
        PathProblem::TooLong => w.problem_too_long,
        PathProblem::BadName => w.problem_bad_name,
        PathProblem::SystemFolder => w.problem_system,
        PathProblem::Locked => w.problem_locked,
        PathProblem::JavaLetters => w.problem_java,
    }
}

/// The uninstaller's words (stage 4).
pub struct UnWords {
    pub caption: &'static str,
    pub title: &'static str,
    pub lead: &'static str,
    pub everything: &'static str,
    pub keep_hint: &'static str,
    pub counting: &'static str,
    pub no_return: &'static str,
    pub no_return_plain: &'static str,
    pub accounts: &'static str,
    pub open_folder: &'static str,
    pub remove: &'static str,
    pub remove_all: &'static str,
    pub game_bold: &'static str,
    pub game_before: &'static str,
    pub game_wait: &'static str,
    pub working: &'static str,
    pub phase_program: &'static str,
    pub phase_data: &'static str,
    pub phase_accounts: &'static str,
    pub done_title: &'static str,
    pub erased: &'static str,
    /// Tiles of ours stayed in Steam because it was open.
    pub steam_open: &'static str,
    /// The mod sandbox's hidden accounts stayed.
    pub game_accounts: &'static str,
    pub failed_title: &'static str,
    pub not_installed: &'static str,
    /// "Why are you leaving?" in bold, then "You can skip this".
    pub why: [&'static str; 2],
    /// In the order of `reason::REASONS`.
    pub leave: [&'static str; 9],
    /// The field's question: without an answer or for the last one, then by the answer.
    pub hint: &'static str,
    pub hints: [&'static str; 8],
    pub logs: &'static str,
    pub logs_help: [&'static str; 3],
    pub done: &'static str,
    pub sending: &'static str,
    /// The look at the launcher itself (`health.rs`): its title and what is looked at.
    pub check: [&'static str; 2],
    pub broken_title: &'static str,
    pub broken_missing: &'static str,
    pub broken_damaged: &'static str,
    pub broken_webview: &'static str,
    pub fix: &'static str,
    pub space_title: &'static str,
    pub space_free: &'static str,
    pub mend_title: &'static str,
    pub mend_find: &'static str,
    pub mend_put: &'static str,
    pub mend_webview: &'static str,
    /// A title and what it means under it.
    pub stuck_download: [&'static str; 2],
    pub stuck_put: [&'static str; 2],
    pub stuck_open: [&'static str; 2],
    pub stuck_still: [&'static str; 2],
    pub told_sent: [&'static str; 2],
    pub told_failed: [&'static str; 2],
    pub restart: &'static str,
    pub mended_title: &'static str,
    pub mended_lead: &'static str,
    pub shortcut_title: &'static str,
    pub shortcut_lead: &'static str,
    pub shortcut_restore: &'static str,
    pub help: HelpWords,
}

/// "Drive C: needs 80 MB more. Free up some space and the fix will start by itself."
pub fn space_lead(lang: Lang, drive: char, missing: u64) -> String {
    /// Said in steps this large, rounded up: freeing exactly what is said is enough.
    const STEP: u64 = 10 * 1024 * 1024;
    let drive = drive.to_string();
    let size = size(lang, missing.div_ceil(STEP).max(1) * STEP);
    let args = [("drive", Arg::Text(&drive)), ("size", Arg::Text(&size))];
    lang.say("un.space.lead", &args)
}

/// "Error code: P-32".
pub fn code(lang: Lang, code: super::layout::Code) -> String {
    lang.say("un.stuck.code", &[("code", Arg::Text(&code.to_string()))])
}

/// "Your number: 3F2A-91C4".
pub fn told_number(lang: Lang, number: &str) -> String {
    lang.say("un.told.sent.number", &[("number", Arg::Text(number))])
}

/// "Downloading a fresh copy: 35%".
pub fn mend_download(lang: Lang, value: f32) -> String {
    let percent = percent(lang, value, None);
    lang.say("un.mend.download", &[("percent", Arg::Text(&percent))])
}

/// "Opening it now. Everything's still here: 12 worlds and 48 screenshots."
pub fn mended_lead(lang: Lang, scan: Option<crate::remove::Scan>) -> String {
    let parts: Vec<String> = scan
        .map(|s| {
            [
                count(lang, "count_worlds", s.worlds),
                count(lang, "count_screenshots", s.screenshots),
            ]
            .into_iter()
            .flatten()
            .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        return lang.un().mended_lead.to_owned();
    }
    let list = list(lang, &parts);
    lang.say("un.mended.lead_with", &[("list", Arg::Text(&list))])
}

/// A path inside text, read left to right in every language.
pub fn path(p: &str) -> String {
    format!("\u{202a}{p}\u{202c}")
}

/// "Also remove games, mods and worlds — 12 GB".
pub fn everything(lang: Lang, bytes: Option<u64>) -> String {
    let u = lang.un();
    let size = bytes.map_or_else(|| u.counting.to_owned(), |b| size(lang, b));
    format!("{} — {size}", u.everything)
}

/// "This cannot be undone: 12 worlds, 48 screenshots and 3 backups. Sign-ins to accounts
/// are erased from Windows too."
pub fn no_return(lang: Lang, scan: Option<crate::remove::Scan>) -> Vec<Span> {
    let u = lang.un();
    let parts: Vec<String> = scan
        .map(|s| {
            [
                count(lang, "count_worlds", s.worlds),
                count(lang, "count_screenshots", s.screenshots),
                count(lang, "count_backups", s.backups),
            ]
            .into_iter()
            .flatten()
            .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        vec![Span::bold(u.no_return_plain), Span::plain(u.accounts)]
    } else {
        vec![
            Span::bold(u.no_return.trim_end()),
            Span::plain(format!(" {}.{}", list(lang, &parts), u.accounts)),
        ]
    }
}

/// What the done screen says about the games, mods and worlds.
pub fn removed(
    lang: Lang,
    everything: bool,
    left: bool,
    accounts_left: bool,
    data: &str,
) -> String {
    let at = path(data);
    if left {
        lang.say("un.left", &[("path", Arg::Text(&at))])
    } else if everything && accounts_left {
        lang.say("un.accounts_left", &[])
    } else if everything {
        lang.un().erased.to_owned()
    } else {
        lang.say("un.kept", &[("path", Arg::Text(&at))])
    }
}

/// The note left in a kept data folder, with its size.
pub fn kept_note(lang: Lang, bytes: u64) -> String {
    lang.say("un.kept_note", &[("size", Arg::Text(&size(lang, bytes)))])
}

/// "Couldn't finish uninstalling. Error code: E-32. Close the launcher…".
pub fn remove_failed(lang: Lang, code: Option<Code>) -> String {
    match code {
        Some(c) => lang.say("un.failed_code", &[("code", Arg::Text(&c.to_string()))]),
        None => lang.say("un.failed_plain", &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(spans: Vec<Span>) -> String {
        spans.into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn found_lists_read_naturally() {
        let found = [
            Found {
                launcher: Launcher::Official,
                versions: 3,
                instances: 0,
                worlds: 12,
            },
            Found {
                launcher: Launcher::Prism,
                versions: 0,
                instances: 2,
                worlds: 1,
            },
        ];
        let ru = joined(super::found(Lang::Ru, &found));
        assert!(
            ru.contains(
                "Minecraft Launcher (3 версии, 12 миров) и Prism Launcher (2 установки, 1 мир)."
            ),
            "{ru}"
        );
        let en = joined(super::found(Lang::En, &found[..1]));
        assert!(
            en.contains("Minecraft Launcher (3 versions, 12 worlds)."),
            "{en}"
        );
    }

    #[test]
    fn sizes_and_progress() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert_eq!(size(Lang::Ru, 41 * GB), "41 ГБ");
        assert_eq!(size(Lang::Ru, 1536 * 1024 * 1024), "1,5 ГБ");
        assert_eq!(size(Lang::En, 1536 * 1024 * 1024), "1.5 GB");
        assert_eq!(size(Lang::En, 120 * 1024 * 1024), "120 MB");
        assert_eq!(percent(Lang::En, 1.2, None), "100%");
        assert_eq!(percent(Lang::En, 0.643, Some(2)), "64% · 2 s left");
        assert_eq!(elapsed(Lang::En, 47), "0:47 so far");
        assert_eq!(
            of_size(Lang::En, 86 * 1024 * 1024, Some(205 * 1024 * 1024)),
            "86 of 205 MB"
        );
        assert_eq!(free(Lang::En, 'C', 589 * GB), "Free on C: 589 GB.");
        assert!(free(Lang::Ru, 'D', 412 * GB).contains("412 ГБ"));
    }

    #[test]
    fn the_uninstaller_counts_read_naturally() {
        use crate::remove::Scan;
        let s = |worlds, screenshots, backups| {
            Some(Scan {
                bytes: 0,
                worlds,
                screenshots,
                backups,
            })
        };
        let ru = joined(no_return(Lang::Ru, s(12, 48, 3)));
        assert!(
            ru.contains("12 миров, 48 скриншотов и 3 резервные копии."),
            "{ru}"
        );
        let ru = joined(no_return(Lang::Ru, s(1, 0, 1)));
        assert!(ru.contains("1 мир и 1 резервная копия."), "{ru}");
        let en = joined(no_return(Lang::En, s(0, 1, 0)));
        assert!(en.contains(": 1 screenshot."), "{en}");
        assert_eq!(
            joined(no_return(Lang::Ru, None)),
            joined(no_return(Lang::Ru, s(0, 0, 0)))
        );
        assert!(everything(Lang::Ru, Some(13_314_398_618)).ends_with(" — 12 ГБ"));
        assert!(
            removed(Lang::En, false, false, false, r"D:\Games")
                .contains("\u{202a}D:\\Games\u{202c}")
        );
        // Sign-ins left in Windows are never told as erased.
        let accounts = removed(Lang::En, true, false, true, r"D:\Games");
        assert!(accounts.contains("Credential Manager"), "{accounts}");
        assert_ne!(accounts, removed(Lang::En, true, false, false, r"D:\Games"));
        assert!(removed(Lang::Ru, true, false, true, r"D:\Games").contains("диспетчере"));
        assert!(remove_failed(Lang::En, Some(Code('E', 32))).contains(" E-32"));
        assert!(!remove_failed(Lang::En, None).contains('{'));
    }

    #[test]
    fn languages() {
        assert_eq!(Lang::En.tag(), "en");
        assert_eq!(Lang::Ru.tag(), "ru");
        assert_eq!(Lang::Ar.tag(), "ar");
        assert!(Lang::Ar.rtl() && !Lang::Ru.rtl());
        assert_eq!(Lang::from_locale("ru-RU"), Lang::Ru);
        assert_eq!(Lang::from_locale("be-BY"), Lang::Ru);
        assert_eq!(Lang::from_locale("ar-SA"), Lang::Ar);
        assert_eq!(Lang::from_locale("xx-YY"), Lang::En);
        for l in langs() {
            assert_eq!(Lang::from_tag(l.tag()), Some(*l));
        }
        let pairs = [
            ("pt-BR", "pt-BR"),
            ("pt-PT", "pt-PT"),
            ("zh-TW", "zh-Hant"),
            ("zh-CN", "zh-Hans"),
            ("zh-Hans-TW", "zh-Hans"),
            ("sr-Latn-RS", "sr-Latn"),
            ("iw-IL", "he"),
            ("in-ID", "id"),
            ("nn-NO", "nb"),
            ("de-AT", "de"),
        ];
        for (locale, tag) in pairs {
            if let Some(l) = Lang::from_tag(tag) {
                assert_eq!(Lang::from_locale(locale), l, "{locale}");
            }
        }
        assert_eq!(Lang::from_locales(["tt-RU", "ru-RU", "en-US"]), Lang::Ru);
        assert_eq!(Lang::from_locales(["xx-YY", "ar-EG", "en-US"]), Lang::Ar);
        assert_eq!(Lang::from_locales(["en-US", "ru-RU"]), Lang::En);
        assert_eq!(Lang::from_locales(["xx-YY", ""]), Lang::En);
        let legal = legal(Lang::En, "Install");
        assert!(legal.iter().any(|s| s.link == Some(Action::Terms)));
        assert!(legal.iter().any(|s| s.link == Some(Action::Privacy)));
        assert!(joined(legal).contains("Install"));
    }

    /// Every language of the launcher that has a catalog is in the list, and the
    /// originals come first.
    #[test]
    fn the_list_follows_the_launcher() {
        let shared: serde_json::Value = serde_json::from_str(LANGUAGES_JSON).unwrap();
        let first = shared["languages"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap();
        assert_eq!(first, "ar");
        for (tag, _) in CATALOGS {
            assert!(
                Lang::from_tag(tag).is_some(),
                "{tag} has a catalog but no row"
            );
        }
        assert_eq!(langs().len(), CATALOGS.len());
    }

    /// Every template of every catalog reads, with the arguments the source uses.
    #[test]
    fn every_template_fills() {
        let args: &[(&str, Arg)] = &[
            ("n", Arg::Number(3)),
            ("list", Arg::Text("L")),
            ("code", Arg::Text("2")),
            ("button", Arg::Text("B")),
            ("terms", Arg::Text("T")),
            ("privacy", Arg::Text("P")),
            ("drive", Arg::Text("D")),
            ("size", Arg::Text("S")),
            ("place", Arg::Text("Q")),
            ("time", Arg::Text("0:01")),
            ("part", Arg::Text("1")),
            ("total", Arg::Text("2")),
            ("version", Arg::Text("1.0")),
            ("windows", Arg::Text("W")),
            ("path", Arg::Text("X")),
            ("from", Arg::Text("C:")),
            ("from_size", Arg::Text("4")),
            ("to", Arg::Text("D:")),
            ("to_size", Arg::Text("380")),
            ("number", Arg::Text("3F2A-91C4")),
            ("percent", Arg::Text("35%")),
            ("mod", Arg::Text("Iris")),
            ("needs", Arg::Text("Sodium")),
            ("date", Arg::Text("20 May")),
        ];
        let en = &Lang::En.catalog().map;
        for l in langs() {
            for (key, template) in &l.catalog().map {
                let filled = fill(l.tag(), template, args)
                    .unwrap_or_else(|| panic!("{} {key}: {template}", l.tag()));
                for (name, _) in args {
                    let wanted = en
                        .get(key)
                        .is_some_and(|t| t.contains(&format!("{{{name}")));
                    if wanted && *name != "n" {
                        assert!(
                            template.contains(&format!("{{{name}")),
                            "{} {key} lacks {{{name}}}",
                            l.tag()
                        );
                    }
                }
                assert!(!filled.contains('{'), "{} {key}", l.tag());
            }
            for n in 0..=1000 {
                assert!(!l.say("count_worlds", &[("n", Arg::Number(n))]).is_empty());
            }
        }
    }
}
