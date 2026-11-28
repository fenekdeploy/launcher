//! The language list under the window's language button, as on the site's language
//! window (`site/src/layout.tsx`, `LangWindow`): a search field, every language by its
//! own name over its name in the window's language, three to a row. This module holds
//! its state, its order, its search and where its parts go (left to right; the layout
//! mirrors them right to left). `layout` draws it, `crate::win::window` feeds it keys.

use super::Rect;
use super::text::{Lang, langs};
use std::sync::LazyLock;

/// The longest search, in letters: a language's name is far shorter.
pub const MAX_QUERY: usize = 40;

/// The panel's top, under the language button, and its sides.
pub const PANEL_X: f32 = 24.0;
pub const PANEL_Y: f32 = 54.0;
pub const PANEL_W: f32 = 592.0;
/// The search field.
pub const SEARCH: Rect = Rect::new(36.0, 66.0, 568.0, 40.0);
/// The list's place: three columns, a row of a name over a smaller name each.
pub const GRID_X: f32 = 36.0;
pub const GRID_Y: f32 = 116.0;
pub const GRID_W: f32 = 554.0;
/// The list's height when every language is shown: a little short of eight rows, so
/// that a row cut at the bottom says there is more.
pub const GRID_MAX: f32 = 412.0;
pub const ROW: f32 = 52.0;
pub const CELL_H: f32 = 50.0;
pub const COLUMNS: usize = 3;
pub const GAP: f32 = 4.0;
/// The list's height when nothing is found: one line saying so.
const NONE_H: f32 = 40.0;
/// Under the list: a rule, then the count and "Help translate".
const FOOT: f32 = 52.0;
/// The scroll bar's thumb, at the list's end side.
const THUMB_X: f32 = 598.0;
const THUMB_W: f32 = 4.0;
const THUMB_MIN: f32 = 32.0;

/// The open list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Picker {
    /// What was typed into the search field.
    pub query: String,
    /// How far the list is scrolled, in pixels.
    pub scroll: f32,
    /// The language the arrows and Enter are on, by its place among those shown.
    pub active: Option<usize>,
    /// The caret is drawn now (it blinks).
    pub caret: bool,
}

impl Picker {
    /// Opened in `ui`: scrolled so that `ui` itself is in sight, a few rows down.
    pub fn open(ui: Lang) -> Self {
        let all = order();
        let at = all.iter().position(|&l| l == ui).unwrap_or(0);
        let scroll = clamp_scroll(row_of(at) as f32 * ROW - 3.0 * ROW, all.len());
        Self {
            query: String::new(),
            scroll,
            active: None,
            caret: true,
        }
    }

    /// The languages shown now, in the list's order.
    pub fn shown(&self, ui: Lang) -> Vec<Lang> {
        shown(ui, &self.query)
    }

    /// A letter typed into the search field; returns whether the search changed.
    pub fn type_char(&mut self, ui: Lang, c: char) -> bool {
        if c.is_control() || self.query.chars().count() >= MAX_QUERY {
            return false;
        }
        // No leading spaces: they would hide every language.
        if c.is_whitespace() && self.query.trim().is_empty() {
            return false;
        }
        self.query.push(c);
        self.searched(ui);
        true
    }

    /// Backspace: the last letter goes; returns whether there was one.
    pub fn erase(&mut self, ui: Lang) -> bool {
        if self.query.pop().is_none() {
            return false;
        }
        self.searched(ui);
        true
    }

    /// The search emptied: every language again, from the top.
    pub fn clear(&mut self) {
        self.query.clear();
        self.scroll = 0.0;
        self.active = None;
    }

    fn searched(&mut self, ui: Lang) {
        self.scroll = 0.0;
        let found = self.shown(ui).len();
        // A search picks its first language for Enter; an empty one picks none.
        self.active = (!self.query.trim().is_empty() && found > 0).then_some(0);
        self.caret = true;
    }

    /// The wheel or a drag moved the list by `dy` pixels.
    pub fn scroll_by(&mut self, ui: Lang, dy: f32) {
        let n = self.shown(ui).len();
        self.scroll = clamp_scroll(self.scroll + dy, n);
    }

    /// The arrows: the highlight moves `by` places and the list follows it. With none
    /// highlighted it starts at the language in use, or the first one shown.
    pub fn step(&mut self, ui: Lang, by: isize) -> Option<Lang> {
        let shown = self.shown(ui);
        if shown.is_empty() {
            return None;
        }
        let last = shown.len() - 1;
        let at = match self.active {
            Some(i) => i.min(last).saturating_add_signed(by).min(last),
            None => shown.iter().position(|&l| l == ui).unwrap_or(0),
        };
        self.active = Some(at);
        self.reveal(at, shown.len());
        shown.get(at).copied()
    }

