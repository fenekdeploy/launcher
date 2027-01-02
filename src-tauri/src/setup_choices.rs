//! What the Windows installer chose for the launcher.
//!
//! The installer writes [`FILE`] into the per-user configuration directory, beside
//! the data folder's pointer; for a portable launcher, beside the launcher and
//! its marker, so the choices travel with it. The launcher reads it at start, before the
//! main window takes its first look, and removes it once its choices are saved in the
//! settings (one it cannot use at once); until then it is read again at the next start.
//! A friend's invite stays in it until the interface takes it.
//!
//! The file may only carry the interface language for the first start, the
//! choice to turn the anonymous statistics **off**: nothing in it can turn
//! them back on, the choice to start **with the system** (off unless the
//! player ticked it; nothing in it turns it off), and the codes from the installer's
//! file name: a creator's, a short link's and a friend's
//! invite. A file that is too large, not a plain file, of another schema or
//! not JSON is removed and ignored.

use std::fs;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use crate::state::AppState;
use crate::storage::models::Language;

/// The installer's choices, in the per-user configuration directory.
pub const FILE: &str = "install-choices.json";
/// The only schema the launcher reads.
const SCHEMA: u64 = 1;
/// A real file is under 100 bytes; anything far larger is not the installer's.
const MAX_BYTES: u64 = 4096;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raw {
    schema_version: u64,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    stats: Option<bool>,
    #[serde(default)]
    autostart: Option<bool>,
    #[serde(default)]
    creator: Option<String>,
    #[serde(default)]
    link: Option<String>,
    #[serde(default)]
    invite: Option<String>,
}

/// What the launcher takes from the installer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Choices {
    /// The installer's language, for a launcher that has not shown its welcome yet.
    pub language: Option<Language>,
    /// The player turned the anonymous statistics off in the installer.
    pub stats_off: bool,
    /// The player asked the installer to start the launcher with Windows.
    pub autostart_on: bool,
    /// The creator's code in the installer's file name, when it is one.
    pub creator: Option<String>,
    /// A short link's code in the installer's file name,
    /// when it is one.
    pub link: Option<String>,
    /// The code of the friend's invite the player came by: the start asks about
    /// it as if its link was opened; no setting keeps it.
    pub invite: Option<String>,
}

impl Choices {
    pub fn is_empty(&self) -> bool {
        self.language.is_none()
            && !self.stats_off
            && !self.autostart_on
            && self.creator.is_none()
            && self.link.is_none()
            && self.invite.is_none()
    }
}

/// A short link's code: a network's prefix (one to three letters, shared/social.json
/// `short`) and up to three digits; the stats service checks the prefix.
pub fn link_code(code: &str) -> bool {
    let letters = code.bytes().take_while(u8::is_ascii_lowercase).count();
    let digits = &code[letters..];
    (1..=3).contains(&letters) && digits.len() <= 3 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// The site's marks after a file's own name: `r-` (a creator), `s-` (a short link) and
/// `i-` (a friend's invite).
const MARKS: [&str; 3] = ["r-", "s-", "i-"];

/// The word after `mark` in a downloaded file's name,
/// `<stem>[.s-<link>][.i-<invite>][.r-<creator>].<ext>` (an AppImage's; the installer
/// reads its own). A browser may add ` (1)` before the extension.
pub fn mark_in_name<'a>(name: &'a str, mark: &str) -> Option<&'a str> {
    if name.len() > 255 {
        return None;
    }
    let (stem, _) = name.rsplit_once('.')?;
    let stem = stem
        .strip_suffix(')')
        .and_then(|inner| inner.rsplit_once(" ("))
        .filter(|(_, n)| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(stem, |(before, _)| before);
    let parts: Vec<&str> = stem.split('.').collect();
    // The first part is the file's own name, never a mark.
    parts
        .iter()
        .skip(1)
        .rev()
        .take_while(|part| MARKS.iter().any(|m| part.starts_with(m)))
        .find_map(|part| part.strip_prefix(mark))
}

