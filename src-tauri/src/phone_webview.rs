//! A phone whose WebView is too old for the launcher's page.
//! The page's code is built for Chrome 64 (`vite.config.ts`); below that it
//! fails to parse and the screen stays white. On start the core asks the app's Kotlin side
//! for the WebView's version and, when it is older, puts a native "update your phone's
//! browser" screen over the page, in the launcher's language.

/// The oldest WebView (Chrome) the page runs on: ES modules and `import()` came in 64.
pub const MIN_CHROME: u32 = 64;

/// The major version of a WebView's `versionName` ("63.0.3239.111" → 63); None when it does
/// not start with a number.
pub fn major(version: &str) -> Option<u32> {
    let digits: String = version
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .take(6)
        .collect();
    digits.parse().ok()
}

/// Whether the page cannot run on this WebView. An unknown version is let through: the
/// page is tried rather than refused on a guess.
pub fn too_old(version: &str) -> bool {
    major(version).is_some_and(|major| major < MIN_CHROME)
}

/// The screen's words in `language`, the WebView's name and version in its facts line.
pub fn words(language: &str, name: &str, version: &str) -> serde_json::Value {
    use crate::i18n::{Arg, fmt, t};
    let name = bounded(name);
    let version = bounded(version);
    serde_json::json!({
        "title": t(language, "oldWebView.title"),
        "body": t(language, "oldWebView.body"),
        "facts": fmt(
            language,
            "oldWebView.facts",
            &[
                ("name", Arg::Text(&name)),
                ("version", Arg::Text(&version)),
                ("min", Arg::Number(u64::from(MIN_CHROME))),
            ],
        ),
        "store": t(language, "oldWebView.store"),
        "settings": t(language, "oldWebView.settings"),
        "close": t(language, "oldWebView.close"),
        "tip": t(language, "oldWebView.tip"),
    })
}

/// What the phone said, cut to a line of plain characters.
fn bounded(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Asks the phone for its WebView and shows the screen when the page cannot run on it.
#[cfg(target_os = "android")]
pub fn check(app: tauri::AppHandle) {
    use tauri::Manager;
    let Some((name, version)) = crate::launch::android::web_view() else {
        return;
    };
    if !too_old(&version) {
        return;
    }
    let state = app.state::<crate::state::AppState>();
    state.console().warn(format!(
        "The phone's WebView {} is older than Chrome {MIN_CHROME}: the update screen is shown",
        major(&version).unwrap_or(0)
    ));
    let language = state.settings().language;
    crate::launch::android::old_web_view(words(language.as_str(), &name, &version));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_major_version_is_read_from_the_front() {
        assert_eq!(major("63.0.3239.111"), Some(63));
        assert_eq!(major(" 131.0.6778.81 "), Some(131));
        assert_eq!(major("64"), Some(64));
        assert_eq!(major(""), None);
        assert_eq!(major("beta-70"), None);
        assert_eq!(major("99999999999999.1"), Some(999_999));
    }

    #[test]
    fn only_a_known_version_below_64_is_too_old() {
        assert!(too_old("63.0.3239.111"));
        assert!(too_old("58.0.3029.83"));
        assert!(!too_old("64.0.3282.137"));
        assert!(!too_old("120.0.6099.230"));
        assert!(!too_old("unknown"));
        assert!(!too_old(""));
    }

    #[test]
    fn the_words_carry_the_name_version_and_floor() {
        for language in ["en", "ru"] {
            let words = words(language, "Android System WebView", "61.0.3163.98");
            for key in [
                "title", "body", "facts", "store", "settings", "close", "tip",
            ] {
                let text = words[key].as_str().unwrap_or_default();
                assert!(!text.is_empty(), "{language} {key}");
            }
            let facts = words["facts"].as_str().unwrap_or_default();
            assert!(
                facts.contains("Android System WebView 61.0.3163.98"),
                "{facts}"
            );
            assert!(facts.contains("64"), "{facts}");
        }
    }

    #[test]
    fn what_the_phone_says_is_cut_to_a_plain_line() {
        let words = words("en", &format!("Web\nView{}", "x".repeat(200)), "61\u{7}.0");
        let facts = words["facts"].as_str().unwrap_or_default();
        assert!(!facts.contains('\n') && !facts.contains('\u{7}'));
        assert!(facts.chars().count() < 160, "{facts}");
    }
}
