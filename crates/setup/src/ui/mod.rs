//! The installer's window as data: what it shows on each screen, laid out in
//! device-independent pixels, with no Windows calls, so the layout is tested on every
//! system. `crate::win` draws it with Direct2D and DirectWrite.

pub mod access;
pub mod layout;
pub mod picker;
#[cfg(test)]
mod preview;
pub mod text;
pub mod theme;

/// A rectangle in device-independent pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn inset(&self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.w - 2.0 * by,
            self.h - 2.0 * by,
        )
    }

    /// The same place seen from the other side of a window `width` wide (right to left).
    pub fn mirrored(&self, width: f32) -> Self {
        Self::new(width - self.x - self.w, self.y, self.w, self.h)
    }

    /// The part of it inside `other`, if any.
    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }
}

/// An sRGB color with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u32, pub u8);

impl Color {
    pub const fn rgb(hex: u32) -> Self {
        Self(hex, 255)
    }

    pub const fn alpha(self, a: u8) -> Self {
        Self(self.0, a)
    }

    /// Under a shade of black, as the launcher's pressed main button is.
    pub const fn shaded(self) -> Self {
        const fn part(c: u32) -> u32 {
            c * 82 / 100
        }
        let (r, g, b) = (self.0 >> 16, (self.0 >> 8) & 0xff, self.0 & 0xff);
        Self(part(r) << 16 | part(g) << 8 | part(b), self.1)
    }

    pub fn r(&self) -> f32 {
        ((self.0 >> 16) & 0xff) as f32 / 255.0
    }

    pub fn g(&self) -> f32 {
        ((self.0 >> 8) & 0xff) as f32 / 255.0
    }

    pub fn b(&self) -> f32 {
        (self.0 & 0xff) as f32 / 255.0
    }

    pub fn a(&self) -> f32 {
        f32::from(self.1) / 255.0
    }
}

/// What a press does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Install,
    Settings,
    Back,
    Language,
    ChangeData,
    ChangeProgram,
    ToggleStats,
    ToggleDesktop,
    /// "Portable": the data beside the program.
    TogglePortable,
    /// "Start with Windows", into the tray.
    ToggleAutostart,
    Terms,
    Privacy,
    StatsInfo,
    Cancel,
    Minimize,
    Close,
    Retry,
    OpenAgain,
    /// The launcher already installed, as it is.
    OpenInstalled,
    /// Microsoft's page with WebView2, when the download does not work.
    Manual,
    /// The uninstaller's "Also remove games, mods and worlds".
    ToggleEverything,
    /// The uninstaller's "Uninstall".
    Remove,
    /// "Fix it", "Restore shortcut" and the try after a failed one: the launcher is
    /// mended instead of removed (`win::mend`).
    Mend,
    /// "Restart": Windows restarts, and the mending goes on after it (`win::mend`).
    Restart,
    /// "Free up space": Windows' own page for it.
    FreeSpace,
    /// One of the six tiles "Something wrong? We can help".
    Tile(u8),
    /// The launcher opens at this place.
    Help(crate::help::Topic),
    /// "Ask Fenek" what went wrong, and the field for the player's own words.
    AskFenek,
    Words,
    /// "It says I don't own the game".
    NotBought,
    /// Microsoft's page for a new password.
    Password,
    /// The launcher file's own report at VirusTotal.
    VirusTotal,
    /// The site's page on whether the launcher is safe.
    Safety,
    /// The data folder in Explorer, before it is erased.
    OpenFolder,
    /// An answer to "Why are you leaving?", by its place in `reason::REASONS`.
    Reason(u8),
    /// The uninstaller's field for the player's own words.
    Note,
    /// "Send logs so we can find the problem", and the "?" beside it.
    ToggleLogs,
    LogsHelp,
    /// "Done": the answer goes, and the window closes.
    Done,
    /// "Tell us" on a failure: the report (`report.rs`).
    Report,
    /// "Open Discord" once the report is sent.
    Discord,
    /// The language list's search field.
    LanguageSearch,
    /// A language in the list, by its place in `text::langs()`.
    PickLanguage(u8),
    /// "Help translate" under the language list.
    HelpTranslate,
}

impl Action {
    /// A part of the open language list, which alone takes presses while it is open.
    pub fn in_language_list(self) -> bool {
        matches!(
            self,
            Action::Language
                | Action::LanguageSearch
                | Action::PickLanguage(_)
                | Action::HelpTranslate
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

/// A font size and weight; the renderer picks the family.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    pub size: f32,
    pub weight: Weight,
}

impl Font {
    pub const fn new(size: f32, weight: Weight) -> Self {
        Self { size, weight }
    }

    /// One line's height.
    pub fn line(&self) -> f32 {
        (self.size * 1.4).round()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Left, or right in a right-to-left language.
    Start,
    Center,
    End,
}

/// A part of a text: bold, or a link.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub link: Option<Action>,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bold: false,
            link: None,
        }
    }