    /// Home and End: to the first (`false`) or the last (`true`) language shown.
    pub fn jump(&mut self, ui: Lang, last: bool) -> Option<Lang> {
        let shown = self.shown(ui);
        let at = if last { shown.len().checked_sub(1)? } else { 0 };
        if shown.is_empty() {
            return None;
        }
        self.active = Some(at);
        self.reveal(at, shown.len());
        shown.get(at).copied()
    }

    /// The highlighted language, if one is.
    pub fn active_lang(&self, ui: Lang) -> Option<Lang> {
        self.active.and_then(|i| self.shown(ui).get(i).copied())
    }

    /// Scrolls so that the row of the `index`th language shown is whole in sight.
    fn reveal(&mut self, index: usize, n: usize) {
        let top = row_of(index) as f32 * ROW;
        let h = grid_h(n);
        if top < self.scroll {
            self.scroll = top;
        } else if top + CELL_H > self.scroll + h {
            self.scroll = top + CELL_H - h;
        }
        self.scroll = clamp_scroll(self.scroll, n);
    }

    /// The thumb was dragged to `thumb_top` (the window's pixels): the list follows.
    pub fn drag_to(&mut self, ui: Lang, thumb_top: f32) {
        let n = self.shown(ui).len();
        let Some(thumb) = thumb(n, 0.0) else { return };
        let travel = grid_h(n) - thumb.h;
        if travel > 0.0 {
            let share = ((thumb_top - GRID_Y) / travel).clamp(0.0, 1.0);
            self.scroll = clamp_scroll(share * max_scroll(n), n);
        }
    }
}

fn row_of(index: usize) -> usize {
    index / COLUMNS
}

fn rows(n: usize) -> usize {
    n.div_ceil(COLUMNS)
}

/// The list's height for `n` languages.
pub fn grid_h(n: usize) -> f32 {
    if n == 0 {
        NONE_H
    } else {
        (rows(n) as f32 * ROW - (ROW - CELL_H)).min(GRID_MAX)
    }
}

/// The list's place for `n` languages.
pub fn grid(n: usize) -> Rect {
    Rect::new(GRID_X, GRID_Y, GRID_W, grid_h(n))
}

/// The panel for `n` languages: it shrinks to what a search found.
pub fn panel(n: usize) -> Rect {
    Rect::new(
        PANEL_X,
        PANEL_Y,
        PANEL_W,
        GRID_Y - PANEL_Y + grid_h(n) + FOOT,
    )
}

/// Where the rule under the list goes.
pub fn foot_y(n: usize) -> f32 {
    GRID_Y + grid_h(n) + 8.0
}

/// How far the list can scroll.
pub fn max_scroll(n: usize) -> f32 {
    let all = rows(n) as f32 * ROW - (ROW - CELL_H);
    (all - grid_h(n)).max(0.0)
}

fn clamp_scroll(scroll: f32, n: usize) -> f32 {
    if scroll.is_finite() {
        scroll.clamp(0.0, max_scroll(n))
    } else {
        0.0
    }
}

/// The `index`th language's cell at `scroll`.
pub fn cell(index: usize, scroll: f32) -> Rect {
    let w = (GRID_W - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    let col = (index % COLUMNS) as f32;
    Rect::new(
        GRID_X + col * (w + GAP),
        GRID_Y + row_of(index) as f32 * ROW - scroll,
        w,
        CELL_H,
    )
}

/// The scroll bar's thumb, when the list is longer than its place.
pub fn thumb(n: usize, scroll: f32) -> Option<Rect> {
    let max = max_scroll(n);
    if max <= 0.0 {
        return None;
    }
    let h = grid_h(n);
    let all = h + max;
    let th = (h * h / all).max(THUMB_MIN).min(h);
    let y = GRID_Y + (scroll / max).clamp(0.0, 1.0) * (h - th);
    Some(Rect::new(THUMB_X, y, THUMB_W, th))
}

/// Every language in the list's order: by its own name, as the site's
/// `localeCompare(…, 'en')` sorts them: Latin first, its accented letters beside the
/// plain ones, then the other scripts in Unicode's usual order.
pub fn order() -> &'static [Lang] {
    static ORDER: LazyLock<Vec<Lang>> = LazyLock::new(|| {
        let mut all = langs().to_vec();
        all.sort_by_cached_key(|l| sort_key(l.name()));
        all
    });
    &ORDER
}

/// The languages whose own name, name in `ui`, source name or tag holds `query`,
/// with case and accents not counting ("espanol" finds Español).
pub fn shown(ui: Lang, query: &str) -> Vec<Lang> {
    let q = fold(query.trim());
    if q.is_empty() {
        return order().to_vec();
    }
    order()
        .iter()
        .copied()
        .filter(|&l| {
            [l.name(), l.name_in(ui), l.name_in(Lang::En), l.tag()]
                .iter()
                .any(|name| fold(name).contains(&q))
        })
        .collect()
}

