//! ICU message formatting and locale tag matching shared by the launcher core
//! and its Windows installer.
//!
//! Supports `{name}` placeholders, `{n, plural, =0 {…} one {…} other {…}}` with
//! `#` for the number (CLDR cardinal rules for every language in the catalog),
//! and `{kind, select, a {…} other {…}}`.

/// A value substituted into a message template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg<'a> {
    Text(&'a str),
    Number(u64),
}

/// Formats `template` in `tag` with `args`.
///
/// Supports `{name}`, `{n, plural, …}` (with `#` for the number), and
/// `{kind, select, …}`. Returns `None` when the template is malformed or
/// references a missing or mismatched argument.
pub fn fill(tag: &str, template: &str, args: &[(&str, Arg<'_>)]) -> Option<String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let inner_start = open + 1;
        let close = matching(rest, open)?;
        let inner = &rest[inner_start..close];
        out.push_str(&argument(tag, inner, args)?);
        rest = &rest[close + 1..];
    }
    if rest.contains('}') {
        return None;
    }
    out.push_str(rest);
    Some(out)
}

/// Finds the closing brace matching the opening brace at `open`.
fn matching(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

fn argument(tag: &str, inner: &str, args: &[(&str, Arg<'_>)]) -> Option<String> {
    let (name, kind) = match inner.split_once(',') {
        Some((name, kind)) => (name.trim(), Some(kind)),
        None => (inner.trim(), None),
    };
    let value = args.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)?;
    let Some(kind) = kind else {
        return Some(match value {
            Arg::Text(t) => t.to_owned(),
            Arg::Number(n) => n.to_string(),
        });
    };
    let trimmed = kind.trim_start();
    if let Some(after) = trimmed.strip_prefix("plural") {
        let branches = after.trim_start().strip_prefix(',')?;
        let Arg::Number(n) = value else {
            return None;
        };
        return format_plural(tag, branches, n, args);
    }
    if let Some(after) = trimmed.strip_prefix("select") {
        let branches = after.trim_start().strip_prefix(',')?;
        // A number selects by its digits, as in ICU: only `other` fits one in practice.
        let choice = match value {
            Arg::Text(t) => t.to_owned(),
            Arg::Number(n) => n.to_string(),
        };
        return format_select(tag, branches, &choice, args);
    }
    if let Some(after) = trimmed.strip_prefix("number")
        && (after.is_empty() || after.trim_start().starts_with(','))
    {
        return Some(match value {
            Arg::Number(n) => n.to_string(),
            Arg::Text(t) => t.to_owned(),
        });
    }
    None
}

fn format_plural(tag: &str, branches: &str, n: u64, args: &[(&str, Arg<'_>)]) -> Option<String> {
    let category = plural(tag, n);
    let exact = format!("={n}");
    let mut chosen: Option<&str> = None;
    let mut other: Option<&str> = None;
    let mut rest = branches;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let open = rest.find('{')?;
        let selector = rest[..open].trim();
        let close = matching(rest, open)?;
        let body = &rest[open + 1..close];
        if !matches!(selector, "zero" | "one" | "two" | "few" | "many" | "other")
            && !selector
                .strip_prefix('=')
                .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
        {
            return None;
        }
        if selector == exact || (selector == category && chosen.is_none()) {
            chosen = Some(body);
        }
        if selector == "other" {
            other = Some(body);
        }
        rest = &rest[close + 1..];
    }
    let body = chosen.or(other)?;
    fill(tag, &body.replace('#', &n.to_string()), args)
}

fn format_select(
    tag: &str,
    branches: &str,
    choice: &str,
    args: &[(&str, Arg<'_>)],
) -> Option<String> {
    let mut chosen: Option<&str> = None;
    let mut other: Option<&str> = None;
    let mut rest = branches;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let open = rest.find('{')?;
        let selector = rest[..open].trim();
        if selector.is_empty() || selector.chars().any(char::is_whitespace) {
            return None;
        }
        let close = matching(rest, open)?;
        let body = &rest[open + 1..close];
        if selector == choice {
            chosen = Some(body);
        }
        if selector == "other" {
            other = Some(body);
        }
        rest = &rest[close + 1..];
    }
    let body = chosen.or(other)?;
    fill(tag, body, args)
}

/// Normalizes a BCP-47 or POSIX locale tag (`"pt-BR"`, `"zh-TW"`, `"zh-Hans-TW"`,
/// `"sr-Latn-RS"`, `"sr_RS.UTF-8@latin"`, `"iw-IL"`, `"ar-EG-u-nu-latn"`) to the
/// canonical catalog tag it maps to, or an empty string for non-language locales
/// such as `"C"`, `"POSIX"`, and `"und"`.
pub fn normalize_tag(locale: &str) -> String {
    let trimmed = locale.trim();
    let (before_at, modifier) = trimmed.split_once('@').unwrap_or((trimmed, ""));
    let base = before_at.split('.').next().unwrap_or("");
    let lower = base.to_ascii_lowercase();
    let modifier_lower = modifier.to_ascii_lowercase();
    let mut parts: Vec<&str> = Vec::new();
    for (idx, part) in lower
        .split(['-', '_'])
        .filter(|p| !p.is_empty())
        .enumerate()
    {
        // Stop at BCP-47 extension/private-use singletons (`-u-`, `-x-`, `-t-`)
        // so extension subtags never confuse script or region checks.
        if idx > 0 && part.len() == 1 {
            break;
        }
        parts.push(part);
    }
    let first = parts.first().copied().unwrap_or("");
    let has = |p: &str| parts.iter().skip(1).any(|x| *x == p);
    let modifier_latin = modifier_lower == "latin";
    let modifier_cyrillic = modifier_lower == "cyrillic";
    match first {
        "" | "c" | "posix" | "und" => String::new(),
        "zh" if has("hans") => "zh-Hans".to_owned(),
        "zh" if has("hant") || has("cht") || has("tw") || has("hk") || has("mo") => {
            "zh-Hant".to_owned()
        }
        "zh" => "zh-Hans".to_owned(),
        "sr" if (has("latn") || modifier_latin) && !(has("cyrl") || modifier_cyrillic) => {
            "sr-Latn".to_owned()
        }
        "sr" => "sr".to_owned(),
        "pt" if has("br") || parts.len() == 1 => "pt-BR".to_owned(),
        "pt" => "pt-PT".to_owned(),
        "no" | "nn" | "nb" => "nb".to_owned(),
        "tl" | "fil" => "fil".to_owned(),
        "iw" => "he".to_owned(),
        "in" => "id".to_owned(),
        "mo" => "ro".to_owned(),
        "sh" => "sr-Latn".to_owned(),
        "be" | "ky" | "tg" => "ru".to_owned(),
        other => other.to_owned(),
    }
}

/// Resolves `locale` against `supported` catalog tags (case-insensitively),
/// returning the matching tag from `supported` or `None` when none fits.
pub fn resolve_tag<'a>(locale: &str, supported: &[&'a str]) -> Option<&'a str> {
    let trimmed = locale.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(&exact) = supported.iter().find(|t| t.eq_ignore_ascii_case(trimmed)) {
        return Some(exact);
    }
    let normalized = normalize_tag(trimmed);
    if normalized.is_empty() {
        return None;
    }
    supported
        .iter()
        .copied()
        .find(|t| t.eq_ignore_ascii_case(&normalized))
}

/// Resolves an ordered list of preferred BCP-47 or POSIX locales against
/// `supported` catalog tags, returning the first matching supported tag.
pub fn resolve_first<'a, I, S>(locales: I, supported: &[&'a str]) -> Option<&'a str>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    locales
        .into_iter()
        .find_map(|locale| resolve_tag(locale.as_ref(), supported))
}