    pub fn bold(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bold: true,
            link: None,
        }
    }

    pub fn link(text: impl Into<String>, action: Action) -> Self {
        Self {
            text: text.into(),
            bold: false,
            link: Some(action),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Sliders,
    Back,
    Info,
    Warning,
    Check,
    Cross,
    ChevronDown,
    ChevronUp,
    /// Lines of text: the language button's mark, as on the site.
    Letters,
    Search,
    /// Leaves for a web page.
    External,
    Trash,
    Folder,
    /// Windows' sign that it will ask an administrator.
    Shield,
    /// A speech bubble: "Tell us".
    Chat,
    /// A row that opens something.
    Onward,
}

/// A part of an icon, on a 20 × 20 grid, drawn with a 1.46 pixel round stroke: the
/// launcher's icons (src/components/Icon.tsx, 24 units, 1.75 stroke) scaled to 20.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke {
    Line(f32, f32, f32, f32),
    /// Through three points.
    Bend([(f32, f32); 3]),
    Circle(f32, f32, f32),
    /// A filled dot.
    Dot(f32, f32, f32),
}

impl Icon {
    /// Its strokes; `rtl` turns the ones that point the way of reading.
    pub fn strokes(self, rtl: bool) -> Vec<Stroke> {
        use Stroke::{Bend, Circle, Dot, Line};
        match self {
            Icon::Sliders => vec![
                Line(4.17, 2.5, 4.17, 4.17),
                Circle(4.17, 5.83, 1.67),
                Line(4.17, 7.5, 4.17, 17.08),
                Line(10.0, 2.92, 10.0, 11.67),
                Circle(10.0, 13.33, 1.67),
                Line(10.0, 15.0, 10.0, 17.08),
                Line(15.83, 2.92, 15.83, 6.67),
                Circle(15.83, 8.33, 1.67),
                Line(15.83, 10.0, 15.83, 17.08),
            ],
            Icon::Back if rtl => vec![
                Bend([(11.67, 4.58), (17.08, 10.0), (11.67, 15.42)]),
                Line(17.08, 10.0, 2.92, 10.0),
            ],
            Icon::Back => vec![
                Bend([(8.33, 4.58), (2.92, 10.0), (8.33, 15.42)]),
                Line(2.92, 10.0, 17.08, 10.0),
            ],
            Icon::Info => vec![
                Circle(10.0, 10.0, 7.5),
                Line(10.0, 9.58, 10.0, 14.17),
                Dot(10.0, 6.25, 0.83),
            ],
            Icon::Warning => vec![
                Bend([(10.0, 2.92), (17.5, 17.08), (2.5, 17.08)]),
                Line(2.5, 17.08, 10.0, 2.92),
                Line(10.0, 7.5, 10.0, 10.83),
                Dot(10.0, 14.17, 0.83),
            ],
            Icon::Check => vec![Bend([(3.75, 10.0), (7.92, 14.17), (16.25, 5.83)])],
            Icon::Cross => vec![
                Line(4.58, 4.58, 15.42, 15.42),
                Line(15.42, 4.58, 4.58, 15.42),
            ],
            Icon::External => vec![
                Bend([(9.0, 4.0), (4.0, 4.0), (4.0, 16.0)]),
                Bend([(4.0, 16.0), (16.0, 16.0), (16.0, 11.0)]),
                Line(10.0, 10.0, 16.5, 3.5),
                Bend([(11.5, 3.5), (16.5, 3.5), (16.5, 8.5)]),
            ],
            Icon::ChevronDown => vec![Bend([(4.58, 7.08), (10.0, 12.5), (15.42, 7.08)])],
            Icon::ChevronUp => vec![Bend([(4.58, 12.5), (10.0, 7.08), (15.42, 12.5)])],
            Icon::Letters => {
                let x = |v: f32| if rtl { 20.0 - v } else { v };
                vec![
                    Line(x(3.33), 5.0, x(11.67), 5.0),
                    Line(x(3.33), 10.0, x(9.17), 10.0),
                    Line(x(3.33), 15.0, x(11.67), 15.0),
                    Line(x(16.25), 3.33, x(16.25), 16.67),
                ]
            }
            Icon::Search => vec![Circle(8.75, 8.75, 6.25), Line(13.33, 13.33, 17.5, 17.5)],
            Icon::Trash => vec![
                Line(3.33, 6.25, 16.67, 6.25),
                Bend([(7.08, 6.25), (7.08, 2.92), (12.92, 2.92)]),
                Line(12.92, 2.92, 12.92, 6.25),
                Bend([(5.0, 6.25), (5.83, 17.08), (14.17, 17.08)]),
                Line(14.17, 17.08, 15.0, 6.25),
                Line(10.0, 10.0, 10.0, 13.75),
            ],
            Icon::Shield => vec![
                Bend([(10.0, 2.92), (16.67, 5.0), (16.67, 10.0)]),
                Bend([(16.67, 10.0), (16.18, 12.46), (14.82, 14.53)]),
                Bend([(14.82, 14.53), (12.71, 16.21), (10.0, 17.5)]),
                Bend([(10.0, 17.5), (7.29, 16.21), (5.18, 14.53)]),
                Bend([(5.18, 14.53), (3.82, 12.46), (3.33, 10.0)]),
                Bend([(3.33, 10.0), (3.33, 5.0), (10.0, 2.92)]),
            ],
            Icon::Chat if rtl => vec![
                Line(16.67, 4.17, 3.33, 4.17),
                Line(3.33, 4.17, 3.33, 13.33),
                Line(3.33, 13.33, 13.33, 13.33),
                Line(13.33, 13.33, 16.67, 16.67),
                Line(16.67, 16.67, 16.67, 4.17),
            ],
            Icon::Chat => vec![
                Line(3.33, 4.17, 16.67, 4.17),
                Line(16.67, 4.17, 16.67, 13.33),
                Line(16.67, 13.33, 6.67, 13.33),
                Line(6.67, 13.33, 3.33, 16.67),
                Line(3.33, 16.67, 3.33, 4.17),
            ],
            Icon::Onward if rtl => vec![Bend([(12.5, 4.17), (6.67, 10.0), (12.5, 15.83)])],
            Icon::Onward => vec![Bend([(7.5, 4.17), (13.33, 10.0), (7.5, 15.83)])],
            Icon::Folder => vec![
                Bend([(2.5, 4.17), (7.71, 4.17), (9.38, 5.83)]),
                Bend([(9.38, 5.83), (17.5, 5.83), (17.5, 16.67)]),
                Bend([(17.5, 16.67), (2.5, 16.67), (2.5, 4.17)]),
            ],
        }
    }
}