fn sort_key(name: &str) -> (u8, String) {
    let first = name.chars().find(|c| c.is_alphanumeric()).unwrap_or(' ');
    (script(first), fold(name))
}

/// The script's place in the Unicode collation's default order.
fn script(c: char) -> u8 {
    // Unicode blocks, in the collation's order.
    let ranges: &[(u32, u32)] = &[
        (0x0041, 0x024f),
        (0x0370, 0x03ff),
        (0x0400, 0x052f),
        (0x10a0, 0x10ff),
        (0x0530, 0x058f),
        (0x0590, 0x05ff),
        (0x0600, 0x077f),
        (0x0900, 0x097f),
        (0x0980, 0x09ff),
        (0x0a00, 0x0a7f),
        (0x0a80, 0x0aff),
        (0x0b00, 0x0b7f),
        (0x0b80, 0x0bff),
        (0x0c00, 0x0c7f),
        (0x0c80, 0x0cff),
        (0x0d00, 0x0d7f),
        (0x0d80, 0x0dff),
        (0x0e00, 0x0e7f),
        (0x0e80, 0x0eff),
        (0x0f00, 0x0fff),
        (0x1000, 0x109f),
        (0x1780, 0x17ff),
        (0x1800, 0x18af),
        (0xac00, 0xd7af),
        (0x3040, 0x30ff),
        (0x4e00, 0x9fff),
    ];
    let c = u32::from(c);
    ranges
        .iter()
        .position(|&(a, b)| (a..=b).contains(&c))
        .map_or(u8::MAX, |i| i as u8)
}

/// Latin-1's letters 0xC0–0xFF without their marks.
const LATIN1: &str = "aaaaaaaceeeeiiiidnooooo×ouuuuytsaaaaaaaceeeeiiiidnooooo÷ouuuuyty";
/// Latin Extended-A's letters 0x100–0x17F without their marks.
const LATIN_A: &str = concat!(
    "aaaaaa",
    "cccccccc",
    "dddd",
    "eeeeeeeeee",
    "gggggggg",
    "hhhh",
    "iiiiiiiiii",
    "ii",
    "jj",
    "kkk",
    "llllllllll",
    "nnnnnnnnn",
    "oooooo",
    "oo",
    "rrrrrr",
    "ssssssss",
    "tttttt",
    "uuuuuuuuuuuu",
    "ww",
    "yyy",
    "zzzzzz",
    "s"
);

/// A letter without its marks, as a search or a sort sees it.
fn base(c: char) -> char {
    let n = u32::from(c);
    let at = |table: &str, from: u32| table.chars().nth((n - from) as usize).unwrap_or(c);
    match n {
        0xc0..=0xff => at(LATIN1, 0xc0),
        0x100..=0x17f => at(LATIN_A, 0x100),
        0x218 | 0x219 => 's',
        0x21a | 0x21b => 't',
        // Latin letters with two marks.
        0x1ea0..=0x1eb7 => 'a',
        0x1eb8..=0x1ec7 => 'e',
        0x1ec8..=0x1ecb => 'i',
        0x1ecc..=0x1ee3 => 'o',
        0x1ee4..=0x1ef1 => 'u',
        0x1ef2..=0x1ef9 => 'y',
        // Letters of the next alphabet sorted beside the plain ones (yo by ye, dje by de, ghe with
        // upturn by ghe, and so on), written as escapes to keep the code in ASCII.
        _ => match c {
            '\u{451}' => '\u{435}',
            '\u{452}' => '\u{434}',
            '\u{453}' | '\u{491}' | '\u{493}' => '\u{433}',
            '\u{454}' => '\u{435}',
            '\u{455}' => '\u{437}',
            '\u{456}' | '\u{457}' => '\u{438}',
            '\u{458}' => '\u{439}',
            '\u{459}' => '\u{43b}',
            '\u{45a}' | '\u{4a3}' => '\u{43d}',
            '\u{45b}' => '\u{442}',
            '\u{45c}' | '\u{49b}' => '\u{43a}',
            '\u{45e}' | '\u{4af}' | '\u{4b1}' => '\u{443}',
            '\u{45f}' => '\u{446}',
            '\u{4bb}' => '\u{445}',
            '\u{4d9}' => '\u{430}',
            '\u{4e9}' => '\u{43e}',
            // Extra letters beside the ones they are drawn from.
            'پ' => 'ب',
            'ټ' => 'ت',
            'چ' => 'ج',
            'ډ' => 'د',
            'ړ' => 'ر',
            'ژ' => 'ز',
            'ښ' => 'س',
            'ک' | 'ګ' | 'گ' => 'ك',
            'ڼ' => 'ن',
            'ی' => 'ي',
            _ => c,
        },
    }
}