/// The CLDR cardinal plural category of a whole number `n` in language `tag`.
///
/// `plurals.txt` holds `Intl.PluralRules`' answers for every supported catalog
/// language and a unit test checks agreement across all of them.
pub fn plural(tag: &str, n: u64) -> &'static str {
    let (n10, n100) = (n % 10, n % 100);
    let million = n != 0 && n.is_multiple_of(1_000_000);
    match tag {
        "ja" | "ko" | "zh-Hans" | "zh-Hant" | "th" | "lo" | "km" | "my" | "vi" | "id" | "ms" => {
            "other"
        }
        "ru" | "uk" => {
            if n10 == 1 && n100 != 11 {
                "one"
            } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
                "few"
            } else {
                "many"
            }
        }
        "pl" => {
            if n == 1 {
                "one"
            } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
                "few"
            } else {
                "many"
            }
        }
        "cs" | "sk" => match n {
            1 => "one",
            2..=4 => "few",
            _ => "other",
        },
        "lt" => {
            if (11..=19).contains(&n100) {
                "other"
            } else if n10 == 1 {
                "one"
            } else if n10 >= 2 {
                "few"
            } else {
                "other"
            }
        }
        "lv" => {
            if n10 == 0 || (11..=19).contains(&n100) {
                "zero"
            } else if n10 == 1 {
                "one"
            } else {
                "other"
            }
        }
        "ro" => {
            if n == 1 {
                "one"
            } else if n == 0 || (1..=19).contains(&n100) {
                "few"
            } else {
                "other"
            }
        }
        "hr" | "bs" | "sr" | "sr-Latn" => {
            if n10 == 1 && n100 != 11 {
                "one"
            } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
                "few"
            } else {
                "other"
            }
        }
        "sl" => match n100 {
            1 => "one",
            2 => "two",
            3 | 4 => "few",
            _ => "other",
        },
        "ar" => match (n, n100) {
            (0, _) => "zero",
            (1, _) => "one",
            (2, _) => "two",
            (_, 3..=10) => "few",
            (_, 11..=99) => "many",
            _ => "other",
        },
        "he" => match n {
            1 => "one",
            2 => "two",
            _ => "other",
        },
        "fr" => match n {
            0 | 1 => "one",
            _ if million => "many",
            _ => "other",
        },
        "pt-BR" => match n {
            0 | 1 => "one",
            _ if million => "many",
            _ => "other",
        },
        "es" | "it" | "pt-PT" => match n {
            1 => "one",
            _ if million => "many",
            _ => "other",
        },
        "is" | "mk" => {
            if n10 == 1 && n100 != 11 {
                "one"
            } else {
                "other"
            }
        }
        "fil" => {
            if matches!(n, 1..=3) || !matches!(n10, 4 | 6 | 9) {
                "one"
            } else {
                "other"
            }
        }
        "hi" | "bn" | "gu" | "fa" | "si" | "mg" => {
            if n <= 1 {
                "one"
            } else {
                "other"
            }
        }
        _ => {
            if n == 1 {
                "one"
            } else {
                "other"
            }
        }
    }
}

