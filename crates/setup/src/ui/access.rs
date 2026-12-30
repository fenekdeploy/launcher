//! What Narrator and other screen readers see of the window: the screen's
//! texts, buttons, links, boxes and progress in reading order, as data, so it is
//! tested on every system. `crate::win::uia` hands it to Windows' UI Automation.

use super::{Action, Item, Kind, Rect, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Button,
    Link,
    CheckBox,
    RadioButton,
    Text,
    ProgressBar,
    /// The language list's search field.
    Edit,
}

/// One thing a screen reader reads or presses.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub role: Role,
    pub name: String,
    pub rect: Rect,
    /// Its place among the window's focus targets, when it can be pressed.
    pub target: Option<usize>,
    pub action: Option<Action>,
    /// A box's or a choice's state.
    pub on: Option<bool>,
    /// A progress bar's share, 0 to 1; `None` while it is not known.
    pub value: Option<f32>,
    /// The screen's title: the text a reader announces when the screen changes.
    pub heading: bool,
}

/// Titles are set at least this large.
const HEADING_SIZE: f32 = 20.0;
/// A number drawn from this size on is a figure, not a heading.
const NUMBER_SIZE: f32 = 48.0;

/// Marks that only steer the direction of text: a reader needs none of them.
fn readable(text: &str) -> String {
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if c == '\u{2011}' { '-' } else { c })
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn spans_text(spans: &[Span]) -> String {
    readable(&spans.iter().map(|s| s.text.as_str()).collect::<String>())
}

/// What `action` is to a reader; `link` when it is words inside a text.
fn role_of(action: Action, link: bool) -> Role {
    match action {
        _ if link => Role::Link,
        Action::ToggleStats
        | Action::ToggleDesktop
        | Action::TogglePortable
        | Action::ToggleAutostart
        | Action::ToggleEverything
        | Action::ToggleLogs => Role::CheckBox,
        Action::Reason(_) | Action::PickLanguage(_) => Role::RadioButton,
        Action::LanguageSearch | Action::Note | Action::Words => Role::Edit,
        _ => Role::Button,
    }
}

fn center_in(item: &Rect, area: &Rect) -> bool {
    area.contains(item.x + item.w / 2.0, item.y + item.h / 2.0)
}

/// What a reader needs besides the picture.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// Names the language button.
    pub language: &'a str,
    /// The answer picked among the uninstaller's radio buttons.
    pub chosen: Option<u8>,
    /// The window's language, picked in the language list (`Lang::index`).
    pub lang: u8,
    /// The open language list's panel: only it and its button are read then.
    pub list: Option<Rect>,
    /// The search field's name and what was typed into it.
    pub search: (&'a str, &'a str),
    /// The uninstaller's answer field: its name (the question) and what was typed.
    pub note: (&'a str, &'a str),
    /// What the "?" beside the logs tells: a mark is no name.
    pub logs_help: &'a str,
}