/// One thing drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Box {
        fill: Option<Color>,
        stroke: Option<Color>,
        radius: f32,
    },
    Text {
        spans: Vec<Span>,
        font: Font,
        color: Color,
        link: Color,
        align: Align,
        /// Wraps onto more lines; otherwise one line, cut with an ellipsis.
        wrap: bool,
        /// In the launcher's own fonts (`true`) or Windows' (`false`), whatever the
        /// window's language uses: a language's name in the language list.
        own: Option<bool>,
    },
    Logo,
    /// Typed text in a field, wrapped and scrolled so its end shows, with the caret
    /// after it when `caret` is set.
    Field {
        text: String,
        font: Font,
        color: Color,
        caret: Option<Color>,
    },
    /// A picture of the game look (`look.rs`): the day one, or the evening one in the
    /// dark theme.
    Picture(crate::look::Scene),
    Icon {
        icon: Icon,
        color: Color,
    },
    /// A ring `width` wide inside the rectangle.
    Ring {
        color: Color,
        width: f32,
    },
    /// The corner of a speech bubble: a square standing on its tip.
    Tail(Color),
    /// A row of blocks (`blocks`); `None`: still unknown, a run of lit blocks goes
    /// along the row.
    Progress {
        value: Option<f32>,
        track: Color,
        fill: Color,
        phase: f32,
    },
    Toggle {
        on: bool,
    },
    Checkbox {
        on: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub rect: Rect,
    pub kind: Kind,
    /// Pressing it does this; it also takes the keyboard focus.
    pub action: Option<Action>,
    /// Its name for the focus ring's shape: the radius of the ring.
    pub radius: f32,
    /// Drawn, pressed and read only inside this: the scrolled language list.
    pub clip: Option<Rect>,
}

impl Item {
    /// What of it can be seen: all of it, its part inside its clip, or nothing.
    pub fn visible(&self) -> Option<Rect> {
        match &self.clip {
            Some(c) => self.rect.intersect(c),
            None => Some(self.rect),
        }
    }
}