/// The short link's code in a downloaded file's name, or `None`.
pub fn link_in_name(name: &str) -> Option<String> {
    mark_in_name(name, "s-")
        .filter(|code| link_code(code))
        .map(str::to_owned)
}

/// The code of a friend's invite in a downloaded file's name, or `None`.
pub fn invite_in_name(name: &str) -> Option<String> {
    crate::friends::invite::read_code(mark_in_name(name, "i-")?)
}

/// The short link's code in the APK this phone installed: the site writes it into the
/// APK of a short link's visit (shared/apk-mark), and the
/// installed file is the downloaded one. `maps` is `/proc/self/maps`. `None` when there
/// is none.
pub fn link_in_apk(maps: &str, identifier: &str) -> Option<String> {
    link_of_apk(Path::new(own_apk(maps, identifier)?))
}

/// The launcher's own APK among the files the process maps
/// (`/data/app/…/<identifier>-…/base.apk` or `/data/app/…/<identifier>/base.apk`),
/// not another app's such as the WebView's.
fn own_apk<'a>(maps: &'a str, identifier: &str) -> Option<&'a str> {
    let with_dash = format!("/{identifier}-");
    let bare = format!("/{identifier}/");
    maps.lines()
        .filter_map(|line| line.split_whitespace().nth(5))
        .find(|path| {
            (path.starts_with("/data/app/") || path.starts_with("/mnt/expand/"))
                && path.ends_with("/base.apk")
                && (path.contains(&with_dash) || path.contains(&bare))
                && !path.contains("/../")
        })
}

/// The short link's code an APK carries, when it is one.
fn link_of_apk(path: &Path) -> Option<String> {
    let code = String::from_utf8(apk_mark::read_file(path, apk_mark::LINK)?).ok()?;
    link_code(&code).then_some(code)
}

/// Reads the installer's choices from `bytes`; `None` for anything but schema 1.
pub fn parse(bytes: &[u8]) -> Option<Choices> {
    let raw: Raw = serde_json::from_slice(bytes).ok()?;
    if raw.schema_version != SCHEMA {
        return None;
    }
    Some(Choices {
        language: raw.language.as_deref().and_then(Language::parse),
        // Only "off" counts: the statistics are on by default and the installer
        // never turns them on.
        stats_off: raw.stats == Some(false),
        // Only "on" counts: it is off by default, and the installer only says
        // what the player ticked.
        autostart_on: raw.autostart == Some(true),
        creator: raw.creator.filter(|c| crate::earn::creator_code(c)),
        link: raw.link.filter(|c| link_code(c)),
        invite: raw
            .invite
            .and_then(|c| crate::friends::invite::read_code(&c)),
    })
}

/// Reads the file in `config_dir` if it is a small plain file of the schema. One that is
/// not (too large, a link, a folder, junk) is removed at once; a good one stays until
/// [`done`], so choices that could not be saved are applied again at the next start.
pub fn read(config_dir: &Path) -> Option<Choices> {
    let path = config_dir.join(FILE);
    // Not followed: a link or a folder in its place is not the installer's.
    let meta = fs::symlink_metadata(&path).ok()?;
    let choices = if meta.is_file() && meta.len() <= MAX_BYTES {
        let mut bytes = Vec::new();
        fs::File::open(&path)
            .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
            .ok()
            .filter(|&read| read as u64 <= MAX_BYTES)
            .and_then(|_| parse(&bytes))
    } else {
        None
    };
    if choices.is_none() {
        done(config_dir);
    }
    choices
}

/// Removes the file: its choices are in the settings now.
pub fn done(config_dir: &Path) {
    let path = config_dir.join(FILE);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_dir() => {
            let _ = fs::remove_dir(&path);
        }
        Ok(_) => {
            let _ = fs::remove_file(&path);
        }
        Err(_) => {}
    }
}