/// The screen as a reader goes through it. `targets` are the window's focus targets
/// in focus order (a link's rectangle is the one its words take).
pub fn nodes(items: &[Item], targets: &[(Rect, Action)], cx: Context<'_>) -> Vec<Node> {
    let Context {
        language,
        chosen,
        lang,
        list,
        search,
        note,
        logs_help,
    } = cx;
    // A scrolled-away language, and the screen under the open list, are not read.
    let items: Vec<Item> = items
        .iter()
        .filter(|it| {
            let Some(seen) = it.visible() else {
                return false;
            };
            list.is_none_or(|panel| it.action == Some(Action::Language) || center_in(&seen, &panel))
        })
        .cloned()
        .collect();
    let items = items.as_slice();
    // A target is a link when no drawn box carries its action.
    let link = |a: Action| !items.iter().any(|it| it.action == Some(a));
    let boxes: Vec<&(Rect, Action)> = targets.iter().filter(|(_, a)| !link(*a)).collect();
    let target_node = |i: usize| -> Node {
        let (rect, action) = targets[i];
        let role = role_of(action, link(action));
        let inside = || {
            items
                .iter()
                .filter(|it| it.action.is_none() && center_in(&it.rect, &rect))
        };
        let name = if role == Role::Link {
            items
                .iter()
                .filter_map(|it| match &it.kind {
                    Kind::Text { spans, .. } => spans.iter().find(|s| s.link == Some(action)),
                    _ => None,
                })
                .map(|s| readable(&s.text))
                .next()
                .unwrap_or_default()
        } else {
            let words: Vec<String> = inside()
                .filter_map(|it| match &it.kind {
                    Kind::Text { spans, .. } => Some(spans_text(spans)),
                    _ => None,
                })
                .filter(|t| !t.is_empty())
                .collect();
            let words = words.join(" ");
            match action {
                Action::Language => format!("{language}: {words}"),
                Action::LanguageSearch if search.1.is_empty() => search.0.to_owned(),
                Action::LanguageSearch => format!("{}: {}", search.0, readable(search.1)),
                Action::Note | Action::Words if note.1.is_empty() => note.0.to_owned(),
                Action::Note | Action::Words => format!("{}: {}", note.0, readable(note.1)),
                Action::LogsHelp => logs_help.to_owned(),
                _ => words,
            }
        };
        let on = match role {
            Role::CheckBox => inside().find_map(|it| match it.kind {
                Kind::Toggle { on } | Kind::Checkbox { on } => Some(on),
                _ => None,
            }),
            Role::RadioButton => match action {
                Action::Reason(n) => Some(chosen == Some(n)),
                Action::PickLanguage(n) => Some(lang == n),
                _ => None,
            },
            _ => None,
        };
        Node {
            role,
            name,
            rect,
            target: Some(i),
            action: Some(action),
            on,
            value: None,
            heading: false,
        }
    };
    let mut out = Vec::new();
    let mut done = vec![false; targets.len()];
    for item in items {
        if let Some(action) = item.action {
            if let Some(i) = (0..targets.len()).find(|&i| !done[i] && targets[i].1 == action) {
                done[i] = true;
                out.push(target_node(i));
            }
            continue;
        }
        match &item.kind {
            Kind::Text { spans, font, .. } => {
                // A button's or a box's own words are its name.
                if boxes.iter().any(|(r, _)| center_in(&item.rect, r)) {
                    continue;
                }
                let text = spans_text(spans);
                if !text.is_empty() {
                    out.push(Node {
                        role: Role::Text,
                        name: text,
                        rect: item.rect,
                        target: None,
                        action: None,
                        on: None,
                        value: None,
                        heading: (HEADING_SIZE..NUMBER_SIZE).contains(&font.size),
                    });
                }
                for span in spans {
                    let Some(link) = span.link else { continue };
                    if let Some(i) = (0..targets.len()).find(|&i| !done[i] && targets[i].1 == link)
                    {
                        done[i] = true;
                        out.push(target_node(i));
                    }
                }
            }
            Kind::Progress { value, .. } => out.push(Node {
                role: Role::ProgressBar,
                name: String::new(),
                rect: item.rect,
                target: None,
                action: None,
                on: None,
                value: *value,
                heading: false,
            }),
            _ => {}
        }
    }
    // Anything pressable not met on the way still gets read, at the end.
    for (i, read) in done.iter().enumerate() {
        if !read {
            out.push(target_node(i));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::layout::{Model, build, language_panel};

    fn cx(m: &Model) -> Context<'static> {
        Context {
            language: "Язык",
            chosen: None,
            lang: m.lang.index(),
            list: language_panel(m),
            search: ("Найти язык", ""),
            note: ("Почему удаляете?", ""),
            logs_help: "Что отправим",
        }
    }
    use crate::ui::layout::tests::{Rough, all_samples};

    /// Targets as the renderer gives them: each pressable item, then the links of a
    /// text in the order of their words (here in the text's own rectangle).
    fn targets(items: &[Item]) -> Vec<(Rect, Action)> {
        let mut out = Vec::new();
        for item in items {
            let Some(seen) = item.visible() else {
                continue;
            };
            if let Some(a) = item.action {
                out.push((seen, a));
            }
            if let Kind::Text { spans, .. } = &item.kind {
                for s in spans {
                    if let Some(a) = s.link {
                        out.push((item.rect, a));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn every_target_is_read_once_with_a_name() {
        for (name, m) in all_samples() {
            let items = build(&m, &Rough);
            let t = targets(&items);
            let nodes = nodes(&items, &t, cx(&m));
            let mut seen: Vec<usize> = nodes.iter().filter_map(|n| n.target).collect();
            seen.sort_unstable();
            assert_eq!(seen, (0..t.len()).collect::<Vec<_>>(), "{name}");
            for n in &nodes {
                assert!(
                    !n.name.trim().is_empty() || n.role == Role::ProgressBar,
                    "{name}: {n:?}"
                );
                assert!(
                    !n.name
                        .chars()
                        .any(|c| matches!(c, '\u{200e}' | '\u{202a}'..='\u{202e}')),
                    "{name}: {n:?}"
                );
                assert!(!n.heading || n.role == Role::Text, "{name}: {n:?}");
                if n.role == Role::CheckBox {
                    assert!(n.on.is_some(), "{name}: {n:?}");
                }
            }
        }
    }

    #[test]
    fn every_screen_has_one_title() {
        for (name, m) in all_samples() {
            let items = build(&m, &Rough);
            let t = targets(&items);
            let titles = nodes(&items, &t, cx(&m))
                .into_iter()
                .filter(|n| n.heading)
                .count();
            // The open language list has none; the screen under it is not read.
            let wanted = usize::from(m.picker.is_none());
            assert_eq!(titles, wanted, "{name}");
        }
    }

    #[test]
    fn the_settings_read_as_a_screen_reader_expects() {
        let all = all_samples();
        let m = &all
            .iter()
            .find(|(n, _)| n == "settings-ru-light")
            .expect("sample")
            .1;
        let items = build(m, &Rough);
        let t = targets(&items);
        let nodes = nodes(&items, &t, cx(m));
        let find = |a: Action| nodes.iter().find(|n| n.action == Some(a)).expect("node");
        assert_eq!(find(Action::Language).name, "Язык: Русский");
        assert_eq!(find(Action::Language).role, Role::Button);
        assert_eq!(find(Action::ToggleStats).role, Role::CheckBox);
        assert_eq!(find(Action::ToggleStats).on, Some(true));
        assert_eq!(find(Action::Install).name, "Установить");
        assert_eq!(find(Action::StatsInfo).role, Role::Link);
        assert_eq!(find(Action::StatsInfo).name, "Что отправляется");
        // The title comes first among the texts, and paths read without marks.
        let texts: Vec<&str> = nodes
            .iter()
            .filter(|n| n.role == Role::Text)
            .map(|n| n.name.as_str())
            .collect();
        let titles: Vec<&str> = nodes
            .iter()
            .filter(|n| n.heading)
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(titles, ["Настройки установки"]);
        let at = |t: &str| texts.iter().position(|x| *x == t).expect(t);
        assert!(at("Настройки установки") < at(r"C:\Users\Alex\AppData\Local\FenekData"));
    }

    #[test]
    fn the_language_list_reads_as_a_list_of_choices() {
        let all = all_samples();
        let m = &all
            .iter()
            .find(|(n, _)| n == "lang-open-ru-light")
            .expect("sample")
            .1;
        let items = build(m, &Rough);
        let t = targets(&items);
        let nodes = nodes(&items, &t, cx(m));
        let search = nodes
            .iter()
            .find(|n| n.action == Some(Action::LanguageSearch))
            .expect("search");
        assert_eq!(
            (search.role, search.name.as_str()),
            (Role::Edit, "Найти язык")
        );
        let ru = nodes
            .iter()
            .find(|n| n.action == Some(Action::PickLanguage(m.lang.index())))
            .expect("Russian is in sight");
        assert_eq!(ru.role, Role::RadioButton);
        assert_eq!(ru.on, Some(true));
        assert_eq!(ru.name, "Русский русский");
        let others = nodes
            .iter()
            .filter(|n| n.role == Role::RadioButton && n.on == Some(false))
            .count();
        assert!(others > 10, "{others}");
        // Nothing of the screen under the list, but its button to close it.
        assert!(
            nodes
                .iter()
                .all(|n| n.action.is_none_or(Action::in_language_list))
        );
        assert!(nodes.iter().any(|n| n.action == Some(Action::Language)));
        assert!(!nodes.iter().any(|n| n.name.contains("Установим")));
    }
}