/// Measures text as the renderer will lay it out.
pub trait Measure {
    /// The width of `text` on one line.
    fn width(&self, spans: &[Span], font: Font) -> f32;
    /// The height of `text` wrapped at `width`.
    fn height(&self, spans: &[Span], font: Font, width: f32) -> f32;
}

/// The progress bar's blocks, as the launcher draws them (src/components/ProgressBar.tsx,
/// "Blocks" size S): 11 px wide with 2 px between them, from the start
/// edge, the last one cut at the bar's end.
pub const BLOCK: f32 = 11.0;
pub const BLOCK_GAP: f32 = 2.0;
/// The bar's height.
pub const BAR_HEIGHT: f32 = 8.0;

/// Each block of a progress bar in `r` with the lit part of it, if any: up to `value`
/// (0–1) from the start edge, or with `value` unknown a band of a quarter of the bar at
/// `phase` (0–1). Right to left the row starts at the right edge.
pub fn blocks(r: Rect, value: Option<f32>, phase: f32, rtl: bool) -> Vec<(Rect, Option<Rect>)> {
    let share = |v: f32| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
    let (from, to) = match value {
        Some(v) => (0.0, share(v) * r.w),
        None => {
            let start = share(phase) * 0.75 * r.w;
            (start, start + 0.25 * r.w)
        }
    };
    let place = |start: f32, width: f32| {
        let x = if rtl {
            r.right() - start - width
        } else {
            r.x + start
        };
        Rect::new(x, r.y, width, r.h)
    };
    let mut out = Vec::new();
    let mut start = 0.0;
    while start < r.w {
        let width = BLOCK.min(r.w - start);
        let lit_from = from.max(start);
        let lit_to = to.min(start + width);
        let lit = (lit_to > lit_from).then(|| {
            // Right to left a block fills from its right edge.
            let inner = lit_from - start;
            place(start + inner, lit_to - lit_from)
        });
        out.push((place(start, width), lit));
        start += BLOCK + BLOCK_GAP;
    }
    out
}

#[cfg(test)]
mod blocks_tests {
    use super::*;

    #[test]
    fn blocks_fill_from_the_start_edge_and_the_current_one_partly() {
        let r = Rect::new(10.0, 0.0, 50.0, BAR_HEIGHT);
        let row = blocks(r, Some(0.5), 0.0, false);
        // 11 + 2 + 11 + 2 + 11 + 2 + 11 = 50: four blocks.
        assert_eq!(row.len(), 4);
        assert_eq!(row[0].0, Rect::new(10.0, 0.0, 11.0, BAR_HEIGHT));
        assert_eq!(row[0].1, Some(row[0].0));
        // Half of 50 is 25: the second block whole (13..24), the third from 26 not yet.
        assert_eq!(row[1].1, Some(row[1].0));
        assert_eq!(row[2].1, None);
        assert_eq!(row[3].1, None);
        let partly = blocks(r, Some(0.4), 0.0, false);
        assert_eq!(partly[1].1, Some(Rect::new(23.0, 0.0, 7.0, BAR_HEIGHT)));
    }

    #[test]
    fn right_to_left_starts_at_the_right_edge() {
        let r = Rect::new(0.0, 0.0, 50.0, BAR_HEIGHT);
        let row = blocks(r, Some(0.4), 0.0, true);
        assert_eq!(row[0].0, Rect::new(39.0, 0.0, 11.0, BAR_HEIGHT));
        // The second block (26..37) lit 7 px from its right edge.
        assert_eq!(row[1].1, Some(Rect::new(30.0, 0.0, 7.0, BAR_HEIGHT)));
    }

    #[test]
    fn an_unknown_share_lights_a_quarter_and_nothing_past_the_bar() {
        let r = Rect::new(0.0, 0.0, 380.0, BAR_HEIGHT);
        for phase in [-1.0, 0.0, 0.5, 1.0, 2.0, f32::NAN, f32::INFINITY] {
            let row = blocks(r, None, phase, false);
            let lit: f32 = row.iter().filter_map(|(_, l)| l.map(|l| l.w)).sum();
            assert!(lit <= 0.25 * 380.0 + 0.01, "{phase}: {lit}");
            for (block, l) in &row {
                assert!(block.right() <= r.right() + 0.01);
                if let Some(l) = l {
                    assert!(l.x >= block.x - 0.01 && l.right() <= block.right() + 0.01);
                }
            }
        }
        assert!(blocks(Rect::new(0.0, 0.0, 0.0, 8.0), Some(1.0), 0.0, false).is_empty());
        assert!(
            blocks(r, Some(f32::NAN), 0.0, false)
                .iter()
                .all(|(_, l)| l.is_none())
        );
    }
}
