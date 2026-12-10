//! Native backend translations from `ui.native` in `src/locales/messages/*.json`.
//!
//! `build.rs` extracts only the `ui.native` subtree from every language catalog
//! into sorted static tables (`OUT_DIR/native_i18n.rs`), so lookup is O(log n)
//! with zero heap allocation, zero runtime JSON parsing, and panic-hook safety.
//! Missing keys or malformed templates fall back to the default catalog (`en`).

pub use i18n_fmt::Arg;

include!(concat!(env!("OUT_DIR"), "/native_i18n.rs"));

/// Resolves a launcher language setting or BCP-47 locale tag to a supported
/// catalog tag, defaulting to `"en"`.
pub fn tag(language: &str) -> &'static str {
    i18n_fmt::resolve_tag(language, TAGS).unwrap_or("en")
}

/// Returns `"rtl"` for right-to-left catalogs and `"ltr"` otherwise.
pub fn dir(language: &str) -> &'static str {
    if RTL_TAGS.contains(&tag(language)) {
        "rtl"
    } else {
        "ltr"
    }
}

/// Resolves an ordered list of preferred BCP-47 or POSIX locales to the first
/// supported catalog tag, or `None` when none match.
pub fn resolve_preferred<I, S>(locales: I) -> Option<&'static str>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    i18n_fmt::resolve_first(locales, TAGS)
}

fn lookup(entries: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    entries
        .binary_search_by_key(&key, |&(k, _)| k)
        .ok()
        .map(|idx| entries[idx].1)
}

fn entries_for(resolved: &str) -> &'static [(&'static str, &'static str)] {
    CATALOGS
        .iter()
        .find(|&&(t, _)| t == resolved)
        .map_or(ENGLISH, |&(_, entries)| entries)
}

/// Returns the static string for `key` in `language`, falling back to the
/// default catalog, or `None` if `key` is not in `ui.native`.
pub fn try_t(language: &str, key: &str) -> Option<&'static str> {
    let resolved = tag(language);
    lookup(entries_for(resolved), key).or_else(|| lookup(ENGLISH, key))
}

/// Returns the static string for `key` in `language`, falling back to the
/// default catalog (or `""` if unknown).
pub fn t(language: &str, key: &str) -> &'static str {
    try_t(language, key).unwrap_or("")
}

