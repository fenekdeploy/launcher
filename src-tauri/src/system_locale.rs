//! Preferred OS languages across Windows, macOS, Linux, and Android.
//!
//! Used both to choose the interface language on a clean first start (when
//! `settings.json` does not exist yet) and for the anonymous OS-language fact
//! in [`crate::stats::system`].
//!
//! Platform sources:
//! - **Android (API 26+):** `activity.resources.configuration.locales` +
//!   `LocaleList.getDefault()` via `GamePlugin.locales`, avoiding `sys-locale`'s
//!   `__system_property_get("persist.sys.locale")` which SELinux on Android 8+
//!   often blocks (falling back to the factory `ro.product.locale`).
//! - **Linux / Unix:** GNU gettext environment variable order (`LANGUAGE`,
//!   `LC_ALL`, `LC_MESSAGES`, `LANG`), preserving `@latin`/`@cyrillic` script
//!   modifiers (`sr_RS.UTF-8@latin` → `sr-Latn-RS`) and honoring `C`/`POSIX`.
//! - **Windows (10/11):** `GetUserPreferredUILanguages(MUI_LANGUAGE_NAME)` via
//!   `sys-locale`.
//! - **macOS (11+):** `CFLocaleCopyPreferredLanguages()` via `sys-locale`.

use crate::storage::models::Language;

/// Returns the user's preferred OS locales as BCP-47 tags, most preferred first.
pub fn preferred() -> Vec<String> {
    #[cfg(target_os = "android")]
    {
        if let Some(tags) = crate::launch::android::locales() {
            return tags;
        }
        sys_locale::get_locales().collect()
    }

    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        unix_from_env(|key| std::env::var(key).ok())
    }

    #[cfg(any(windows, target_vendor = "apple"))]
    {
        sys_locale::get_locales().collect()
    }

    #[cfg(not(any(windows, unix)))]
    {
        Vec::new()
    }
}

/// Resolves the best supported launcher catalog language for the current OS, or
/// `None` when none of the OS locales match a shipped catalog.
pub fn initial_language() -> Option<Language> {
    resolve_initial_language(preferred())
}

/// Resolves an ordered list of preferred OS locales to a supported [`Language`].
pub fn resolve_initial_language<I, S>(locales: I) -> Option<Language>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    crate::i18n::resolve_preferred(locales).and_then(Language::parse)
}

#[cfg(any(
    test,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
))]
fn unix_from_env(get: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let non_empty = |key: &str| {
        get(key)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };

    let lc_all = non_empty("LC_ALL");
    let lc_messages = non_empty("LC_MESSAGES");
    let lang = non_empty("LANG");

    // Per GNU gettext, when the active message locale is explicitly C or POSIX,
    // `LANGUAGE` is ignored and no locale translation should be auto-selected.
    let effective = lc_all
        .as_deref()
        .or(lc_messages.as_deref())
        .or(lang.as_deref());
    if effective.is_some_and(is_posix_c) {
        return Vec::new();
    }

    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |raw: &str| {
        if let Some(tag) = posix_to_bcp47(raw)
            && !out
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&tag))
        {
            out.push(tag);
        }
    };

    if let Some(language) = non_empty("LANGUAGE") {
        for part in language.split(':') {
            push_unique(part);
        }
    }
    for value in [lc_all, lc_messages, lang].into_iter().flatten() {
        push_unique(&value);
    }
    out
}

#[cfg(any(
    test,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
))]
fn is_posix_c(raw: &str) -> bool {
    let base = raw.trim().split(['.', '@']).next().unwrap_or("");
    base.eq_ignore_ascii_case("c") || base.eq_ignore_ascii_case("posix")
}