/// Keeps a friend's invite in the file alone, for the next start, until the
/// interface takes it ([`invite_taken`]): the launcher can be closed during its welcome.
pub fn keep_invite(config_dir: &Path, code: &str) {
    done(config_dir);
    let kept = serde_json::json!({ "schemaVersion": SCHEMA, "invite": code });
    // Without the file it waits in this run only.
    let _ = fs::create_dir_all(config_dir)
        .and_then(|()| fs::write(config_dir.join(FILE), kept.to_string()));
}

/// The interface has the invite: a file that [`keep_invite`] left goes. One that still
/// holds choices of the installer stays for [`apply`].
pub fn invite_taken(config_dir: &Path) {
    if read(config_dir).is_some_and(|choices| {
        choices.invite.is_some()
            && Choices {
                invite: None,
                ..choices
            }
            .is_empty()
    }) {
        done(config_dir);
    }
}

/// The folder of [`FILE`]: a portable launcher's choices lie beside it (crates/setup
/// `write_choices`).
pub fn folder<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<std::path::PathBuf> {
    use tauri::Manager;
    crate::location::launcher_folder()
        .filter(|dir| dir.join(crate::location::PORTABLE_MARKER).is_file())
        .or_else(|| app.path().app_config_dir().ok())
}

/// What [`apply`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    /// The settings were saved: the file can go.
    pub saved: bool,
    /// The statistics were on and are off now, so what waits to be sent can go too.
    pub stats_turned_off: bool,
}