fn fmt_from(
    resolved: &str,
    entries: &[(&'static str, &'static str)],
    fallback: &[(&'static str, &'static str)],
    key: &str,
    args: &[(&str, Arg<'_>)],
) -> String {
    if let Some(tpl) = lookup(entries, key)
        && let Some(rendered) = i18n_fmt::fill(resolved, tpl, args)
    {
        return rendered;
    }
    if let Some(en_tpl) = lookup(fallback, key) {
        return i18n_fmt::fill("en", en_tpl, args).unwrap_or_else(|| en_tpl.to_owned());
    }
    String::new()
}

/// Formats `key` in `language` with ICU placeholders/plurals/select, falling
/// back to the default catalog when the key is missing or malformed.
pub fn fmt(language: &str, key: &str, args: &[(&str, Arg<'_>)]) -> String {
    let resolved = tag(language);
    fmt_from(resolved, entries_for(resolved), ENGLISH, key, args)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn tags_cover_all_supported_catalogs() {
        assert!(
            TAGS.len() >= 60,
            "expected >= 60 catalogs, got {}",
            TAGS.len()
        );
        assert_eq!(TAGS.first().copied(), Some("en"));
        assert_eq!(TAGS.len(), CATALOGS.len());
        for wanted in [
            "en", "ru", "ar", "de", "pt-BR", "pt-PT", "zh-Hans", "zh-Hant", "sr-Latn",
        ] {
            assert!(TAGS.contains(&wanted), "missing catalog tag {wanted}");
        }
    }

    #[test]
    fn tag_normalization_matches_bcp47_rules() {
        assert_eq!(tag("en"), "en");
        assert_eq!(tag("en-US"), "en");
        assert_eq!(tag("ru"), "ru");
        assert_eq!(tag("ru-RU"), "ru");
        assert_eq!(tag("be-BY"), "ru");
        assert_eq!(tag("ar-SA"), "ar");
        assert_eq!(tag("pt"), "pt-BR");
        assert_eq!(tag("pt-BR"), "pt-BR");
        assert_eq!(tag("pt-PT"), "pt-PT");
        assert_eq!(tag("zh-TW"), "zh-Hant");
        assert_eq!(tag("zh-CN"), "zh-Hans");
        assert_eq!(tag("sr-Latn-RS"), "sr-Latn");
        assert_eq!(tag("nn-NO"), "nb");
        assert_eq!(tag("tl-PH"), "fil");
        assert_eq!(tag("de-AT"), "de");
        assert_eq!(tag("zz-ZZ"), "en");
        assert_eq!(tag(""), "en");
    }

    #[test]
    fn fallback_uses_default_catalog_when_key_missing_or_malformed() {
        let en = [
            ("greet", "Hello {name}"),
            ("items", "{n, plural, one {# item} other {# items}}"),
        ];
        let broken = [("greet", "Broken {unclosed")];
        // Malformed template in target language falls back to default catalog.
        assert_eq!(
            fmt_from("de", &broken, &en, "greet", &[("name", Arg::Text("Alex"))]),
            "Hello Alex"
        );
        // Missing key in target language falls back to default catalog.
        assert_eq!(
            fmt_from("de", &broken, &en, "items", &[("n", Arg::Number(3))]),
            "3 items"
        );
        // Unknown key returns empty string without panicking.
        assert_eq!(fmt_from("de", &broken, &en, "nonexistent", &[]), "");
    }

    /// Collects placeholder names and whether each is used in a `plural` block.
    fn placeholder_kinds(template: &str) -> BTreeMap<String, bool> {
        let mut kinds = BTreeMap::new();
        let mut rest = template;
        while let Some(open) = rest.find('{') {
            let mut depth = 0usize;
            let mut close = None;
            for (i, c) in rest[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(open + i);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(close) = close else {
                break;
            };
            let inner = &rest[open + 1..close];
            let (name, is_plural) = match inner.split_once(',') {
                Some((n, kind)) => (n.trim(), kind.trim_start().starts_with("plural")),
                None => (inner.trim(), false),
            };
            if !name.is_empty() {
                let entry = kinds.entry(name.to_owned()).or_insert(false);
                *entry |= is_plural;
            }
            rest = &rest[close + 1..];
        }
        kinds
    }

    #[test]
    fn every_native_template_parses_and_formats_in_every_language() {
        for &(lang_tag, entries) in CATALOGS {
            for pair in entries.windows(2) {
                assert!(
                    pair[0].0 < pair[1].0,
                    "{lang_tag}: native keys not sorted ({} >= {})",
                    pair[0].0,
                    pair[1].0
                );
            }
            for &(key, tpl) in entries {
                let Some(en_tpl) = lookup(ENGLISH, key) else {
                    panic!("{lang_tag}: ui.native.{key} does not exist in en.json");
                };
                let kinds = placeholder_kinds(en_tpl);
                let args: Vec<(&str, Arg<'_>)> = kinds
                    .iter()
                    .map(|(name, &is_plural)| {
                        let value = if is_plural {
                            Arg::Number(3)
                        } else {
                            Arg::Text("X")
                        };
                        (name.as_str(), value)
                    })
                    .collect();
                let rendered = i18n_fmt::fill(lang_tag, tpl, &args).unwrap_or_else(|| {
                    panic!("{lang_tag}: ui.native.{key} failed to format: {tpl}")
                });
                assert!(
                    !rendered.contains('{') && !rendered.contains('}'),
                    "{lang_tag}: ui.native.{key} left raw braces: {rendered}"
                );
            }
        }
    }
}