/// Lower case, without marks, spaces kept, other signs left out.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(base)
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(name: &str) -> Lang {
        *langs()
            .iter()
            .find(|l| l.name() == name)
            .unwrap_or_else(|| panic!("{name}"))
    }

    fn place(name: &str) -> usize {
        order().iter().position(|&l| l == by_name(name)).unwrap()
    }

    #[test]
    fn the_order_is_the_sites() {
        assert_eq!(order().len(), langs().len());
        // Accented letters beside plain ones, and the scripts in their usual order.
        for pair in [
            ["Bosanski", "Čeština"],
            ["Čeština", "Dansk"],
            ["Hrvatski", "Íslenska"],
            ["Íslenska", "Italiano"],
            ["Suomi", "Tiếng Việt"],
            ["Türkçe", "Ελληνικά"],
            ["Ελληνικά", "Български"],
            ["Български", "Қазақша"],
            ["Қазақша", "Македонски"],
            ["Українська", "ქართული"],
            ["ქართული", "עברית"],
            ["עברית", "اردو"],
            ["پښتو", "فارسی"],
            ["فارسی", "नेपाली"],
            ["हिन्दी", "বাংলা"],
            ["ไทย", "ລາວ"],
            ["ខ្មែរ", "한국어"],
            ["한국어", "日本語"],
        ] {
            assert!(place(pair[0]) < place(pair[1]), "{pair:?}");
        }
        assert_eq!(order()[0].name(), "Azərbaycanca");
    }

    #[test]
    fn a_search_finds_by_every_name() {
        let found =
            |ui: Lang, q: &str| -> Vec<&str> { shown(ui, q).iter().map(|l| l.tag()).collect() };
        assert_eq!(found(Lang::En, "por"), ["pt-BR", "pt-PT"]);
        assert_eq!(found(Lang::Ru, "польск"), ["pl"]);
        assert_eq!(found(Lang::Ru, "Hindi"), ["hi"]);
        assert_eq!(found(Lang::En, "espanol"), ["es"]);
        assert_eq!(found(Lang::En, "ČEŠT"), ["cs"]);
        assert_eq!(found(Lang::En, "zh-hant"), ["zh-Hant"]);
        assert_eq!(found(Lang::En, "  "), found(Lang::En, ""));
        assert!(found(Lang::En, "klingon").is_empty());
        assert!(found(Lang::En, "<script>").is_empty());
    }

    #[test]
    fn the_search_field_takes_only_text_and_only_so_much() {
        let mut p = Picker::open(Lang::En);
        assert!(!p.type_char(Lang::En, ' '));
        assert!(!p.type_char(Lang::En, '\u{7}'));
        assert!(!p.type_char(Lang::En, '\n'));
        for c in "x".repeat(100).chars() {
            p.type_char(Lang::En, c);
        }
        assert_eq!(p.query.chars().count(), MAX_QUERY);
        while p.erase(Lang::En) {}
        assert!(!p.erase(Lang::En));
        assert!(p.type_char(Lang::En, 'p'));
        assert_eq!(p.active, Some(0));
        assert_eq!(p.scroll, 0.0);
    }

    #[test]
    fn it_opens_on_the_language_in_use() {
        for &ui in langs() {
            let p = Picker::open(ui);
            let at = order().iter().position(|&l| l == ui).unwrap();
            let c = cell(at, p.scroll);
            let g = grid(order().len());
            assert!(c.y >= g.y && c.bottom() <= g.bottom(), "{}", ui.tag());
        }
    }

    #[test]
    fn the_arrows_keep_the_highlight_in_sight() {
        let mut p = Picker::open(Lang::En);
        let n = order().len();
        assert_eq!(p.step(Lang::En, 0), Some(Lang::En));
        for _ in 0..n {
            p.step(Lang::En, COLUMNS as isize);
            let c = cell(p.active.unwrap(), p.scroll);
            assert!(c.y >= GRID_Y - 0.01 && c.bottom() <= GRID_Y + grid_h(n) + 0.01);
        }
        assert_eq!(p.active, Some(n - 1));
        p.jump(Lang::En, false);
        assert_eq!((p.active, p.scroll), (Some(0), 0.0));
        p.scroll_by(Lang::En, 1e9);
        assert_eq!(p.scroll, max_scroll(n));
        p.scroll_by(Lang::En, f32::NAN);
        assert_eq!(p.scroll, 0.0);
    }

    #[test]
    fn the_panel_fits_under_the_button_and_shrinks_to_a_search() {
        let all = panel(order().len());
        assert!(all.bottom() <= 584.0, "{all:?}");
        assert!(panel(2).h < all.h && panel(0).h < panel(2).h);
        let t = thumb(order().len(), max_scroll(order().len())).unwrap();
        assert!((t.bottom() - grid(order().len()).bottom()).abs() < 0.01);
        assert!(thumb(2, 0.0).is_none());
    }
}