/// Applies the choices to the settings. The language counts only before the
/// welcome is gone through: later it is the player's own choice. When the settings
/// cannot be saved, the choices still hold for this run (the statistics stay off).
pub fn apply(state: &AppState, choices: &Choices) -> Applied {
    let before = state.settings().stats;
    let edit = |settings: &mut crate::storage::models::Settings| {
        if let Some(language) = &choices.language
            && !settings.onboarding.welcome_done
        {
            settings.language = language.clone();
        }
        // A launcher installed again by another creator's file keeps the first
        // code: the player came by that one.
        if let Some(code) = &choices.creator
            && settings.creator_code.is_none()
        {
            settings.creator_code = Some(code.clone());
        }
        if let Some(code) = &choices.link
            && settings.link_code.is_none()
        {
            settings.link_code = Some(code.clone());
        }
        // The installer wrote the `Run` value already; the start of the launcher
        // after this writes it again for its own path (`autostart::set`).
        if choices.autostart_on {
            settings.start_with_system = true;
        }
        if choices.stats_off {
            settings.stats = false;
            // The player chose in the installer: the notice about the
            // statistics has nothing left to tell.
            settings.stats_notice_seen = true;
            settings.stats_notice_read = crate::stats::STATS_NOTICE;
        }
    };
    let saved = state.edit_settings(edit).is_ok();
    if !saved {
        state.edit_settings_unsaved(edit);
    }
    Applied {
        saved,
        stats_turned_off: choices.stats_off && before,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("setup-choices-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_language_and_the_statistics_off() {
        let choices = parse(br#"{"schemaVersion":1,"language":"ru","stats":false}"#).unwrap();
        assert_eq!(choices.language.as_ref().map(Language::as_str), Some("ru"));
        assert!(choices.stats_off);
    }

    #[test]
    fn statistics_on_is_not_a_choice() {
        let choices = parse(br#"{"schemaVersion":1,"stats":true}"#).unwrap();
        assert!(!choices.stats_off);
        assert!(choices.is_empty());
    }

    #[test]
    fn reads_the_creators_code_only_when_it_is_one() {
        let choices = parse(br#"{"schemaVersion":1,"creator":"abc2345"}"#).unwrap();
        assert_eq!(choices.creator.as_deref(), Some("abc2345"));
        assert!(!choices.is_empty());
        for junk in [
            r#"{"schemaVersion":1,"creator":"ABC2345"}"#,
            r#"{"schemaVersion":1,"creator":"abc234"}"#,
            r#"{"schemaVersion":1,"creator":"../../x"}"#,
            r#"{"schemaVersion":1,"creator":""}"#,
        ] {
            assert_eq!(parse(junk.as_bytes()).unwrap().creator, None, "{junk}");
        }
        assert_eq!(parse(br#"{"schemaVersion":1,"creator":7}"#), None);
    }

    #[test]
    fn reads_a_friends_invite_only_when_it_is_one() {
        let choices = parse(br#"{"schemaVersion":1,"invite":"k7qm3xrp"}"#).unwrap();
        assert_eq!(choices.invite.as_deref(), Some("k7qm3xrp"));
        assert!(!choices.is_empty());
        for junk in ["k7qm3xr", "k7qm3xr0", "../../x", ""] {
            let raw = format!(r#"{{"schemaVersion":1,"invite":"{junk}"}}"#);
            assert_eq!(parse(raw.as_bytes()).unwrap().invite, None, "{junk}");
        }
    }

    #[test]
    fn a_friends_invite_stays_until_it_is_taken() {
        let dir = temp().join("not-there-yet");
        invite_taken(&dir);
        keep_invite(&dir, "k7qm3xrp");
        let kept = read(&dir).unwrap();
        assert_eq!(kept.invite.as_deref(), Some("k7qm3xrp"));
        assert!(kept.language.is_none() && !kept.autostart_on && !kept.stats_off);
        invite_taken(&dir);
        assert!(!dir.join(FILE).exists());
        // Choices that could not be saved yet are not lost with it.
        let raw = r#"{"schemaVersion":1,"stats":false,"invite":"k7qm3xrp"}"#;
        fs::write(dir.join(FILE), raw).unwrap();
        invite_taken(&dir);
        assert!(read(&dir).unwrap().stats_off);
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn reads_every_mark_of_a_downloaded_name() {
        let name = "Fenek.AppImage.s-tt2.i-k7qm3xrp.r-abc2345 (1).AppImage";
        assert_eq!(link_in_name(name).as_deref(), Some("tt2"));
        assert_eq!(invite_in_name(name).as_deref(), Some("k7qm3xrp"));
        assert_eq!(
            crate::earn::creator_in_name(name).as_deref(),
            Some("abc2345")
        );
        for name in [
            "Fenek.AppImage",
            "i-k7qm3xrp.AppImage",
            "Fenek.i-k7qm3xr0.AppImage",
            "Fenek.i-k7qm3xrp.x.AppImage",
        ] {
            assert_eq!(invite_in_name(name), None, "{name}");
        }
    }

    #[test]
    fn the_start_with_the_system_is_only_ever_turned_on() {
        let choices = parse(br#"{"schemaVersion":1,"autostart":true}"#).unwrap();
        assert!(choices.autostart_on);
        assert!(!choices.is_empty());
        for other in [
            r#"{"schemaVersion":1,"autostart":false}"#,
            r#"{"schemaVersion":1}"#,
        ] {
            let choices = parse(other.as_bytes()).unwrap();
            assert!(!choices.autostart_on, "{other}");
            assert!(choices.is_empty(), "{other}");
        }
        assert_eq!(parse(br#"{"schemaVersion":1,"autostart":"true"}"#), None);
        assert_eq!(parse(br#"{"schemaVersion":1,"autostart":1}"#), None);
    }

    #[test]
    fn junk_is_ignored() {
        assert_eq!(parse(b"not json"), None);
        assert_eq!(parse(br#"{"language":"ru"}"#), None, "no schema");
        assert_eq!(
            parse(br#"{"schemaVersion":2,"stats":false}"#),
            None,
            "other schema"
        );
        assert_eq!(parse(br#"{"schemaVersion":"1"}"#), None);
        assert_eq!(parse(br#"{"schemaVersion":1,"stats":"false"}"#), None);
        let odd = parse(br#"{"schemaVersion":1,"language":"../../x","extra":[1,2]}"#).unwrap();
        assert_eq!(odd.language, None, "a malformed tag is dropped");
        let long = format!(r#"{{"schemaVersion":1,"language":"{}"}}"#, "a".repeat(5000));
        assert_eq!(parse(long.as_bytes()).unwrap().language, None);
    }

    #[test]
    fn the_file_stays_until_its_choices_are_saved() {
        let dir = temp();
        fs::write(dir.join(FILE), br#"{"schemaVersion":1,"stats":false}"#).unwrap();
        assert!(read(&dir).unwrap().stats_off);
        assert!(dir.join(FILE).exists(), "kept until done");
        assert!(read(&dir).unwrap().stats_off);
        done(&dir);
        assert!(!dir.join(FILE).exists());
        assert_eq!(read(&dir), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_large_or_broken_file_is_removed_unread() {
        let dir = temp();
        let mut big = br#"{"schemaVersion":1,"stats":false}"#.to_vec();
        big.extend(std::iter::repeat_n(b' ', MAX_BYTES as usize));
        fs::write(dir.join(FILE), &big).unwrap();
        assert_eq!(read(&dir), None);
        assert!(!dir.join(FILE).exists());
        fs::write(dir.join(FILE), b"\xff\xfe junk").unwrap();
        assert_eq!(read(&dir), None);
        assert!(!dir.join(FILE).exists());
        fs::create_dir(dir.join(FILE)).unwrap();
        assert_eq!(read(&dir), None);
        assert!(!dir.join(FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let dir = temp();
        let target = dir.join("elsewhere.json");
        fs::write(&target, br#"{"schemaVersion":1,"stats":false}"#).unwrap();
        std::os::unix::fs::symlink(&target, dir.join(FILE)).unwrap();
        assert_eq!(read(&dir), None);
        assert!(target.exists(), "the link's target stays");
        assert!(fs::symlink_metadata(dir.join(FILE)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    fn state_in(dir: &Path) -> AppState {
        AppState::initialize(
            crate::storage::paths::DataRoot::new(dir.join("data")),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
            Box::new(crate::state::NoopSink),
        )
    }

    #[test]
    fn a_first_start_takes_the_language_and_the_statistics_off() {
        let dir = temp();
        let state = state_in(&dir);
        assert!(state.settings().stats, "on by default");
        let choices = parse(br#"{"schemaVersion":1,"language":"ar","stats":false}"#).unwrap();
        assert!(apply(&state, &choices).stats_turned_off);
        let settings = state.settings();
        assert_eq!(settings.language.as_str(), "ar");
        assert!(!settings.stats);
        assert!(settings.stats_notice_seen);
        drop(state);
        let again = state_in(&dir);
        assert!(!again.settings().stats, "saved");
        assert_eq!(again.settings().language.as_str(), "ar");
        assert!(!apply(&again, &choices).stats_turned_off, "already off");
        drop(again);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn after_the_welcome_the_language_stays_the_players() {
        let dir = temp();
        let state = state_in(&dir);
        state
            .edit_settings(|s| {
                s.language = Language::parse("en").unwrap();
                s.onboarding.welcome_done = true;
            })
            .unwrap();
        let choices = parse(br#"{"schemaVersion":1,"language":"ru"}"#).unwrap();
        assert!(!apply(&state, &choices).stats_turned_off);
        assert_eq!(state.settings().language.as_str(), "en");
        assert!(
            state.settings().stats,
            "nothing turns the statistics on or off here"
        );
        drop(state);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn initial_os_language_applies_only_on_clean_start_and_yields_to_installer() {
        let dir = temp();
        let state = state_in(&dir);
        assert!(state.settings_is_new(), "no settings.json on first launch");
        state.apply_initial_language(Language::parse("ru").unwrap());
        assert_eq!(state.settings().language.as_str(), "ru");
        assert!(
            !dir.join("settings.json").exists(),
            "in-memory preselection does not write settings.json on its own"
        );
        // Explicit installer choice still overrides the OS language.
        let choices = parse(br#"{"schemaVersion":1,"language":"ar"}"#).unwrap();
        apply(&state, &choices);
        assert_eq!(state.settings().language.as_str(), "ar");
        drop(state);

        // On subsequent starts, settings.json exists so OS language must not override it.
        let again = state_in(&dir);
        assert!(!again.settings_is_new());
        again.apply_initial_language(Language::parse("de").unwrap());
        assert_eq!(again.settings().language.as_str(), "ar");
        drop(again);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn statistics_turned_off_by_the_player_stay_off() {
        let dir = temp();
        let state = state_in(&dir);
        state.edit_settings(|s| s.stats = false).unwrap();
        let choices = parse(br#"{"schemaVersion":1,"stats":true}"#).unwrap();
        apply(&state, &choices);
        assert!(!state.settings().stats);
        drop(state);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_installer_turns_the_start_with_the_system_on() {
        let dir = temp();
        let state = state_in(&dir);
        assert!(!state.settings().start_with_system, "off by default");
        let choices = parse(br#"{"schemaVersion":1,"autostart":true}"#).unwrap();
        assert!(
            !apply(&state, &choices).stats_turned_off,
            "it turns no statistics off"
        );
        assert!(state.settings().start_with_system);
        assert!(state.settings().stats);
        // Nothing in the file turns it off again.
        let off = parse(br#"{"schemaVersion":1,"autostart":false}"#).unwrap();
        apply(&state, &off);
        assert!(state.settings().start_with_system);
        drop(state);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_first_creators_code_stays() {
        let dir = temp();
        let state = state_in(&dir);
        let first = parse(br#"{"schemaVersion":1,"creator":"abc2345"}"#).unwrap();
        assert!(
            !apply(&state, &first).stats_turned_off,
            "a code turns nothing off"
        );
        assert_eq!(state.settings().creator_code.as_deref(), Some("abc2345"));
        assert!(state.settings().stats, "nor on or off");
        let second = parse(br#"{"schemaVersion":1,"creator":"xyz6789"}"#).unwrap();
        apply(&state, &second);
        assert_eq!(state.settings().creator_code.as_deref(), Some("abc2345"));
        drop(state);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_first_short_link_stays_and_junk_is_left_out() {
        let dir = temp();
        let state = state_in(&dir);
        let first = parse(br#"{"schemaVersion":1,"link":"tt2","creator":"abc2345"}"#).unwrap();
        assert!(!apply(&state, &first).stats_turned_off);
        assert_eq!(state.settings().link_code.as_deref(), Some("tt2"));
        assert_eq!(state.settings().creator_code.as_deref(), Some("abc2345"));
        apply(
            &state,
            &parse(br#"{"schemaVersion":1,"link":"yt"}"#).unwrap(),
        );
        assert_eq!(state.settings().link_code.as_deref(), Some("tt2"));
        for junk in ["tt1234", "TT2", "abcd", "2", "", "tt2'--"] {
            let raw = format!(r#"{{"schemaVersion":1,"link":"{junk}"}}"#);
            assert_eq!(parse(raw.as_bytes()).unwrap().link, None, "{junk}");
        }
        drop(state);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_appimage_s_name_gives_its_short_link() {
        for (name, code) in [
            ("Launcher.s-tt2.AppImage", Some("tt2")),
            ("Launcher.s-tt2.r-abc2345 (1).AppImage", Some("tt2")),
            ("Launcher.r-abc2345.AppImage", None),
            ("Launcher.s-tt1234.AppImage", None),
            ("s-tt2.AppImage", None),
            ("Launcher.s-tt2.x.AppImage", None),
        ] {
            assert_eq!(link_in_name(name).as_deref(), code, "{name}");
        }
    }

    /// The APK of a short link's visit, as the site makes it: a signing block with a v2
    /// entry and the link's, then the central directory and its end record.
    fn marked_apk(code: &[u8]) -> Vec<u8> {
        let mut out = b"PK\x03\x04 the files ".to_vec();
        let mut body = Vec::new();
        for (id, value) in [(0x7109_871a_u32, &b"v2"[..]), (apk_mark::LINK, code)] {
            body.extend_from_slice(&(value.len() as u64 + 4).to_le_bytes());
            body.extend_from_slice(&id.to_le_bytes());
            body.extend_from_slice(value);
        }
        let size = (body.len() as u64 + 24).to_le_bytes();
        out.extend_from_slice(&size);
        out.extend_from_slice(&body);
        out.extend_from_slice(&size);
        out.extend_from_slice(b"APK Sig Block 42");
        let directory = out.len() as u32;
        out.extend_from_slice(b"PK\x01\x02 the directory");
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&18_u32.to_le_bytes());
        out.extend_from_slice(&directory.to_le_bytes());
        out.extend_from_slice(&[0; 2]);
        out
    }

    #[test]
    fn a_phone_reads_its_short_link_from_its_own_apk() {
        let maps = "7000-7100 r--p 00000000 fd:01 1 /system/lib64/libc.so\n\
             7100-7200 r--p 00000000 fd:01 2 /data/app/~~c3/com.google.android.webview-d4/base.apk\n\
             7200-7300 r-xp 00000000 fd:01 3 /data/app/~~a1/to.fenek.launcher-b2/lib/arm64/libapp.so\n\
             7300-7400 r--p 00000000 fd:01 3 /data/app/~~a1/to.fenek.launcher-b2/base.apk\n";
        assert_eq!(
            own_apk(maps, "to.fenek.launcher"),
            Some("/data/app/~~a1/to.fenek.launcher-b2/base.apk")
        );
        assert_eq!(
            own_apk(
                "7300-7400 r--p 00000000 fd:01 3 /data/app/to.fenek.launcher/base.apk\n",
                "to.fenek.launcher"
            ),
            Some("/data/app/to.fenek.launcher/base.apk")
        );
        assert_eq!(
            own_apk(
                "7300-7400 r--p 00000000 fd:01 3 /data/app/to.fenek.launcher.other/base.apk\n",
                "to.fenek.launcher"
            ),
            None
        );
        assert_eq!(own_apk(maps, "to.fenek"), None);
        for junk in [
            "",
            "junk\n\n  \u{0}",
            "1-2 r--p 0 0 1 /sdcard/to.fenek.launcher-b2/base.apk",
            "1-2 r--p 0 0 1 /data/app/x/../to.fenek.launcher-b2/base.apk",
            "1-2 r--p 0 0 1 /data/app/~~a1/to.fenek.launcher-b2/split.apk",
        ] {
            assert_eq!(own_apk(junk, "to.fenek.launcher"), None, "{junk:?}");
        }
        let dir = temp();
        let apk = dir.join("base.apk");
        for (code, read) in [
            (&b"tt2"[..], Some("tt2")),
            (b"x", Some("x")),
            (b"tt1234", None),
            (b"TT2", None),
            (b"", None),
            (b"tt2'--", None),
            (b"\xff\xfe", None),
        ] {
            fs::write(&apk, marked_apk(code)).unwrap();
            assert_eq!(link_of_apk(&apk).as_deref(), read, "{code:?}");
        }
        fs::write(&apk, b"not an APK").unwrap();
        assert_eq!(link_of_apk(&apk), None);
        assert_eq!(link_of_apk(&dir.join("none.apk")), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_folder_is_nothing() {
        assert_eq!(read(Path::new("/no/such/folder/for/the/launcher")), None);
    }
}