/// For a `build.rs`: the Rust code of `CATALOGS: &[(&str, &str)]`, every
/// `<tag>.json` of `dir` built in by `include_str!`, sorted by tag, and the
/// `cargo:rerun-if-changed` lines it needs printed.
///
/// # Panics
///
/// When `dir` cannot be read: a build without its catalogs is a broken build.
pub fn catalogs_rs(dir: &std::path::Path) -> String {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut found: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter_map(|p| {
            let tag = p.file_name()?.to_str()?.strip_suffix(".json")?.to_owned();
            let plain = !tag.is_empty()
                && tag.len() <= 16
                && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            plain.then_some((tag, p))
        })
        .collect();
    found.sort();
    let mut code = String::from("pub static CATALOGS: &[(&str, &str)] = &[\n");
    for (tag, path) in found {
        println!("cargo:rerun-if-changed={}", path.display());
        code.push_str(&format!(
            "    ({tag:?}, include_str!({:?})),\n",
            path.display().to_string()
        ));
    }
    code.push_str("];\n");
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hand-written plural rules agree with `Intl.PluralRules` (`plurals.txt`).
    #[test]
    fn plural_forms_match_cldr_snapshot() {
        let numbers: Vec<u64> = (0..=200)
            .chain([
                1000, 1001, 1002, 1011, 1021, 100_000, 1_000_000, 2_000_000, 10_000_000,
            ])
            .collect();
        for line in include_str!("plurals.txt").lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let Some((tag, letters)) = line.split_once(' ') else {
                panic!("malformed line in plurals.txt: {line}");
            };
            assert_eq!(letters.len(), numbers.len(), "{tag}");
            for (n, letter) in numbers.iter().zip(letters.chars()) {
                let want = match letter {
                    'z' => "zero",
                    'o' => "one",
                    't' => "two",
                    'f' => "few",
                    'm' => "many",
                    _ => "other",
                };
                assert_eq!(plural(tag, *n), want, "{tag} {n}");
            }
        }
    }

    #[test]
    fn fills_placeholders_and_plurals() {
        let tpl = "{name}: {n, plural, =0 {no players} one {# player} other {# players}}";
        assert_eq!(
            fill(
                "en",
                tpl,
                &[("name", Arg::Text("Base")), ("n", Arg::Number(0))]
            )
            .as_deref(),
            Some("Base: no players")
        );
        assert_eq!(
            fill(
                "en",
                tpl,
                &[("name", Arg::Text("Base")), ("n", Arg::Number(1))]
            )
            .as_deref(),
            Some("Base: 1 player")
        );
        assert_eq!(
            fill(
                "en",
                tpl,
                &[("name", Arg::Text("Base")), ("n", Arg::Number(5))]
            )
            .as_deref(),
            Some("Base: 5 players")
        );

        let ru_tpl = "{n, plural, one {# one} few {# few} many {# many} other {# other}}";
        assert_eq!(
            fill("ru", ru_tpl, &[("n", Arg::Number(1))]).as_deref(),
            Some("1 one")
        );
        assert_eq!(
            fill("ru", ru_tpl, &[("n", Arg::Number(3))]).as_deref(),
            Some("3 few")
        );
        assert_eq!(
            fill("ru", ru_tpl, &[("n", Arg::Number(11))]).as_deref(),
            Some("11 many")
        );
        assert_eq!(
            fill("ru", ru_tpl, &[("n", Arg::Number(21))]).as_deref(),
            Some("21 one")
        );
    }

    #[test]
    fn fills_select_branches_and_rejects_malformed_templates() {
        let tpl = "{kind, select, world {World {name}} other {Item {name}}}";
        assert_eq!(
            fill(
                "en",
                tpl,
                &[("kind", Arg::Text("world")), ("name", Arg::Text("Home"))]
            )
            .as_deref(),
            Some("World Home")
        );
        assert_eq!(
            fill(
                "en",
                tpl,
                &[("kind", Arg::Text("pack")), ("name", Arg::Text("Sky"))]
            )
            .as_deref(),
            Some("Item Sky")
        );
        assert_eq!(
            fill(
                "en",
                "Give {suggested, number, ::group-off} MiB",
                &[("suggested", Arg::Number(4096))]
            )
            .as_deref(),
            Some("Give 4096 MiB")
        );
        // A number given to a select takes `other`, and its digits stay for the branch.
        let nested = "{s, select, none {No more} other {Give {s, number, ::group-off} MiB}}";
        assert_eq!(
            fill("en", nested, &[("s", Arg::Number(1024))]).as_deref(),
            Some("Give 1024 MiB")
        );
        assert_eq!(
            fill("en", nested, &[("s", Arg::Text("none"))]).as_deref(),
            Some("No more")
        );
        assert_eq!(fill("en", "unclosed {x", &[("x", Arg::Text("a"))]), None);
        assert_eq!(fill("en", "stray }", &[]), None);
        assert_eq!(fill("en", "missing {y}", &[("x", Arg::Text("a"))]), None);
        assert_eq!(
            fill(
                "en",
                "{n, plural, one {a} other {b}}",
                &[("n", Arg::Text("1"))]
            ),
            None
        );
    }

    #[test]
    fn resolves_bcp47_tags() {
        let supported = [
            "en", "ru", "ar", "de", "he", "id", "ro", "nb", "fil", "pt-BR", "pt-PT", "sr",
            "sr-Latn", "zh-Hans", "zh-Hant",
        ];
        assert_eq!(resolve_tag("en", &supported), Some("en"));
        assert_eq!(resolve_tag("ru-RU", &supported), Some("ru"));
        assert_eq!(resolve_tag("be-BY", &supported), Some("ru"));
        assert_eq!(resolve_tag("ar-SA", &supported), Some("ar"));
        assert_eq!(resolve_tag("ar-EG-u-nu-latn", &supported), Some("ar"));
        assert_eq!(resolve_tag("pt-BR", &supported), Some("pt-BR"));
        assert_eq!(resolve_tag("pt", &supported), Some("pt-BR"));
        assert_eq!(resolve_tag("pt-u-ca-gregory", &supported), Some("pt-BR"));
        assert_eq!(resolve_tag("pt-PT", &supported), Some("pt-PT"));
        assert_eq!(resolve_tag("zh-TW", &supported), Some("zh-Hant"));
        assert_eq!(resolve_tag("zh-HK", &supported), Some("zh-Hant"));
        assert_eq!(resolve_tag("zh-CHT", &supported), Some("zh-Hant"));
        assert_eq!(resolve_tag("zh-CN", &supported), Some("zh-Hans"));
        assert_eq!(resolve_tag("zh-Hans-TW", &supported), Some("zh-Hans"));
        assert_eq!(resolve_tag("zh-Hans-HK", &supported), Some("zh-Hans"));
        assert_eq!(resolve_tag("zh-Hant-CN", &supported), Some("zh-Hant"));
        assert_eq!(
            resolve_tag("zh-CN-u-rg-hkzzzz", &supported),
            Some("zh-Hans")
        );
        assert_eq!(resolve_tag("sr-Latn-RS", &supported), Some("sr-Latn"));
        assert_eq!(
            resolve_tag("sr_RS.UTF-8@latin", &supported),
            Some("sr-Latn")
        );
        assert_eq!(resolve_tag("sr_RS@latin", &supported), Some("sr-Latn"));
        assert_eq!(resolve_tag("sr_RS.UTF-8", &supported), Some("sr"));
        assert_eq!(resolve_tag("sr-Cyrl-RS", &supported), Some("sr"));
        assert_eq!(resolve_tag("sh-RS", &supported), Some("sr-Latn"));
        assert_eq!(resolve_tag("iw-IL", &supported), Some("he"));
        assert_eq!(resolve_tag("in-ID", &supported), Some("id"));
        assert_eq!(resolve_tag("mo-MD", &supported), Some("ro"));
        assert_eq!(resolve_tag("nn-NO", &supported), Some("nb"));
        assert_eq!(resolve_tag("tl-PH", &supported), Some("fil"));
        assert_eq!(resolve_tag("de-AT", &supported), Some("de"));
        assert_eq!(resolve_tag("C", &supported), None);
        assert_eq!(resolve_tag("C.UTF-8", &supported), None);
        assert_eq!(resolve_tag("POSIX", &supported), None);
        assert_eq!(resolve_tag("und", &supported), None);
        assert_eq!(resolve_tag("xx-YY", &supported), None);
        assert_eq!(resolve_tag("", &supported), None);

        assert_eq!(
            resolve_first(["tt-RU", "ru-RU", "en-US"], &supported),
            Some("ru")
        );
        assert_eq!(
            resolve_first(["C.UTF-8", "sr_RS.UTF-8@latin", "en-US"], &supported),
            Some("sr-Latn")
        );
        assert_eq!(resolve_first(["en-US", "ru-RU"], &supported), Some("en"));
        assert_eq!(resolve_first(["xx-YY", "POSIX", ""], &supported), None);
    }
}