#[cfg(any(
    test,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
))]
fn posix_to_bcp47(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || is_posix_c(trimmed) {
        return None;
    }
    let (before_at, modifier) = trimmed.split_once('@').unwrap_or((trimmed, ""));
    let base = before_at.split('.').next().unwrap_or("").trim();
    if base.is_empty() {
        return None;
    }
    let bcp = base.replace('_', "-");
    let script = if modifier.eq_ignore_ascii_case("latin") {
        Some("Latn")
    } else if modifier.eq_ignore_ascii_case("cyrillic") {
        Some("Cyrl")
    } else {
        None
    };
    let Some(script) = script else {
        return Some(bcp);
    };
    let lower = bcp.to_ascii_lowercase();
    if lower
        .split('-')
        .skip(1)
        .any(|part| part.eq_ignore_ascii_case(script))
    {
        return Some(bcp);
    }
    match bcp.split_once('-') {
        Some((primary, rest)) => Some(format!("{primary}-{script}-{rest}")),
        None => Some(format!("{bcp}-{script}")),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> Vec<String> {
        let map: HashMap<&str, String> = pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        unix_from_env(|key| map.get(key).cloned())
    }

    #[test]
    fn unix_env_preserves_latin_and_cyrillic_modifiers() {
        assert_eq!(env_of(&[("LANG", "sr_RS.UTF-8@latin")]), vec!["sr-Latn-RS"]);
        assert_eq!(env_of(&[("LANG", "sr_ME@latin")]), vec!["sr-Latn-ME"]);
        assert_eq!(
            env_of(&[("LANG", "uz_UZ.UTF-8@cyrillic")]),
            vec!["uz-Cyrl-UZ"]
        );
        assert_eq!(env_of(&[("LANG", "de_DE.UTF-8@euro")]), vec!["de-DE"]);
        assert_eq!(
            resolve_initial_language(env_of(&[("LANG", "sr_RS.UTF-8@latin")]))
                .as_ref()
                .map(Language::as_str),
            Some("sr-Latn")
        );
        assert_eq!(
            resolve_initial_language(env_of(&[("LANG", "sr_RS.UTF-8")]))
                .as_ref()
                .map(Language::as_str),
            Some("sr")
        );
    }

    #[test]
    fn unix_env_honors_gnu_gettext_priority_and_posix_c() {
        // Explicit LC_ALL=C or POSIX suppresses LANGUAGE per GNU gettext.
        assert!(env_of(&[("LC_ALL", "C"), ("LANGUAGE", "ru:en")]).is_empty());
        assert!(env_of(&[("LC_ALL", "C.UTF-8"), ("LANG", "ru_RU.UTF-8")]).is_empty());
        assert!(env_of(&[("LC_ALL", "POSIX"), ("LANGUAGE", "de")]).is_empty());
        assert!(env_of(&[("LANG", "C.UTF-8"), ("LANGUAGE", "ru")]).is_empty());

        // LANGUAGE list precedes LC_MESSAGES and LANG, deduplicated case-insensitively.
        assert_eq!(
            env_of(&[
                ("LANGUAGE", "tt_RU:uk_UA:ru:en_US"),
                ("LANG", "ru_RU.UTF-8"),
            ]),
            vec!["tt-RU", "uk-UA", "ru", "en-US", "ru-RU"]
        );
        assert_eq!(
            resolve_initial_language(env_of(&[
                ("LANGUAGE", "tt_RU:uk_UA:ru:en_US"),
                ("LANG", "ru_RU.UTF-8"),
            ]))
            .as_ref()
            .map(Language::as_str),
            Some("uk")
        );
    }

    #[test]
    fn resolves_ordered_locales_across_platforms() {
        let pick = |list: &[&str]| {
            resolve_initial_language(list)
                .as_ref()
                .map(Language::as_str)
                .map(str::to_owned)
        };
        assert_eq!(pick(&["ru-RU", "en-US"]).as_deref(), Some("ru"));
        assert_eq!(pick(&["tt-RU", "ru-RU", "en-US"]).as_deref(), Some("ru"));
        assert_eq!(pick(&["en-US", "ru-RU"]).as_deref(), Some("en"));
        assert_eq!(pick(&["zh-Hans-TW", "en-US"]).as_deref(), Some("zh-Hans"));
        assert_eq!(pick(&["zh-Hant-HK", "en-US"]).as_deref(), Some("zh-Hant"));
        assert_eq!(pick(&["iw-IL"]).as_deref(), Some("he"));
        assert_eq!(pick(&["in-ID"]).as_deref(), Some("id"));
        assert_eq!(pick(&["ar-EG-u-nu-latn"]).as_deref(), Some("ar"));
        assert_eq!(pick(&["xx-YY", "POSIX"]), None);
    }
}
