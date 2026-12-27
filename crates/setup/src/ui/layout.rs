//! What each screen shows, and where: the window of variant 1 "like a welcome"
//! from the design page, 640 × 608 device-independent pixels. Laid out left to right;
//! right to left the whole picture is mirrored and text runs right to left.

use super::picker::{self, Picker};
use super::text::{self, Lang};
use super::theme::Theme;
use super::{Action, Align, Color, Font, Icon, Item, Kind, Measure, Rect, Span, Weight};
use crate::found::Found;
use crate::look::{Look, Scene};
use crate::plan::PlanError;
use crate::version::{self, Standing};
use crate::winpath::PathProblem;

pub const WIDTH: f32 = 640.0;
pub const HEIGHT: f32 = 608.0;

/// The smallest scale the window shrinks to (three quarters of 96).
pub const MIN_DPI: u32 = 72;

/// The scale the window draws at: the monitor's own, made smaller when the window
/// with its frame would not fit the monitor's work area (a 1366 × 768 screen at 125 %,
/// 1080p at 200 %), so the buttons at the bottom always stay on the screen.
/// `work` is the work area and `frame` the frame's width and height, in pixels.
pub fn fitted_dpi(dpi: u32, work: (i32, i32), frame: (i32, i32)) -> u32 {
    let room_w = (work.0 - frame.0).max(1) as f32;
    let room_h = (work.1 - frame.1).max(1) as f32;
    let fit = ((room_w / WIDTH).min(room_h / HEIGHT) * 96.0).floor();
    let fit = if fit.is_finite() { fit as u32 } else { dpi };
    dpi.min(fit).max(MIN_DPI.min(dpi))
}

const SIDE: f32 = 24.0;
const CARD: Rect = Rect::new(SIDE, 58.0, WIDTH - 2.0 * SIDE, 506.0);
const X: f32 = CARD.x + 24.0;
const CW: f32 = CARD.w - 48.0;
const TOP: f32 = CARD.y + 24.0;
const BUTTON_H: f32 = 44.0;
const BUTTON_Y: f32 = CARD.y + CARD.h - 24.0 - BUTTON_H;
const RULE_Y: f32 = BUTTON_Y - 16.0;
/// Content ends here, above the rule over the buttons.
pub const CONTENT_BOTTOM: f32 = RULE_Y - 12.0;
const COLUMN: f32 = 380.0;
/// The pictures of Fenek on an island (`look.rs`): its top in the card, its height at most, the gap
/// under it, and the least height worth drawing; a screen with more to say draws it
/// smaller, or not at all.
const ART_TOP: f32 = 72.0;
const ART_H: f32 = 200.0;
const ART_GAP: f32 = 18.0;
const MIN_ART: f32 = 120.0;
/// Over the install at work and its end, where a bar or a line follows the title.
const WORK_ART_H: f32 = 190.0;
/// The uninstaller's field for the answer, at its tallest.
const NOTE_H: f32 = 120.0;
const NOTE_FONT: Font = Font::new(15.0, Weight::Regular);
/// The gap over "Why are you uninstalling?".
const ASK_GAP: f32 = 22.0;

/// Why a folder cannot be used, shown under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Path(PathProblem),
    NotEmpty,
    AlreadyThere,
    Overlap,
    /// Windows' question for an administrator was answered no.
    AdminDeclined,
}

#[derive(Debug, Clone, Default)]
pub struct Folder {
    pub path: String,
    /// The drive's letter and its free bytes.
    pub free: Option<(char, u64)>,
    pub problem: Option<Problem>,
    /// Only an administrator can make it: Windows asks once.
    pub admin: bool,
    /// A cloud or network folder: warned about, never refused.
    pub risk: Option<data_place::Risk>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Folder,
    Package(Option<i32>),
    NoPackage,
    Choices,
    /// WebView2 did not download; the bytes kept for a resume.
    Download(u64),
    /// WebView2's file could not be written.
    DownloadDisk,
    /// The file was not Microsoft's and was deleted.
    Signature,
    /// Microsoft's installer ended without WebView2 in place; its exit code.
    WebView(Option<i32>),
    /// The uninstaller: the NSIS package's uninstaller failed; its exit code.
    Remove(Option<i32>),
    /// The uninstaller: no launcher in its folder any more.
    NotInstalled,
}

impl Failure {
    /// A failure of the WebView2 step: shown with the steps.
    pub fn of_webview(self) -> bool {
        matches!(
            self,
            Failure::Download(_) | Failure::DownloadDisk | Failure::Signature | Failure::WebView(_)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    Settings,
    Working,
    Opening,
    NotOpened,
    Failed(Failure),
    /// The uninstaller's question, with "Also remove games, mods and worlds".
    Remove,
    Removing,
    Removed,
    /// Windows before 10, by name when it is known.
    OldWindows(Option<&'static str>),
}

/// The launcher already installed, in an update or a reinstall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Present {
    /// Its version, when it reads as one.
    pub version: Option<String>,
    pub standing: Standing,
    /// Its window is open now.
    pub open: bool,
    /// A game it started still runs.
    pub game: bool,
    /// The button was pressed while the game runs: the install starts when it ends.
    pub waiting: bool,
}

impl Default for Present {
    fn default() -> Self {
        Self {
            version: None,
            standing: Standing::Older,
            open: false,
            game: false,
            waiting: false,
        }
    }
}

/// What the uninstaller is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemovePhase {
    #[default]
    Program,
    Data,
    Accounts,
}

/// The answer to "Why are you uninstalling?" on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Feedback {
    #[default]
    Idle,
    Sending,
    Sent,
    Failed,
}

/// The report of a failure, once "Tell us" is pressed (`report.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Told {
    #[default]
    Idle,
    Sending,
    /// Stored, with the number the player can give us.
    Sent(String),
    Failed,
}

/// The uninstaller's state (stage 4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Removal {
    /// Where the games, mods and worlds are.
    pub data: String,
    /// What they hold, once counted.
    pub scan: Option<crate::remove::Scan>,
    /// Whether they may be erased at all (`remove::erasable_data`).
    pub erasable: bool,
    /// "Also remove games, mods and worlds".
    pub everything: bool,
    /// A game the launcher started still runs.
    pub game: bool,
    /// "Uninstall" was pressed while the game runs: removal begins when it ends.
    pub waiting: bool,
    pub phase: RemovePhase,
    /// How the question is asked.
    pub ask: crate::reason::Ask,
    /// The answer typed in the player's words (`reason::Ask::Text`).
    pub note: String,
    /// The field's caret is drawn now (it blinks).
    pub caret: bool,
    /// Some of what was to be erased is still there.
    pub left: bool,
    /// Some of the launcher's sign-ins are still in Windows.
    pub accounts_left: bool,
    /// Tiles of ours that stayed in Steam because it was open.
    pub steam_open: u32,
    /// The mod sandbox's hidden Windows accounts that stayed.
    pub game_accounts: u32,
    /// "Why are you uninstalling?" is asked: the launcher's statistics are on.
    pub asks: bool,
    /// The answer picked, by its place in `reason::REASONS`.
    pub reason: Option<u8>,
    pub feedback: Feedback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Our download of WebView2.
    Download,
    /// Microsoft's installer at work.
    WebView,
    Files,
}

/// The WebView2 step, when this computer needs it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WebviewProgress {
    pub got: u64,
    pub total: Option<u64>,
    /// Bytes a second.
    pub speed: Option<u64>,
    pub eta: Option<u32>,
    /// Seconds Microsoft's installer took, once it is done.
    pub installed_in: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Progress {
    pub phase: Phase,
    /// Share done; `None` while it cannot be known.
    pub value: Option<f32>,
    pub eta: Option<u32>,
    /// Seconds since this phase began.
    pub elapsed: u64,
    /// Where the band of an unknown progress is, 0–1, moving with time.
    pub band: f32,
    pub found: Vec<Found>,
    pub cancellable: bool,
    /// Set when WebView2 is put in first: the window then shows the steps.
    pub webview: Option<WebviewProgress>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            phase: Phase::Files,
            value: None,
            eta: None,
            elapsed: 0,
            band: 0.0,
            found: Vec::new(),
            cancellable: true,
            webview: None,
        }
    }
}

/// Everything the window shows.
#[derive(Debug, Clone)]
pub struct Model {
    pub lang: Lang,
    pub theme: &'static Theme,
    pub screen: Screen,
    /// A launcher is installed: this is an update, in its folder.
    pub update: bool,
    /// What is known of it then.
    pub present: Present,
    pub webview_missing: bool,
    pub data: Folder,
    pub program: Folder,
    pub stats: bool,
    pub desktop: bool,
    /// Portable: `data` is then the program's `launcher-data` folder.
    pub portable: bool,
    /// Start with Windows, off unless the player ticks it.
    pub autostart: bool,
    pub progress: Progress,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    /// Set in the uninstaller.
    pub removal: Option<Removal>,
    /// The language list, while it is open.
    pub picker: Option<Picker>,
    /// What the fast path says about free space on a fresh install.
    pub space: Option<SpaceNote>,
    /// "Tell us" on a failure screen.
    pub told: Told,
    /// The game the player came for from the site's Minecraft pages (`look.rs`): the
    /// words name it.
    pub look: Option<Look>,
}

/// Free space for the games on a fresh install, said on the fast path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceNote {
    /// The default drive (letter, free bytes) was nearly full, so the games go on a
    /// roomier drive.
    Roomier { from: (char, u64), to: (char, u64) },
    /// The games' drive is nearly full and no other drive has room.
    Low { drive: char, free: u64 },
}

impl Model {
    /// The window's title.
    pub fn caption(&self) -> &'static str {
        if self.removal.is_some() {
            self.lang.un().caption
        } else {
            self.lang.words().caption
        }
    }

    /// Puts a plan's refusal under the folder it is about.
    pub fn show_problem(&mut self, error: PlanError) {
        let (data, problem) = match error {
            PlanError::Program(p) => (false, Problem::Path(p)),
            PlanError::Data(p) => (true, Problem::Path(p)),
            PlanError::ProgramNotEmpty => (false, Problem::NotEmpty),
            PlanError::InstalledElsewhere => (false, Problem::AlreadyThere),
            PlanError::DataNotEmpty => (true, Problem::NotEmpty),
            PlanError::DataAlreadyThere => (true, Problem::AlreadyThere),
            PlanError::Overlap => (true, Problem::Overlap),
        };
        if data {
            self.data.problem = Some(problem);
        } else {
            self.program.problem = Some(problem);
        }
        self.screen = Screen::Settings;
    }

    /// Installing asks Windows for an administrator first.
    pub fn needs_admin(&self) -> bool {
        self.program.admin || self.data.admin
    }

    pub fn install_word(&self) -> &'static str {
        let w = self.lang.words();
        if !self.update {
            w.install
        } else if self.present.standing == Standing::Same {
            w.reinstall
        } else {
            w.update
        }
    }
}

struct Out<'a> {
    items: Vec<Item>,
    m: &'a Model,
    measure: &'a dyn Measure,
    /// What is pushed now is seen only inside this (the scrolled language list).
    clip: Option<Rect>,
}

impl Out<'_> {
    fn push(&mut self, rect: Rect, kind: Kind, action: Option<Action>, radius: f32) {
        self.items.push(Item {
            rect,
            kind,
            action,
            radius,
            clip: self.clip,
        });
    }

    fn fill(&mut self, rect: Rect, color: Color, radius: f32) {
        self.push(
            rect,
            Kind::Box {
                fill: Some(color),
                stroke: None,
                radius,
            },
            None,
            0.0,
        );
    }

    /// Text in `rect`; returns its height.
    /// Text wrapped in `rect`'s width; returns its height.
    fn text(
        &mut self,
        rect: Rect,
        spans: Vec<Span>,
        font: Font,
        color: Color,
        align: Align,
    ) -> f32 {
        let h = self.measure.height(&spans, font, rect.w).max(font.line());
        let link = self.m.theme.accent_text;
        let kind = Kind::Text {
            spans,
            font,
            color,
            link,
            align,
            wrap: true,
            own: None,
        };
        self.push(Rect::new(rect.x, rect.y, rect.w, h), kind, None, 0.0);
        h
    }

    /// One line, cut with an ellipsis if it does not fit; returns its height.
    #[allow(clippy::too_many_arguments)]
    fn line(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        s: &str,
        font: Font,
        color: Color,
        align: Align,
    ) -> f32 {
        let link = self.m.theme.accent_text;
        let spans = vec![Span::plain(s)];
        let kind = Kind::Text {
            spans,
            font,
            color,
            link,
            align,
            wrap: false,
            own: None,
        };
        self.push(Rect::new(x, y, w, font.line()), kind, None, 0.0);
        font.line()
    }

    fn state(&self, action: Action) -> (bool, bool) {
        (self.m.hover == Some(action), self.m.pressed == Some(action))
    }

    fn button(&mut self, rect: Rect, label: &str, action: Action, primary: bool, font: Font) {
        self.button_in(rect, label, action, primary, font, true);
    }

    /// A button; faded and without an action while it cannot be pressed.
    fn button_in(
        &mut self,
        rect: Rect,
        label: &str,
        action: Action,
        primary: bool,
        font: Font,
        enabled: bool,
    ) {
        let t = self.m.theme;
        let (hover, pressed) = self.state(action);
        let (hover, pressed) = (hover && enabled, pressed && enabled);
        let alpha = if enabled { 255 } else { 110 };
        let (fill, stroke, color) = if primary {
            (
                if hover || pressed {
                    t.accent_hover
                } else {
                    t.accent
                },
                None,
                t.accent_contrast,
            )
        } else {
            (
                if hover || pressed { t.hover } else { t.surface },
                Some(t.border_strong),
                t.text,
            )
        };
        self.push(
            rect,
            Kind::Box {
                fill: Some(fill.alpha(alpha)),
                stroke: stroke.map(|c| c.alpha(alpha)),
                radius: 8.0,
            },
            enabled.then_some(action),
            8.0,
        );
        let y = rect.y + (rect.h - font.line()) / 2.0;
        // The install button carries Windows' shield when an administrator is asked.
        if action == Action::Install && self.m.needs_admin() {
            let tw = (self.measure.width(&[Span::plain(label)], font).ceil() + 8.0)
                .min(rect.w - 28.0 - 16.0);
            let x = rect.x + (rect.w - tw - 28.0) / 2.0;
            self.push(
                Rect::new(x, rect.y + (rect.h - 20.0) / 2.0, 20.0, 20.0),
                Kind::Icon {
                    icon: Icon::Shield,
                    color: color.alpha(alpha),
                },
                None,
                0.0,
            );
            self.line(
                x + 28.0,
                y,
                tw,
                label,
                font,
                color.alpha(alpha),
                Align::Start,
            );
            return;
        }
        self.line(
            rect.x,
            y,
            rect.w,
            label,
            font,
            color.alpha(alpha),
            Align::Center,
        );
    }

    /// The button that removes: outlined, in the danger color, with a bin; faded and
    /// without an action while it cannot be pressed.
    fn danger_button(&mut self, rect: Rect, label: &str, action: Action, enabled: bool) {
        let t = self.m.theme;
        let font = Font::new(16.0, Weight::Semibold);
        let (hover, pressed) = self.state(action);
        let fill = if enabled && (hover || pressed) {
            t.danger_bg
        } else {
            t.surface
        };
        let alpha = if enabled { 255 } else { 110 };
        self.push(
            rect,
            Kind::Box {
                fill: Some(fill),
                stroke: Some(t.border_strong.alpha(alpha)),
                radius: 8.0,
            },
            enabled.then_some(action),
            8.0,
        );
        let color = t.danger_text.alpha(alpha);
        // Room beyond the measured width, as other buttons have.
        let tw = (self.measure.width(&[Span::plain(label)], font).ceil() + 16.0)
            .min(rect.w - 28.0 - 16.0);
        let x = rect.x + (rect.w - tw - 28.0) / 2.0;
        self.push(
            Rect::new(x, rect.y + (rect.h - 20.0) / 2.0, 20.0, 20.0),
            Kind::Icon {
                icon: Icon::Trash,
                color,
            },
            None,
            0.0,
        );
        let y = rect.y + (rect.h - font.line()) / 2.0;
        self.line(x + 28.0, y, tw, label, font, color, Align::Start);
    }

    /// A button's width for its label.
    fn button_w(&self, label: &str, font: Font, min: f32) -> f32 {
        (self.measure.width(&[Span::plain(label)], font) + 48.0)
            .max(min)
            .ceil()
    }

    /// A quiet button: an icon and words in the accent's text color.
    /// A quiet button at work: its label, muted, and no press.
    fn quiet_busy(&mut self, x: f32, y: f32, icon: Icon, label: &str) {
        let t = self.m.theme;
        let font = Font::new(15.0, Weight::Semibold);
        let tw = self.measure.width(&[Span::plain(label)], font).ceil() + 6.0;
        self.push(
            Rect::new(x, y + (BUTTON_H - 20.0) / 2.0, 20.0, 20.0),
            Kind::Icon {
                icon,
                color: t.muted,
            },
            None,
            0.0,
        );
        self.line(
            x + 30.0,
            y + (BUTTON_H - font.line()) / 2.0,
            tw,
            label,
            font,
            t.muted,
            Align::Start,
        );
    }

    fn quiet(&mut self, x: f32, y: f32, icon: Icon, label: &str, action: Action) {
        let t = self.m.theme;
        let font = Font::new(15.0, Weight::Semibold);
        let tw = self.measure.width(&[Span::plain(label)], font).ceil() + 6.0;
        let rect = Rect::new(x - 8.0, y, tw + 46.0, BUTTON_H);
        let (hover, pressed) = self.state(action);
        let fill = (hover || pressed).then_some(t.hover);
        self.push(
            rect,
            Kind::Box {
                fill,
                stroke: None,
                radius: 8.0,
            },
            Some(action),
            8.0,
        );
        self.push(
            Rect::new(x, y + (BUTTON_H - 20.0) / 2.0, 20.0, 20.0),
            Kind::Icon {
                icon,
                color: t.accent_text,
            },
            None,
            0.0,
        );
        self.line(
            x + 30.0,
            y + (BUTTON_H - font.line()) / 2.0,
            tw,
            label,
            font,
            t.accent_text,
            Align::Start,
        );
    }

    /// A tinted panel with an icon; returns its height.
    fn panel(&mut self, y: f32, spans: Vec<Span>, danger: bool) -> f32 {
        self.panel_in(y, spans, if danger { Tone::Danger } else { Tone::Info })
    }

    fn panel_h(&self, spans: &[Span]) -> f32 {
        let font = Font::new(15.0, Weight::Regular);
        self.measure.height(spans, font, CW - 64.0).max(font.line()) + 28.0
    }

    fn panel_in(&mut self, y: f32, spans: Vec<Span>, tone: Tone) -> f32 {
        let t = self.m.theme;
        let (bg, fg, icon) = match tone {
            Tone::Danger => (t.danger_bg, t.danger_text, Icon::Warning),
            Tone::Warn => (t.warn_bg, t.warn_text, Icon::Warning),
            Tone::Info => (t.info_bg, t.info_text, Icon::Info),
            Tone::Done => (t.hover, t.accent_text, Icon::Check),
        };
        let font = Font::new(15.0, Weight::Regular);
        let tw = CW - 48.0 - 16.0;
        let th = self.measure.height(&spans, font, tw).max(font.line());
        let h = th + 28.0;
        self.fill(Rect::new(X, y, CW, h), bg, 10.0);
        self.push(
            Rect::new(X + 16.0, y + 15.0, 20.0, 20.0),
            Kind::Icon { icon, color: fg },
            None,
            0.0,
        );
        self.text(
            Rect::new(X + 48.0, y + 14.0, tw, th),
            spans,
            font,
            fg,
            Align::Start,
        );
        h
    }

    /// The picture of `scene`, `h` tall, across the card's middle at `y`.
    fn picture(&mut self, scene: Scene, y: f32, h: f32) {
        let w = Scene::width_at(h);
        self.push(
            Rect::new(((WIDTH - w) / 2.0).round(), y.round(), w, h.round()),
            Kind::Picture(scene),
            None,
            0.0,
        );
    }

    /// The picture of `scene` above `block` pixels of a screen's own: where that
    /// block starts, or `None` when the picture does not fit (too much to say).
    fn picture_above(&mut self, scene: Scene, block: f32, most: f32) -> Option<f32> {
        let h = (CONTENT_BOTTOM - ART_TOP - ART_GAP - block)
            .min(most)
            .floor();
        if h < MIN_ART {
            return None;
        }
        self.picture(scene, ART_TOP, h);
        Some(ART_TOP + h + ART_GAP)
    }

    /// The picture of `scene` in the middle of what is left of the content under `y`.
    fn picture_below(&mut self, scene: Scene, y: f32) {
        let room = CONTENT_BOTTOM - y - 2.0 * ART_GAP;
        let h = room.min(ART_H).floor();
        if h >= MIN_ART {
            self.picture(scene, y + ART_GAP + (room - h) / 2.0, h);
        }
    }

    fn rule(&mut self) {
        let c = self.m.theme.border_soft;
        self.fill(Rect::new(X, RULE_Y, CW, 1.0), c, 0.0);
    }

    /// One or two buttons at the right of the footer: (label, action, primary).
    fn footer_right(&mut self, buttons: &[(&str, Action, bool)]) {
        let all: Vec<(&str, Action, bool, bool)> =
            buttons.iter().map(|&(l, a, p)| (l, a, p, true)).collect();
        self.footer_right_in(&all);
    }

    /// The same, each also with whether it can be pressed.
    fn footer_right_in(&mut self, buttons: &[(&str, Action, bool, bool)]) {
        let font = Font::new(16.0, Weight::Semibold);
        let mut right = X + CW;
        for &(label, action, primary, enabled) in buttons.iter().rev() {
            let shield = if action == Action::Install && self.m.needs_admin() {
                28.0
            } else {
                0.0
            };
            let w =
                self.button_w(label, font, if primary { 160.0 } else { 112.0 } - shield) + shield;
            self.button_in(
                Rect::new(right - w, BUTTON_Y, w, BUTTON_H),
                label,
                action,
                primary,
                font,
                enabled,
            );
            right -= w + 12.0;
        }
    }

    /// A round choice with its label in a cell `w` wide; returns its height. Without
    /// an action it cannot be pressed.
    fn radio(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        on: bool,
        action: Option<Action>,
    ) -> f32 {
        let t = self.m.theme;
        let font = Font::new(15.0, Weight::Regular);
        let size = 18.0;
        let row = 26.0;
        let hover = action.is_some_and(|a| self.state(a).0);
        self.push(
            Rect::new(x - 6.0, y - 3.0, w, row + 6.0),
            Kind::Box {
                fill: hover.then_some(t.hover),
                stroke: None,
                radius: 8.0,
            },
            action,
            8.0,
        );
        let top = y + (row - size) / 2.0;
        self.push(
            Rect::new(x, top, size, size),
            Kind::Box {
                fill: Some(t.surface),
                stroke: Some(if on { t.accent } else { t.border_strong }),
                radius: size / 2.0,
            },
            None,
            0.0,
        );
        if on {
            self.fill(Rect::new(x + 5.0, top + 5.0, 8.0, 8.0), t.accent, 4.0);
        }
        self.line(
            x + size + 10.0,
            y + (row - font.line()) / 2.0,
            w - size - 22.0,
            label,
            font,
            t.text,
            Align::Start,
        );
        row
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Info,
    Warn,
    Danger,
    /// Done as asked: the report is sent.
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepState {
    Waiting,
    Active,
    Done,
    Failed,
}

/// One of the steps on the way with WebView2: its badge, its name and what is known.
/// A step's row.
const ROW: f32 = 30.0;

fn step(o: &mut Out, y: f32, n: u8, label: &str, state: StepState, right: &str) {
    let t = o.m.theme;
    let c = Rect::new(X, y + (ROW - 24.0) / 2.0, 24.0, 24.0);
    let (fill, stroke) = match state {
        StepState::Waiting => (Some(t.surface), Some(t.border_strong)),
        StepState::Active => (Some(t.accent), None),
        StepState::Done => (Some(t.hover), None),
        StepState::Failed => (Some(t.danger_bg), None),
    };
    o.push(
        c,
        Kind::Box {
            fill,
            stroke,
            radius: 12.0,
        },
        None,
        0.0,
    );
    match state {
        StepState::Done | StepState::Failed => {
            let (icon, color) = if state == StepState::Done {
                (Icon::Check, t.accent_text)
            } else {
                (Icon::Cross, t.danger_text)
            };
            o.push(
                Rect::new(c.x + 4.0, c.y + 4.0, 16.0, 16.0),
                Kind::Icon { icon, color },
                None,
                0.0,
            );
        }
        StepState::Waiting | StepState::Active => {
            let font = Font::new(13.0, Weight::Bold);
            let color = if state == StepState::Active {
                t.accent_contrast
            } else {
                t.muted
            };
            o.line(
                c.x,
                c.y + (24.0 - font.line()) / 2.0,
                24.0,
                &n.to_string(),
                font,
                color,
                Align::Center,
            );
        }
    }
    let rf = Font::new(14.0, Weight::Regular);
    let rw = if right.is_empty() {
        0.0
    } else {
        o.measure.width(&[Span::plain(right)], rf).ceil() + 8.0
    };
    let (font, color) = if state == StepState::Active {
        (Font::new(15.0, Weight::Semibold), t.text)
    } else {
        (Font::new(15.0, Weight::Regular), t.muted)
    };
    let lx = X + 36.0;
    o.line(
        lx,
        y + (ROW - font.line()) / 2.0,
        CW - 36.0 - rw - 12.0,
        label,
        font,
        color,
        Align::Start,
    );
    if !right.is_empty() {
        let rc = if state == StepState::Failed {
            t.danger_text
        } else {
            t.muted
        };
        o.line(
            X + CW - rw,
            y + (ROW - rf.line()) / 2.0,
            rw,
            right,
            rf,
            rc,
            Align::End,
        );
    }
}

/// Microsoft's installer gives no share: a crafting grid fills while it works.
fn grid(o: &mut Out, x: f32, y: f32, band: f32) {
    let t = o.m.theme;
    let lit = ((band * 10.0).floor() as usize).min(9);
    for i in 0..9 {
        let (cx, cy) = ((i % 3) as f32, (i / 3) as f32);
        let color = if i < lit { t.accent } else { t.border_strong };
        o.fill(Rect::new(x + cx * 7.0, y + cy * 7.0, 5.0, 5.0), color, 1.5);
    }
}

/// The way with WebView2: what is being done now, the four steps, a note and the
/// buttons; with `failure`, the step that failed and what to do.
fn steps_screen(o: &mut Out, failure: Option<Failure>) {
    let t = o.m.theme;
    let lang = o.m.lang;
    let w = lang.words();
    let p = &o.m.progress;
    let wv = p.webview.clone().unwrap_or_default();
    let mut y = TOP;
    let title = match failure {
        Some(Failure::Download(_) | Failure::DownloadDisk) => w.fail_download,
        Some(Failure::Signature) => w.fail_signature,
        Some(Failure::WebView(_)) => w.fail_install,
        Some(_) => w.failed_title,
        None if o.m.update && o.m.present.standing != Standing::Same => w.working_update,
        None => w.working,
    };
    y += o.line(
        X,
        y,
        CW,
        title,
        Font::new(22.0, Weight::Bold),
        t.text,
        Align::Start,
    ) + 10.0;
    let hf = Font::new(16.0, Weight::Semibold);
    let sf = Font::new(14.0, Weight::Regular);
    let track = if t.dark { t.border_strong } else { t.border };
    if failure.is_none() {
        match p.phase {
            Phase::Download | Phase::Files => {
                let (heading, left, right) = if p.phase == Phase::Download {
                    (
                        w.dl_heading,
                        text::of_size(lang, wv.got, wv.total),
                        text::speed(lang, wv.speed, wv.eta),
                    )
                } else {
                    (
                        w.files_heading,
                        String::new(),
                        p.value
                            .map(|v| text::percent(lang, v, p.eta))
                            .unwrap_or_default(),
                    )
                };
                y += o.line(X, y, CW, heading, hf, t.text, Align::Start) + 12.0;
                o.push(
                    Rect::new(X, y, CW, super::BAR_HEIGHT),
                    Kind::Progress {
                        value: p.value,
                        track,
                        fill: t.accent,
                        phase: p.band,
                    },
                    None,
                    0.0,
                );
                y += super::BAR_HEIGHT + 10.0;
                let rw = o.measure.width(&[Span::plain(right.as_str())], sf).ceil() + 8.0;
                o.line(X, y, CW - rw - 12.0, &left, sf, t.muted, Align::Start);
                o.line(X + CW - rw, y, rw, &right, sf, t.muted, Align::End);
                y += sf.line() + 12.0;
            }
            Phase::WebView => {
                grid(o, X + 2.0, y + 2.0, p.band);
                y += o.line(
                    X + 30.0,
                    y,
                    CW - 30.0,
                    w.inst_heading,
                    hf,
                    t.text,
                    Align::Start,
                ) + 16.0;
            }
        }
    }
    // The steps: download, install, files, open.
    let at = match (failure, p.phase) {
        (Some(Failure::Download(_) | Failure::DownloadDisk | Failure::Signature), _) => 0,
        (Some(Failure::WebView(_)), _) => 1,
        (_, Phase::Download) => 0,
        (_, Phase::WebView) => 1,
        (_, Phase::Files) => 2,
    };
    let state = |i: usize| match i.cmp(&at) {
        std::cmp::Ordering::Less => StepState::Done,
        std::cmp::Ordering::Equal if failure.is_some() => StepState::Failed,
        std::cmp::Ordering::Equal => StepState::Active,
        std::cmp::Ordering::Greater => StepState::Waiting,
    };
    let download_right = match failure {
        Some(Failure::Download(_)) => w.no_connection.to_owned(),
        Some(Failure::DownloadDisk) => w.step_failed.to_owned(),
        Some(Failure::Signature) => w.not_signed.to_owned(),
        _ if at > 0 => wv.total.map(|b| text::size(lang, b)).unwrap_or_default(),
        _ => text::of_size(lang, wv.got, wv.total),
    };
    let install_right = match state(1) {
        StepState::Waiting => w.usually.to_owned(),
        StepState::Active => text::elapsed(lang, p.elapsed),
        StepState::Done => wv
            .installed_in
            .map(|s| text::done_in(lang, s))
            .unwrap_or_default(),
        StepState::Failed => w.step_failed.to_owned(),
    };
    let files_right = if state(2) == StepState::Active {
        p.value
            .map(|v| text::percent(lang, v, None))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let rows = [
        (w.step_download, download_right),
        (w.step_install, install_right),
        (w.step_files, files_right),
        (w.step_open, String::new()),
    ];
    for (i, (label, right)) in rows.iter().enumerate() {
        step(o, y, i as u8 + 1, label, state(i), right);
        y += ROW;
    }
    y += 10.0;
    // The note under the steps.
    let note: Option<(Vec<Span>, Tone)> = match failure {
        Some(Failure::Download(kept)) => {
            let mut spans = vec![Span::bold(w.offline_bold), Span::plain(w.offline_rest)];
            if kept > 0 {
                spans.push(Span::plain(text::kept(lang, kept)));
            }
            Some((spans, Tone::Danger))
        }
        Some(Failure::DownloadDisk) => Some((vec![Span::plain(w.disk_full)], Tone::Danger)),
        Some(Failure::Signature) => Some((vec![Span::plain(w.signature_text)], Tone::Danger)),
        Some(Failure::WebView(code)) => Some((
            vec![Span::plain(text::webview_failed(lang, code))],
            Tone::Danger,
        )),
        Some(_) => None,
        None => match p.phase {
            Phase::Download => Some((vec![Span::plain(w.webview_what)], Tone::Info)),
            Phase::WebView if p.elapsed >= SLOW_AFTER_SECS => Some((
                vec![Span::bold(w.slow_bold), Span::plain(w.slow_rest)],
                Tone::Warn,
            )),
            Phase::WebView => Some((vec![Span::plain(w.install_note)], Tone::Info)),
            Phase::Files if !p.found.is_empty() => Some((text::found(lang, &p.found), Tone::Info)),
            Phase::Files => None,
        },
    };
    if let Some((spans, tone)) = note
        && y + o.panel_h(&spans) <= CONTENT_BOTTOM
    {
        o.panel_in(y, spans, tone);
    }
    o.rule();
    match failure {
        Some(_) => {
            o.quiet(X + 8.0, BUTTON_Y, Icon::External, w.manual, Action::Manual);
            o.footer_right(&[
                (w.close, Action::Close, false),
                (w.retry, Action::Retry, true),
            ]);
        }
        None if p.cancellable => o.footer_right(&[(w.cancel, Action::Cancel, false)]),
        None => o.footer_right(&[(w.minimize, Action::Minimize, false)]),
    }
}

/// Microsoft's installer is slower than usual from here.
const SLOW_AFTER_SECS: u64 = crate::webview::SLOW_AFTER.as_secs();

fn problem_text(lang: Lang, p: Problem, data: bool) -> &'static str {
    let w = lang.words();
    match p {
        Problem::Path(p) => text::problem(lang, p),
        Problem::NotEmpty if data => w.data_not_empty,
        Problem::NotEmpty => w.program_not_empty,
        Problem::AlreadyThere if data => w.data_already_there,
        Problem::AlreadyThere => w.program_kept,
        Problem::Overlap => w.overlap,
        Problem::AdminDeclined => w.admin_declined,
    }
}

fn header(o: &mut Out) {
    let t = o.m.theme;
    let lang = o.m.lang;
    o.push(Rect::new(SIDE, 15.0, 28.0, 28.0), Kind::Logo, None, 0.0);
    o.line(
        SIDE + 38.0,
        10.0,
        200.0,
        "Fenek",
        Font::new(16.0, Weight::Bold),
        t.text,
        Align::Start,
    );
    o.line(
        SIDE + 38.0,
        31.0,
        200.0,
        "Launcher",
        Font::new(13.0, Weight::Regular),
        t.muted,
        Align::Start,
    );

    // As on the site: the mark of letters, the language's own name and an arrow that
    // turns up while the list is open.
    let font = Font::new(14.0, Weight::Regular);
    let widest = text::langs()
        .iter()
        .map(|l| o.measure.width(&[Span::plain(l.name())], font))
        .fold(0.0, f32::max);
    let w = (widest + 76.0).ceil();
    let rect = Rect::new(WIDTH - SIDE - w, 12.0, w, 34.0);
    let open = o.m.picker.is_some();
    let (hover, pressed) = o.state(Action::Language);
    let fill = if hover || pressed || open {
        t.hover
    } else {
        t.surface
    };
    o.push(
        rect,
        Kind::Box {
            fill: Some(fill),
            stroke: Some(if open { t.border_strong } else { t.border }),
            radius: 8.0,
        },
        Some(Action::Language),
        8.0,
    );
    o.push(
        Rect::new(rect.x + 12.0, rect.y + 9.0, 16.0, 16.0),
        Kind::Icon {
            icon: Icon::Letters,
            color: t.text,
        },
        None,
        0.0,
    );
    o.line(
        rect.x + 36.0,
        rect.y + (34.0 - font.line()) / 2.0,
        widest + 4.0,
        lang.name(),
        font,
        t.text,
        Align::Start,
    );
    o.push(
        Rect::new(rect.right() - 28.0, rect.y + 9.0, 16.0, 16.0),
        Kind::Icon {
            icon: if open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            },
            color: t.text,
        },
        None,
        0.0,
    );
}

/// A soft shadow under a raised panel, as `--shadow-raised` (src/styles/tokens.css):
/// rings of thin shade that add up towards its edge.
fn shadow(o: &mut Out, r: Rect) {
    let t = o.m.theme;
    let (shade, alpha) = if t.dark {
        (0x000000, [26, 20, 14, 8])
    } else {
        (0x15231c, [10, 8, 6, 4])
    };
    for (i, a) in alpha.iter().enumerate() {
        let k = 2.0 * (i + 1) as f32;
        o.fill(
            Rect::new(r.x - k, r.y - k + 4.0, r.w + 2.0 * k, r.h + 2.0 * k),
            Color(shade, *a),
            12.0 + k,
        );
    }
}

/// The open language list (`picker`): over the screen, under the language button.
fn language_list(o: &mut Out, p: &Picker) {
    let t = o.m.theme;
    let ui = o.m.lang;
    let w = ui.words();
    let shown = p.shown(ui);
    let n = shown.len();
    let panel = picker::panel(n);
    shadow(o, panel);
    o.push(
        panel,
        Kind::Box {
            fill: Some(t.surface),
            stroke: Some(t.border),
            radius: 12.0,
        },
        None,
        0.0,
    );

    // The search field, which has the keys while the list is open: a ring of two
    // pixels in the accent, as a field with the focus.
    let f = picker::SEARCH;
    o.push(
        f,
        Kind::Box {
            fill: Some(t.surface),
            stroke: Some(t.accent),
            radius: 8.0,
        },
        Some(Action::LanguageSearch),
        8.0,
    );
    o.push(
        f.inset(1.0),
        Kind::Box {
            fill: None,
            stroke: Some(t.accent),
            radius: 7.0,
        },
        None,
        0.0,
    );
    o.push(
        Rect::new(f.x + 12.0, f.y + 12.0, 16.0, 16.0),
        Kind::Icon {
            icon: Icon::Search,
            color: t.muted,
        },
        None,
        0.0,
    );
    let font = Font::new(14.0, Weight::Regular);
    let tx = f.x + 38.0;
    let tw = f.w - 50.0;
    let ty = f.y + (f.h - font.line()) / 2.0;
    if p.query.is_empty() {
        o.line(tx, ty, tw, w.lang_search, font, t.muted, Align::Start);
    } else {
        o.line(tx, ty, tw, &p.query, font, t.text, Align::Start);
    }
    if p.caret {
        let typed = if p.query.is_empty() {
            0.0
        } else {
            o.measure.width(&[Span::plain(p.query.as_str())], font)
        };
        o.fill(
            Rect::new(tx + typed.min(tw) + 1.0, ty + 1.0, 1.0, font.line() - 2.0),
            t.text,
            0.0,
        );
    }

    // The languages, three to a row, seen only inside the list's place.
    let grid = picker::grid(n);
    if shown.is_empty() {
        o.line(
            grid.x + 10.0,
            grid.y + 10.0,
            grid.w - 20.0,
            w.lang_none,
            font,
            t.muted,
            Align::Start,
        );
    }
    o.clip = Some(grid);
    let name_font = Font::new(14.0, Weight::Semibold);
    let small = Font::new(12.0, Weight::Regular);
    for (i, &l) in shown.iter().enumerate() {
        let c = picker::cell(i, p.scroll);
        if c.bottom() <= grid.y || c.y >= grid.bottom() {
            continue;
        }
        let action = Action::PickLanguage(l.index());
        let current = l == ui;
        let (hover, pressed) = o.state(action);
        let lit = current || hover || pressed || p.active == Some(i);
        o.push(
            c,
            Kind::Box {
                fill: lit.then_some(t.hover),
                stroke: None,
                radius: 8.0,
            },
            Some(action),
            8.0,
        );
        let inner = c.w - 20.0 - 24.0;
        // Each name in the font that draws its own letters whole.
        o.push(
            Rect::new(c.x + 10.0, c.y + 6.0, inner, name_font.line()),
            Kind::Text {
                spans: vec![Span::plain(l.name())],
                font: name_font,
                color: if current { t.accent_text } else { t.text },
                link: t.accent_text,
                align: Align::Start,
                wrap: false,
                own: Some(crate::fonts::covers(l.name())),
            },
            None,
            0.0,
        );
        let local = Font::new(
            12.0,
            if current {
                Weight::Semibold
            } else {
                Weight::Regular
            },
        );
        o.line(
            c.x + 10.0,
            c.y + 6.0 + name_font.line(),
            inner,
            l.name_in(ui),
            local,
            t.muted,
            Align::Start,
        );
        if current {
            o.push(
                Rect::new(c.right() - 28.0, c.y + (c.h - 16.0) / 2.0, 16.0, 16.0),
                Kind::Icon {
                    icon: Icon::Check,
                    color: t.accent_text,
                },
                None,
                0.0,
            );
        }
    }
    o.clip = None;
    if let Some(th) = picker::thumb(n, p.scroll) {
        o.fill(th, t.border_strong, 2.0);
    }

    // Under the list: how many languages there are and how to add one.
    let y = picker::foot_y(n);
    o.fill(Rect::new(f.x, y, f.w, 1.0), t.border, 0.0);
    let fy = y + 13.0;
    let count = text::lang_count(ui, text::langs().len());
    let help = w.lang_help;
    let hw = (o.measure.width(&[Span::plain(help)], small).ceil() + 4.0).min(f.w / 2.0);
    o.line(
        f.x + 8.0,
        fy,
        f.w - hw - 48.0,
        &count,
        small,
        t.muted,
        Align::Start,
    );
    let hx = f.right() - 8.0 - 18.0 - hw;
    o.push(
        Rect::new(hx, fy, hw, small.line()),
        Kind::Text {
            spans: vec![Span::link(help, Action::HelpTranslate)],
            font: small,
            color: t.muted,
            link: t.accent_text,
            align: Align::End,
            wrap: false,
            own: None,
        },
        None,
        0.0,
    );
    o.push(
        Rect::new(f.right() - 8.0 - 14.0, fy + 1.0, 14.0, 14.0),
        Kind::Icon {
            icon: Icon::External,
            color: t.accent_text,
        },
        None,
        0.0,
    );
}

fn legal(o: &mut Out) {
    let t = o.m.theme;
    let spans = text::legal(o.m.lang, o.m.install_word());
    let font = Font::new(13.0, Weight::Regular);
    // One line in the space under the card, or two if it must wrap.
    let room = HEIGHT - CARD.bottom() - 4.0;
    let h = o.measure.height(&spans, font, CARD.w).max(font.line());
    let y = (CARD.bottom() + (room - h) / 2.0).round();
    o.text(
        Rect::new(SIDE, y, CARD.w, h),
        spans,
        font,
        t.muted,
        Align::Center,
    );
}

/// A title, a lead and a notice, together in the middle of the card.
fn lead_block(
    o: &mut Out,
    title: &str,
    lead: Option<&str>,
    notice: Option<(Vec<Span>, Tone)>,
    art: Option<Scene>,
) {
    let t = o.m.theme;
    let tf = Font::new(28.0, Weight::Bold);
    let lf = Font::new(16.0, Weight::Regular);
    let th = o
        .measure
        .height(&[Span::plain(title)], tf, CW)
        .max(tf.line());
    let lh = lead.map_or(0.0, |lead| {
        o.measure
            .height(&[Span::plain(lead)], lf, CW)
            .max(lf.line())
            + 10.0
    });
    let ph = notice.as_ref().map_or(0.0, |(s, _)| o.panel_h(s) + 20.0);
    let block = th + lh + ph;
    let above = art.and_then(|scene| o.picture_above(scene, block, ART_H));
    let mut y = above.unwrap_or_else(|| {
        (TOP + (CONTENT_BOTTOM - TOP - block) / 2.0)
            .max(TOP)
            .round()
    });
    y += o.text(
        Rect::new(X, y, CW, th),
        vec![Span::plain(title)],
        tf,
        t.text,
        Align::Start,
    );
    if let Some(lead) = lead {
        y += 10.0;
        y += o.text(
            Rect::new(X, y, CW, lh - 10.0),
            vec![Span::plain(lead)],
            lf,
            t.muted,
            Align::Start,
        );
    }
    if let Some((spans, tone)) = notice {
        o.panel_in(y + 20.0, spans, tone);
    }
}

fn main_screen(o: &mut Out) {
    let lang = o.m.lang;
    let w = lang.words();
    let mut p = o.m.present.clone();
    p.version = p.version.as_deref().map(text::version);
    let ours = text::version(version::OURS);
    let standing = if o.m.update { Some(p.standing) } else { None };
    let (title, lead) = match standing {
        Some(Standing::Older) => (
            text::update_title(lang, &ours),
            text::update_lead(lang, p.version.as_deref()),
        ),
        Some(Standing::Same) => (
            text::same_title(lang, p.version.as_deref().unwrap_or(&ours)),
            w.same_lead.to_owned(),
        ),
        Some(Standing::Newer) => (
            text::newer_title(lang, p.version.as_deref()),
            text::newer_lead(lang, &ours),
        ),
        // The game look names the game the player came for (`look.rs`).
        None => match o.m.look.as_ref().map(|l| l.version.as_deref()) {
            Some(Some(v)) => (text::game_title(lang, v), text::game_lead(lang, v)),
            Some(None) => (w.game_title_any.to_owned(), w.lead.to_owned()),
            None if o.m.webview_missing => (w.title_webview.to_owned(), w.lead.to_owned()),
            None => (w.title.to_owned(), w.lead.to_owned()),
        },
    };
    let notice = match standing {
        None if o.m.webview_missing => Some((
            vec![Span::bold(w.webview_bold), Span::plain(w.webview_rest)],
            Tone::Info,
        )),
        // The note holds only while the games go where it says.
        None => o.m.space.filter(|_| !o.m.portable).map(|note| {
            let ((bold, rest), tone) = match note {
                SpaceNote::Roomier { from, to } => (text::roomier(lang, from, to), Tone::Info),
                SpaceNote::Low { drive, free } => (text::low(lang, drive, free), Tone::Warn),
            };
            (vec![Span::bold(bold), Span::plain(rest)], tone)
        }),
        Some(Standing::Newer) => None,
        Some(standing) => {
            let again = standing == Standing::Same;
            if p.waiting {
                Some((
                    vec![Span::bold(w.waiting_bold), Span::plain(w.waiting_rest)],
                    Tone::Warn,
                ))
            } else if p.game {
                Some((
                    vec![Span::bold(w.game_bold), Span::plain(w.game_rest)],
                    Tone::Warn,
                ))
            } else if p.open {
                let rest = if again {
                    w.open_rest_again
                } else {
                    w.open_rest_update
                };
                Some((vec![Span::bold(w.open_bold), Span::plain(rest)], Tone::Info))
            } else {
                None
            }
        }
    };
    lead_block(o, &title, Some(&lead), notice, Some(Scene::Idle));
    o.rule();
    if standing == Some(Standing::Newer) {
        o.footer_right(&[(w.open, Action::OpenInstalled, true)]);
        return;
    }
    // A reinstall keeps the folders and the choices: no settings beside its two
    // buttons.
    if standing != Some(Standing::Same) {
        o.quiet(
            X + 8.0,
            BUTTON_Y,
            Icon::Sliders,
            w.settings,
            Action::Settings,
        );
    }
    let install = o.m.install_word();
    // While it waits for the game, "Cancel" stops waiting.
    match (standing == Some(Standing::Same), p.waiting) {
        (true, false) => o.footer_right(&[
            (install, Action::Install, false),
            (w.open, Action::OpenInstalled, true),
        ]),
        (true, true) => o.footer_right(&[
            (w.cancel, Action::Cancel, false),
            (w.open, Action::OpenInstalled, true),
        ]),
        (false, false) => o.footer_right(&[(install, Action::Install, true)]),
        (false, true) => o.footer_right_in(&[
            (w.cancel, Action::Cancel, false, true),
            (install, Action::Install, true, false),
        ]),
    }
    // Once it was pressed, the line about pressing it is said.
    if !p.waiting {
        legal(o);
    }
}

/// Windows before 10: what it is and why the launcher cannot go on it.
fn old_screen(o: &mut Out, name: Option<&str>) {
    let lang = o.m.lang;
    let w = lang.words();
    let lead = name.map(|name| text::old_lead(lang, name));
    lead_block(
        o,
        w.old_title,
        lead.as_deref(),
        Some((vec![Span::plain(w.old_note)], Tone::Warn)),
        None,
    );
    o.rule();
    o.footer_right(&[(w.close, Action::Close, true)]);
}

fn folder(
    o: &mut Out,
    y: f32,
    label: &str,
    f: &Folder,
    hint: &str,
    change: Option<Action>,
    data: bool,
) -> f32 {
    let t = o.m.theme;
    let lang = o.m.lang;
    let mut y = y;
    y += o.line(
        X,
        y,
        CW,
        label,
        Font::new(15.0, Weight::Semibold),
        t.text,
        Align::Start,
    ) + 6.0;
    let bf = Font::new(14.0, Weight::Semibold);
    let bw = change.map_or(0.0, |_| {
        o.button_w(o.m.lang.words().change, bf, 96.0) - 16.0
    });
    let fw = if change.is_some() { CW - bw - 8.0 } else { CW };
    let field = Rect::new(X, y, fw, 36.0);
    let stroke = if f.problem.is_some() {
        t.danger_text
    } else {
        t.border
    };
    o.push(
        field,
        Kind::Box {
            fill: Some(t.surface),
            stroke: Some(stroke),
            radius: 8.0,
        },
        None,
        0.0,
    );
    // A path reads left to right in every language, on one line.
    o.push(
        Rect::new(field.x + 12.0, y + (36.0 - 20.0) / 2.0, fw - 24.0, 20.0),
        Kind::Text {
            spans: vec![Span::plain(format!("\u{202a}{}\u{202c}", f.path))],
            font: Font::new(14.0, Weight::Regular),
            color: t.text,
            link: t.accent_text,
            align: Align::Start,
            wrap: false,
            own: None,
        },
        None,
        0.0,
    );
    if let Some(action) = change {
        o.button(
            Rect::new(X + CW - bw, y, bw, 36.0),
            lang.words().change,
            action,
            false,
            bf,
        );
    }
    y += 36.0 + 5.0;
    let hf = Font::new(13.0, Weight::Regular);
    let risk = f.risk.and_then(|r| text::place_risk(lang, r));
    let (words, color) = match (f.problem, risk) {
        (Some(p), _) => (problem_text(lang, p, data).to_owned(), t.danger_text),
        (None, Some(risk)) => (risk, t.warn_text),
        (None, None) if f.admin => (lang.words().admin_hint.to_owned(), t.muted),
        (None, None) => {
            // Free space matters only where the player chooses.
            let free = f
                .free
                .filter(|_| change.is_some())
                .map(|(d, b)| text::free(lang, d, b))
                .unwrap_or_default();
            let joined = [hint, free.as_str()]
                .iter()
                .filter(|s| !s.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(" ");
            (joined, t.muted)
        }
    };
    if !words.is_empty() {
        y += o.text(
            Rect::new(X, y, CW, 18.0),
            vec![Span::plain(words)],
            hf,
            color,
            Align::Start,
        );
    }
    y
}

fn check_row(o: &mut Out, y: f32, label: &str, on: bool, action: Action, toggle: bool) -> f32 {
    check_at(o, X, y, label, on, action, toggle)
}

/// The width a check row takes from its left edge.
fn check_w(o: &Out, label: &str, toggle: bool) -> f32 {
    let font = Font::new(15.0, Weight::Regular);
    let tw = o.measure.width(&[Span::plain(label)], font).ceil();
    let cw = if toggle { 36.0 } else { 18.0 };
    cw + 10.0 + tw + 12.0
}

/// A check row at `x`; its height.
fn check_at(
    o: &mut Out,
    x: f32,
    y: f32,
    label: &str,
    on: bool,
    action: Action,
    toggle: bool,
) -> f32 {
    let t = o.m.theme;
    let font = Font::new(15.0, Weight::Regular);
    let tw = o.measure.width(&[Span::plain(label)], font).ceil();
    let (cw, ch) = if toggle { (36.0, 20.0) } else { (18.0, 18.0) };
    let row = 24.0;
    let (hover, _) = o.state(action);
    let fill = hover.then_some(t.hover);
    o.push(
        Rect::new(x - 6.0, y - 4.0, cw + 10.0 + tw + 18.0, row + 8.0),
        Kind::Box {
            fill,
            stroke: None,
            radius: 8.0,
        },
        Some(action),
        8.0,
    );
    let kind = if toggle {
        Kind::Toggle { on }
    } else {
        Kind::Checkbox { on }
    };
    o.push(Rect::new(x, y + (row - ch) / 2.0, cw, ch), kind, None, 0.0);
    o.line(
        x + cw + 10.0,
        y + (row - font.line()) / 2.0,
        (tw + 24.0).min(X + CW - x - cw - 10.0),
        label,
        font,
        t.text,
        Align::Start,
    );
    row
}

fn settings_screen(o: &mut Out) {
    fitted(o, settings_parts);
}

/// A screen drawn with its gaps; where a language's longer words would run into the
/// buttons, drawn again with smaller gaps between its parts.
fn fitted(o: &mut Out, draw: fn(&mut Out, f32)) {
    let start = o.items.len();
    for gap in [1.0, 0.25, 0.0] {
        o.items.truncate(start);
        draw(o, gap);
        let over = o.items[start..].iter().any(|i| {
            matches!(i.kind, Kind::Text { .. })
                && i.rect.y > CARD.y
                && i.rect.y < BUTTON_Y
                && i.rect.bottom() > RULE_Y
        });
        if !over {
            break;
        }
    }
}

fn settings_parts(o: &mut Out, gap: f32) {
    let t = o.m.theme;
    let w = o.m.lang.words();
    let m = o.m;
    let mut y = TOP;
    y += o.line(
        X,
        y,
        CW,
        w.settings,
        Font::new(22.0, Weight::Bold),
        t.text,
        Align::Start,
    ) + 12.0 * gap;
    // Portable: the games go into the program's folder, which says where.
    let (data_change, data_hint) = if m.portable {
        (None, w.portable_hint)
    } else {
        ((!m.update).then_some(Action::ChangeData), w.games_hint)
    };
    y = folder(o, y, w.games, &m.data, data_hint, data_change, true) + 14.0 * gap;
    let (program_change, program_hint) = if m.update {
        (None, w.program_kept)
    } else {
        (Some(Action::ChangeProgram), "")
    };
    y = folder(
        o,
        y,
        w.program,
        &m.program,
        program_hint,
        program_change,
        false,
    ) + 16.0 * gap;
    y += check_row(o, y, w.stats, m.stats, Action::ToggleStats, true) + 2.0;
    let hint = vec![
        Span::plain(w.stats_hint),
        Span::link(w.stats_info, Action::StatsInfo),
    ];
    y += o.text(
        Rect::new(X, y, CW, 18.0),
        hint,
        Font::new(13.0, Weight::Regular),
        t.muted,
        Align::Start,
    ) + 12.0 * gap;
    let row = check_row(o, y, w.desktop, m.desktop, Action::ToggleDesktop, false);
    // Chosen only on a first install: an installed launcher changes them in its
    // settings (Settings → General → data folder; start with the system).
    if !m.update {
        // Two choices a line: the portable one beside the desktop icon, or where a
        // language's words are long beside the start with Windows, else on a line of
        // its own.
        let fits = |first: &str| {
            let x = X + check_w(o, first, false) + 24.0;
            (x + check_w(o, w.portable, false) <= X + CW).then_some(x)
        };
        let second = y + row + 10.0;
        let (portable, autostart_y) = match (fits(w.desktop), fits(w.autostart)) {
            (Some(x), _) => ((x, y), second),
            (None, Some(x)) => ((x, second), second),
            (None, None) => ((X, second), second + row + 10.0),
        };
        check_at(
            o,
            portable.0,
            portable.1,
            w.portable,
            m.portable,
            Action::TogglePortable,
            false,
        );
        check_row(
            o,
            autostart_y,
            w.autostart,
            m.autostart,
            Action::ToggleAutostart,
            false,
        );
    }
    o.rule();
    o.quiet(X + 8.0, BUTTON_Y, Icon::Back, w.back, Action::Back);
    o.footer_right(&[(m.install_word(), Action::Install, true)]);
    legal(o);
}

fn working_screen(o: &mut Out) {
    if o.m.progress.webview.is_some() {
        steps_screen(o, None);
        return;
    }
    let t = o.m.theme;
    let lang = o.m.lang;
    let w = lang.words();
    let p = &o.m.progress;
    let version = o.m.look.as_ref().map(|l| l.version.as_deref());
    let title = match version {
        _ if o.m.update => w.working_update.to_owned(),
        Some(Some(v)) => text::game_working(lang, v),
        Some(None) => w.game_working_any.to_owned(),
        None => w.working.to_owned(),
    };
    let next = match version {
        Some(Some(v)) => text::game_next(lang, v),
        _ => w.next.to_owned(),
    };
    let tf = Font::new(22.0, Weight::Bold);
    let sf = Font::new(14.0, Weight::Regular);
    let below: Option<(Vec<Span>, bool)> = match p.phase {
        Phase::WebView | Phase::Download => Some((vec![Span::plain(w.webview_note)], true)),
        Phase::Files if !p.found.is_empty() => Some((text::found(lang, &p.found), true)),
        Phase::Files => Some((vec![Span::plain(next)], false)),
    };
    let below_h = below.as_ref().map_or(0.0, |(s, panel)| {
        if *panel {
            o.measure
                .height(s, Font::new(15.0, Weight::Regular), CW - 64.0)
                + 28.0
        } else {
            Font::new(15.0, Weight::Regular).line()
        }
    });
    let words = tf.line() + 16.0 + 6.0 + 10.0 + sf.line() + 24.0 + below_h;
    let cx = (WIDTH - COLUMN) / 2.0;
    // The game look's picture takes the logo's place.
    let mut y = match o.picture_above(Scene::Build, words, WORK_ART_H) {
        Some(y) => y,
        None => {
            let block = 48.0 + 16.0 + words;
            let y = (TOP + (CONTENT_BOTTOM - TOP - block) / 2.0)
                .max(TOP)
                .round();
            o.push(
                Rect::new((WIDTH - 48.0) / 2.0, y, 48.0, 48.0),
                Kind::Logo,
                None,
                0.0,
            );
            y + 48.0 + 16.0
        }
    };
    y += o.line(X, y, CW, &title, tf, t.text, Align::Center) + 16.0;
    let track = if t.dark { t.border_strong } else { t.border };
    o.push(
        Rect::new(cx, y, COLUMN, super::BAR_HEIGHT),
        Kind::Progress {
            value: p.value,
            track,
            fill: t.accent,
            phase: p.band,
        },
        None,
        0.0,
    );
    y += super::BAR_HEIGHT + 10.0;
    let (status, right) = match p.phase {
        Phase::WebView | Phase::Download => (w.phase_webview, text::elapsed(lang, p.elapsed)),
        Phase::Files => (
            w.phase_files,
            p.value
                .map(|v| text::percent(lang, v, p.eta))
                .unwrap_or_default(),
        ),
    };
    let rw = o.measure.width(&[Span::plain(right.as_str())], sf).ceil() + 2.0;
    o.line(cx, y, COLUMN - rw - 12.0, status, sf, t.muted, Align::Start);
    o.line(cx + COLUMN - rw, y, rw, &right, sf, t.muted, Align::End);
    y += sf.line() + 24.0;
    match below {
        Some((spans, true)) => {
            o.panel(y, spans, false);
        }
        Some((spans, false)) => {
            o.text(
                Rect::new(X, y, CW, 20.0),
                spans,
                Font::new(15.0, Weight::Regular),
                t.muted,
                Align::Center,
            );
        }
        None => {}
    }
    o.rule();
    if p.cancellable && p.phase == Phase::Files {
        o.footer_right(&[(w.cancel, Action::Cancel, false)]);
    } else {
        o.footer_right(&[(w.minimize, Action::Minimize, false)]);
    }
}

fn centered(o: &mut Out, title: &str, lead: &str, art: Option<Scene>) {
    let t = o.m.theme;
    let tf = Font::new(22.0, Weight::Bold);
    let lf = Font::new(16.0, Weight::Regular);
    let lh = o
        .measure
        .height(&[Span::plain(lead)], lf, CW)
        .max(lf.line());
    let words = tf.line() + 8.0 + lh;
    let above = art.and_then(|scene| o.picture_above(scene, words, WORK_ART_H));
    let mut y = match above {
        Some(y) => y,
        None => {
            let block = 48.0 + 16.0 + words;
            let y = (TOP + (CONTENT_BOTTOM - TOP - block) / 2.0)
                .max(TOP)
                .round();
            o.push(
                Rect::new((WIDTH - 48.0) / 2.0, y, 48.0, 48.0),
                Kind::Logo,
                None,
                0.0,
            );
            y + 48.0 + 16.0
        }
    };
    y += o.line(X, y, CW, title, tf, t.text, Align::Center) + 8.0;
    o.text(
        Rect::new(X, y, CW, lh),
        vec![Span::plain(lead)],
        lf,
        t.muted,
        Align::Center,
    );
}

fn failed_screen(o: &mut Out, failure: Failure) {
    if failure.of_webview() {
        steps_screen(o, Some(failure));
        return;
    }
    let t = o.m.theme;
    let w = o.m.lang.words();
    let removing = matches!(failure, Failure::Remove(_) | Failure::NotInstalled);
    let title = if removing {
        o.m.lang.un().failed_title
    } else {
        w.failed_title
    };
    let mut y = TOP;
    y += o.line(
        X,
        y,
        CW,
        title,
        Font::new(22.0, Weight::Bold),
        t.text,
        Align::Start,
    ) + 16.0;
    let message = match failure {
        Failure::Folder => vec![Span::plain(w.failed_folder)],
        Failure::Package(code) => vec![Span::plain(text::package_failed(o.m.lang, code))],
        Failure::NoPackage => vec![Span::plain(w.failed_no_package)],
        Failure::Choices => vec![Span::plain(w.failed_choices)],
        Failure::Remove(code) => vec![Span::plain(text::remove_failed(o.m.lang, code))],
        Failure::NotInstalled => vec![Span::plain(o.m.lang.un().not_installed)],
        // Shown with the steps above.
        Failure::Download(_) | Failure::DownloadDisk | Failure::Signature | Failure::WebView(_) => {
            Vec::new()
        }
    };
    y += o.panel(y, message, true);
    // "Tell us": what failed and this run's short log go to us (`report.rs`).
    let reports = !matches!(failure, Failure::NotInstalled);
    if reports {
        let note = match &o.m.told {
            Told::Sent(number) => Some((text::report_sent(o.m.lang, number), Tone::Done)),
            Told::Failed => Some((vec![Span::plain(w.report_failed)], Tone::Warn)),
            Told::Idle | Told::Sending => None,
        };
        if let Some((spans, tone)) = note {
            y += 12.0;
            y += o.panel_in(y, spans, tone);
        }
        match &o.m.told {
            Told::Sent(_) => o.quiet(
                X + 8.0,
                BUTTON_Y,
                Icon::External,
                w.discord,
                Action::Discord,
            ),
            Told::Sending => o.quiet_busy(X + 8.0, BUTTON_Y, Icon::Chat, o.m.lang.un().sending),
            Told::Idle | Told::Failed => {
                o.quiet(X + 8.0, BUTTON_Y, Icon::Chat, w.report, Action::Report);
            }
        }
    }
    o.picture_below(Scene::Oops, y);
    o.rule();
    if matches!(failure, Failure::NoPackage | Failure::NotInstalled) {
        o.footer_right(&[(w.close, Action::Close, false)]);
    } else {
        o.footer_right(&[
            (w.close, Action::Close, false),
            (w.retry, Action::Retry, true),
        ]);
    }
}

fn removal(o: &Out) -> Removal {
    o.m.removal.clone().unwrap_or_default()
}

/// "Uninstall Fenek Launcher?": what goes, the box for the games, mods and worlds,
/// and what a running game means.
fn remove_screen(o: &mut Out) {
    fitted(o, remove_parts);
}

fn remove_parts(o: &mut Out, gap: f32) {
    let t = o.m.theme;
    let lang = o.m.lang;
    let u = lang.un();
    let r = removal(o);
    let mut y = TOP;
    let tf = Font::new(28.0, Weight::Bold);
    y += o.text(
        Rect::new(X, y, CW, tf.line()),
        vec![Span::plain(u.title)],
        tf,
        t.text,
        Align::Start,
    ) + 10.0 * gap;
    y += o.text(
        Rect::new(X, y, CW, 20.0),
        vec![Span::plain(u.lead)],
        Font::new(16.0, Weight::Regular),
        t.muted,
        Align::Start,
    ) + 18.0 * gap;
    let hf = Font::new(14.0, Weight::Regular);
    if r.erasable {
        let label = text::everything(lang, r.scan.map(|s| s.bytes));
        y += check_row(o, y, &label, r.everything, Action::ToggleEverything, false) + 6.0;
        let under = if r.everything {
            vec![Span::plain(text::path(&r.data))]
        } else {
            vec![Span::plain(u.keep_hint)]
        };
        let ix = X + 28.0;
        if r.everything {
            // A path on one line, cut if it must be.
            y += o.line(
                ix,
                y,
                CW - 28.0,
                &text::path(&r.data),
                hf,
                t.muted,
                Align::Start,
            );
        } else {
            y += o.text(
                Rect::new(ix, y, CW - 28.0, 20.0),
                under,
                hf,
                t.muted,
                Align::Start,
            );
        }
        y += 18.0 * gap;
        if r.everything {
            y += o.panel(y, text::no_return(lang, r.scan), true) + 12.0 * gap;
        }
    }
    if r.game {
        let rest = if r.waiting {
            u.game_wait
        } else {
            u.game_before
        };
        o.panel_in(
            y,
            vec![Span::bold(u.game_bold), Span::plain(rest)],
            Tone::Warn,
        );
    }
    o.rule();
    if r.everything {
        o.quiet(
            X + 8.0,
            BUTTON_Y,
            Icon::Folder,
            u.open_folder,
            Action::OpenFolder,
        );
    }
    let w = lang.words();
    let label = if r.everything { u.remove_all } else { u.remove };
    let font = Font::new(16.0, Weight::Semibold);
    let rw = o.button_w(label, font, 140.0) + 40.0;
    let right = X + CW;
    o.danger_button(
        Rect::new(right - rw, BUTTON_Y, rw, BUTTON_H),
        label,
        Action::Remove,
        !r.waiting,
    );
    let cw = o.button_w(w.cancel, font, 112.0);
    o.button(
        Rect::new(right - rw - 12.0 - cw, BUTTON_Y, cw, BUTTON_H),
        w.cancel,
        Action::Cancel,
        false,
        font,
    );
}

fn removing_screen(o: &mut Out) {
    let t = o.m.theme;
    let lang = o.m.lang;
    let u = lang.un();
    let r = removal(o);
    let tf = Font::new(22.0, Weight::Bold);
    let sf = Font::new(14.0, Weight::Regular);
    let block = 48.0 + 16.0 + tf.line() + 16.0 + 6.0 + 10.0 + sf.line();
    let mut y = (TOP + (CONTENT_BOTTOM - TOP - block) / 2.0)
        .max(TOP)
        .round();
    let cx = (WIDTH - COLUMN) / 2.0;
    o.push(
        Rect::new((WIDTH - 48.0) / 2.0, y, 48.0, 48.0),
        Kind::Logo,
        None,
        0.0,
    );
    y += 48.0 + 16.0;
    y += o.line(X, y, CW, u.working, tf, t.text, Align::Center) + 16.0;
    let track = if t.dark { t.border_strong } else { t.border };
    o.push(
        Rect::new(cx, y, COLUMN, super::BAR_HEIGHT),
        Kind::Progress {
            value: None,
            track,
            fill: t.accent,
            phase: o.m.progress.band,
        },
        None,
        0.0,
    );
    y += super::BAR_HEIGHT + 10.0;
    let status = match r.phase {
        RemovePhase::Program => u.phase_program,
        RemovePhase::Data => u.phase_data,
        RemovePhase::Accounts => u.phase_accounts,
    };
    o.line(cx, y, COLUMN, status, sf, t.muted, Align::Center);
    o.rule();
    o.footer_right(&[(lang.words().minimize, Action::Minimize, false)]);
}

fn removed_screen(o: &mut Out) {
    let t = o.m.theme;
    let lang = o.m.lang;
    let u = lang.un();
    let r = removal(o);
    let mut y = TOP;
    let tf = Font::new(28.0, Weight::Bold);
    let badge = 40.0;
    o.push(
        Rect::new(X, y, badge, badge),
        Kind::Box {
            fill: Some(t.hover),
            stroke: None,
            radius: badge / 2.0,
        },
        None,
        0.0,
    );
    o.push(
        Rect::new(X + 10.0, y + 10.0, 20.0, 20.0),
        Kind::Icon {
            icon: Icon::Check,
            color: t.accent_text,
        },
        None,
        0.0,
    );
    o.line(
        X + badge + 14.0,
        y + (badge - tf.line()) / 2.0,
        CW - badge - 14.0,
        u.done_title,
        tf,
        t.text,
        Align::Start,
    );
    y += badge + 18.0;
    let note = text::removed(lang, r.everything, r.left, r.accounts_left, &r.data);
    if r.left || (r.everything && r.accounts_left) {
        y += o.panel_in(y, vec![Span::plain(note)], Tone::Warn);
    } else {
        y += o.text(
            Rect::new(X, y, CW, 20.0),
            vec![Span::plain(note)],
            Font::new(16.0, Weight::Regular),
            t.muted,
            Align::Start,
        );
    }
    for (stayed, words) in [
        (r.steam_open, u.steam_open),
        (r.game_accounts, u.game_accounts),
    ] {
        if stayed == 0 {
            continue;
        }
        y += 10.0;
        y += o.text(
            Rect::new(X, y, CW, 20.0),
            vec![Span::plain(words)],
            Font::new(16.0, Weight::Regular),
            t.muted,
            Align::Start,
        );
    }
    o.rule();
    let close = lang.words().close;
    // What stayed on the computer matters more than our question: with no room for both,
    // the question is left out.
    let asks = r.asks && (r.ask != crate::reason::Ask::Text || note_fits(o, y));
    if !asks {
        o.picture_below(Scene::Bye, y);
        o.footer_right(&[(close, Action::Close, true)]);
        return;
    }
    y += ASK_GAP;
    let small = Font::new(14.0, Weight::Regular);
    if r.feedback == Feedback::Sent {
        y += o.text(
            Rect::new(X, y, CW, 20.0),
            vec![Span::plain(u.sent)],
            Font::new(16.0, Weight::Semibold),
            t.accent_text,
            Align::Start,
        );
        o.picture_below(Scene::Bye, y);
        o.footer_right(&[(close, Action::Close, true)]);
        return;
    }
    y += o.text(
        Rect::new(X, y, CW, 20.0),
        vec![Span::bold(u.why[0]), Span::plain(u.why[1])],
        NOTE_FONT,
        t.text,
        Align::Start,
    ) + 8.0;
    if r.ask == crate::reason::Ask::Text {
        note_field(o, y, &r);
        return;
    }
    let col = CW / 2.0;
    let open = r.feedback != Feedback::Sending;
    for (i, label) in u.reasons.iter().enumerate() {
        let x = X + if i % 2 == 0 { 0.0 } else { col };
        let on = r.reason == Some(i as u8);
        // While it is sent, the choice stays as it is.
        let action = open.then_some(Action::Reason(i as u8));
        let h = o.radio(x, y, col - 4.0, label, on, action);
        if i % 2 == 1 {
            y += h + 6.0;
        }
    }
    y += 4.0;
    let (line, color) = if r.feedback == Feedback::Failed {
        (u.send_failed, t.danger_text)
    } else {
        (u.why_note, t.muted)
    };
    o.text(
        Rect::new(X, y, CW, 18.0),
        vec![Span::plain(line)],
        small,
        color,
        Align::Start,
    );
    let send = if open { u.send } else { u.sending };
    o.footer_right_in(&[
        (close, Action::Close, false, true),
        (send, Action::Send, true, open && r.reason.is_some()),
    ]);
}

/// The line under the answer's field as long as the language makes it, at least two lines.
fn note_line_h(o: &Out) -> f32 {
    let u = o.m.lang.un();
    let small = Font::new(14.0, Weight::Regular);
    [u.why_note_text, u.send_failed]
        .iter()
        .map(|l| o.measure.height(&[Span::plain(*l)], small, CW))
        .fold(2.0 * small.line(), f32::max)
}

/// The smallest answer field: two lines.
fn note_min_h() -> f32 {
    2.0 * NOTE_FONT.line() + 24.0
}

/// Whether the question in words fits between `y` and the rule over the buttons.
fn note_fits(o: &Out, y: f32) -> bool {
    let why = o.m.lang.un().why;
    let small = Font::new(14.0, Weight::Regular);
    let title = o
        .measure
        .height(&[Span::bold(why[0]), Span::plain(why[1])], NOTE_FONT, CW);
    let field = note_min_h() + 4.0 + small.line() + 12.0 + note_line_h(o);
    y + ASK_GAP + title + 8.0 + field <= RULE_Y
}

/// The answer in the player's own words: the field, its count, the line on what is sent
/// (or that sending failed), and "Close" and "Send".
fn note_field(o: &mut Out, mut y: f32, r: &Removal) {
    let t = o.m.theme;
    let lang = o.m.lang;
    let u = lang.un();
    let close = lang.words().close;
    let open = r.feedback != Feedback::Sending;
    let font = NOTE_FONT;
    let small = Font::new(14.0, Weight::Regular);
    let (line, color) = if r.feedback == Feedback::Failed {
        (u.send_failed, t.danger_text)
    } else {
        (u.why_note_text, t.muted)
    };
    let line_h = note_line_h(o);
    // The field shrinks on a screen that says more above it (a warning, Steam).
    let below = 4.0 + small.line() + 12.0 + line_h;
    let h = (CONTENT_BOTTOM - y - below).clamp(note_min_h(), NOTE_H);
    let field = Rect::new(X, y, CW, h);
    // The field has the keys while the answer can be changed: a ring of two pixels in
    // the accent, as a field with the focus.
    o.push(
        field,
        Kind::Box {
            fill: Some(t.surface),
            stroke: Some(if open { t.accent } else { t.border }),
            radius: 8.0,
        },
        open.then_some(Action::Note),
        8.0,
    );
    if open {
        o.push(
            field.inset(1.0),
            Kind::Box {
                fill: None,
                stroke: Some(t.accent),
                radius: 7.0,
            },
            None,
            0.0,
        );
    }
    let inner = Rect::new(X + 14.0, y + 12.0, CW - 28.0, h - 24.0);
    if r.note.is_empty() {
        o.text(
            inner,
            vec![Span::plain(u.note_placeholder)],
            font,
            t.muted,
            Align::Start,
        );
    }
    o.push(
        inner,
        Kind::Field {
            text: r.note.clone(),
            font,
            color: t.text,
            caret: (open && r.caret).then_some(t.text),
        },
        None,
        0.0,
    );
    y += h + 4.0;
    let count = format!("{} / {}", r.note.chars().count(), crate::report::MAX_NOTE);
    o.line(X, y, CW, &count, small, t.muted, Align::End);
    y += small.line() + 12.0;
    o.text(
        Rect::new(X, y, CW, line_h),
        vec![Span::plain(line)],
        small,
        color,
        Align::Start,
    );
    let send = if open { u.send } else { u.sending };
    let typed = !r.note.trim().is_empty();
    o.footer_right_in(&[
        (close, Action::Close, false, true),
        (send, Action::Send, true, open && typed),
    ]);
}

/// The open language list's panel as drawn (mirrored right to left): a screen reader reads
/// only what is in it then.
pub fn language_panel(m: &Model) -> Option<Rect> {
    let p = m.picker.as_ref()?;
    let r = picker::panel(p.shown(m.lang).len());
    Some(if m.lang.rtl() { r.mirrored(WIDTH) } else { r })
}

/// The picture of the window for `m`: card, header and the screen's own parts.
pub fn build(m: &Model, measure: &dyn Measure) -> Vec<Item> {
    let mut o = Out {
        items: Vec::new(),
        m,
        measure,
        clip: None,
    };
    let t = m.theme;
    o.push(
        CARD,
        Kind::Box {
            fill: Some(t.surface),
            stroke: Some(t.border),
            radius: 12.0,
        },
        None,
        0.0,
    );
    header(&mut o);
    let w = m.lang.words();
    match m.screen {
        Screen::Main => main_screen(&mut o),
        Screen::Settings => settings_screen(&mut o),
        Screen::Working => working_screen(&mut o),
        Screen::Opening => {
            centered(&mut o, w.opening_title, w.opening_lead, Some(Scene::Done));
        }
        Screen::NotOpened => {
            centered(&mut o, w.not_opened_title, w.not_opened, None);
            o.rule();
            o.footer_right(&[
                (w.close, Action::Close, false),
                (w.open_again, Action::OpenAgain, true),
            ]);
        }
        Screen::Failed(f) => failed_screen(&mut o, f),
        Screen::Remove => remove_screen(&mut o),
        Screen::Removing => removing_screen(&mut o),
        Screen::Removed => removed_screen(&mut o),
        Screen::OldWindows(name) => old_screen(&mut o, name),
    }
    if let Some(p) = &m.picker {
        // The open list alone takes presses: the screen under it waits, and what it
        // covers, whole or a text in part, is neither drawn nor read.
        let panel = picker::panel(p.shown(m.lang).len());
        o.items.retain(|it| match it.rect.intersect(&panel) {
            None => true,
            Some(part) => {
                part != it.rect && !matches!(it.kind, Kind::Text { .. } | Kind::Picture(_))
            }
        });
        for item in &mut o.items {
            if item.action.is_some_and(|a| !a.in_language_list()) {
                item.action = None;
            }
            if let Kind::Text { spans, .. } = &mut item.kind {
                for s in spans {
                    s.link = None;
                }
            }
        }
        language_list(&mut o, p);
    }
    if m.lang.rtl() {
        for item in &mut o.items {
            item.rect = item.rect.mirrored(WIDTH);
            item.clip = item.clip.map(|c| c.mirrored(WIDTH));
        }
    }
    o.items
}

/// Compact Workbench card shown on Windows while NSIS installs an update silently.
pub const UPDATING_WIDTH: f32 = 400.0;
pub const UPDATING_HEIGHT: f32 = 160.0;

/// Pure layout for `--updating`: Fenek logo, localized title, target version, and the
/// launcher's animated block progress bar.
pub fn updating_items(theme: &Theme, lang: Lang, version: &str, phase: f32) -> Vec<Item> {
    let w = lang.words();
    let pad = 24.0;
    let card = Rect::new(12.0, 12.0, UPDATING_WIDTH - 24.0, UPDATING_HEIGHT - 24.0);
    let inner_x = card.x + pad;
    let inner_w = card.w - 2.0 * pad;
    let logo_size = 40.0;
    let text_x = inner_x + logo_size + 14.0;
    let text_w = (inner_x + inner_w - text_x).max(120.0);
    let title_font = Font::new(17.0, Weight::Bold);
    let sub_font = Font::new(13.0, Weight::Regular);
    let top = card.y + 24.0;
    let bar_y = card.bottom() - 28.0;

    let mut items = vec![
        Item {
            rect: Rect::new(0.0, 0.0, UPDATING_WIDTH, UPDATING_HEIGHT),
            kind: Kind::Box {
                fill: Some(theme.bg),
                stroke: None,
                radius: 0.0,
            },
            action: None,
            radius: 0.0,
            clip: None,
        },
        Item {
            rect: card,
            kind: Kind::Box {
                fill: Some(theme.surface),
                stroke: Some(theme.border),
                radius: 12.0,
            },
            action: None,
            radius: 0.0,
            clip: None,
        },
        Item {
            rect: Rect::new(inner_x, top + 2.0, logo_size, logo_size),
            kind: Kind::Logo,
            action: None,
            radius: 0.0,
            clip: None,
        },
        Item {
            rect: Rect::new(text_x, top, text_w, title_font.line()),
            kind: Kind::Text {
                spans: vec![Span::plain(w.working_update)],
                font: title_font,
                color: theme.text,
                link: theme.accent_text,
                align: Align::Start,
                wrap: false,
                own: None,
            },
            action: None,
            radius: 0.0,
            clip: None,
        },
        Item {
            rect: Rect::new(
                text_x,
                top + title_font.line() + 2.0,
                text_w,
                sub_font.line(),
            ),
            kind: Kind::Text {
                spans: vec![Span::plain(format!("{version} · {}", w.opening_lead))],
                font: sub_font,
                color: theme.muted,
                link: theme.accent_text,
                align: Align::Start,
                wrap: false,
                own: None,
            },
            action: None,
            radius: 0.0,
            clip: None,
        },
        Item {
            rect: Rect::new(inner_x, bar_y, inner_w, super::BAR_HEIGHT),
            kind: Kind::Progress {
                value: None,
                track: theme.border_soft,
                fill: theme.accent,
                phase,
            },
            action: None,
            radius: 0.0,
            clip: None,
        },
    ];
    if lang.rtl() {
        for item in &mut items {
            item.rect = item.rect.mirrored(UPDATING_WIDTH);
            item.clip = item.clip.map(|c| c.mirrored(UPDATING_WIDTH));
        }
    }
    items
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::found::Launcher;
    use crate::ui::text::langs;
    use crate::ui::theme;

    /// Text measured as the renderer roughly would: words wrapped greedily, each
    /// character a fixed share of the size (wider in bold).
    pub struct Rough;

    /// A mark drawn over or under the letter before it (vowel signs and marks of
    /// other scripts, joiners): no width of its own.
    fn mark(c: char) -> bool {
        let c = u32::from(c);
        let indic = (0x0900..0x0e00).contains(&c)
            && matches!(c & 0x7f, 0x00..=0x03 | 0x3a..=0x4f | 0x51..=0x57 | 0x62..=0x63);
        indic
            || matches!(
                c,
                0x0300..=0x036f
                    | 0x064b..=0x065f
                    | 0x0670
                    | 0x0e31
                    | 0x0e34..=0x0e3a
                    | 0x0e47..=0x0e4e
                    | 0x0eb1
                    | 0x0eb4..=0x0ebc
                    | 0x0ec8..=0x0ece
                    | 0x102b..=0x103e
                    | 0x1056..=0x1059
                    | 0x17b4..=0x17d3
                    | 0x200b..=0x200f
            )
    }

    fn char_w(c: char, font: Font, bold: bool) -> f32 {
        if mark(c) {
            return 0.0;
        }
        let wide = matches!(u32::from(c), 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xff00..=0xff60);
        let k = if wide {
            1.0
        } else if c == ' ' {
            0.28
        } else if c.is_uppercase() {
            0.7
        } else {
            0.58
        };
        let heavy = bold || matches!(font.weight, Weight::Semibold | Weight::Bold);
        font.size * k * if heavy { 1.07 } else { 1.0 }
    }

    impl Measure for Rough {
        fn width(&self, spans: &[Span], font: Font) -> f32 {
            spans
                .iter()
                .flat_map(|s| s.text.chars().map(move |c| char_w(c, font, s.bold)))
                .sum()
        }

        fn height(&self, spans: &[Span], font: Font, width: f32) -> f32 {
            let text: String = spans.iter().map(|s| s.text.as_str()).collect();
            let mut lines = 1;
            let mut x = 0.0;
            for word in text.split(' ') {
                let ww: f32 = word.chars().map(|c| char_w(c, font, false)).sum();
                let space = char_w(' ', font, false);
                if x > 0.0 && x + space + ww > width {
                    lines += 1;
                    x = ww;
                } else {
                    x += if x > 0.0 { space + ww } else { ww };
                }
            }
            lines as f32 * font.line()
        }
    }

    pub fn sample(lang: Lang, dark: bool, screen: Screen) -> Model {
        Model {
            lang,
            theme: theme::theme(dark),
            screen,
            update: false,
            present: Present::default(),
            webview_missing: false,
            data: Folder {
                path: r"C:\Users\Alex\AppData\Local\FenekData".into(),
                free: Some(('C', 41 * 1024 * 1024 * 1024)),
                problem: None,
                admin: false,
                risk: None,
            },
            program: Folder {
                path: r"C:\Users\Alex\AppData\Local\Launcher".into(),
                free: Some(('C', 41 * 1024 * 1024 * 1024)),
                problem: None,
                admin: false,
                risk: None,
            },
            stats: true,
            desktop: true,
            portable: false,
            autostart: false,
            progress: Progress {
                value: Some(0.64),
                eta: Some(2),
                found: vec![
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
                        worlds: 4,
                    },
                ],
                ..Progress::default()
            },
            hover: None,
            pressed: None,
            removal: None,
            picker: None,
            space: None,
            told: Told::Idle,
            look: None,
        }
    }

    /// The uninstaller on `screen`.
    pub fn removal_sample(lang: Lang, dark: bool, screen: Screen, edit: fn(&mut Removal)) -> Model {
        let mut m = sample(lang, dark, screen);
        let mut r = Removal {
            data: r"C:\Users\Alex\AppData\Local\FenekData".into(),
            scan: Some(crate::remove::Scan {
                bytes: 13_314_398_618,
                worlds: 12,
                screenshots: 48,
                backups: 3,
            }),
            erasable: true,
            ..Removal::default()
        };
        edit(&mut r);
        m.removal = Some(r);
        m
    }

    /// The way with WebView2 at `phase`, or failed.
    pub fn webview_sample(lang: Lang, dark: bool, phase: Phase, failure: Option<Failure>) -> Model {
        let mut m = sample(lang, dark, failure.map_or(Screen::Working, Screen::Failed));
        m.webview_missing = true;
        m.progress.found.clear();
        m.progress.phase = phase;
        let after = phase != Phase::Download;
        m.progress.webview = Some(WebviewProgress {
            got: if after { 205 << 20 } else { 86 << 20 },
            total: Some(205 << 20),
            speed: Some((41 << 20) / 10),
            eta: Some(30),
            installed_in: (phase == Phase::Files).then_some(72),
        });
        m.progress.value = match phase {
            Phase::Download => Some(86.0 / 205.0),
            Phase::WebView => None,
            Phase::Files => Some(0.4),
        };
        m.progress.elapsed = 47;
        m.progress.band = 0.45;
        // Microsoft's installer cannot be stopped; the rest can.
        m.progress.cancellable = phase != Phase::WebView;
        m
    }

    /// Every screen in every language and theme, with the variants that change the
    /// layout most.
    /// The language list with `query` typed into its search.
    fn searched(lang: Lang, query: &str) -> Picker {
        let mut p = Picker::open(lang);
        for c in query.chars() {
            p.type_char(lang, c);
        }
        p
    }

    /// The samples also shown with the game the player came for (`look.rs`).
    const GAME_SAMPLES: [&str; 5] = [
        "main",
        "main-webview",
        "main-low",
        "working",
        "working-found",
    ];

    pub fn all_samples() -> Vec<(String, Model)> {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut out = Vec::new();
        for &lang in langs() {
            for dark in [false, true] {
                let screens: Vec<(&str, Model)> = vec![
                    ("main", sample(lang, dark, Screen::Main)),
                    (
                        "main-roomier",
                        Model {
                            space: Some(SpaceNote::Roomier {
                                from: ('C', 4 * GIB),
                                to: ('D', 380 * GIB),
                            }),
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-low",
                        Model {
                            space: Some(SpaceNote::Low {
                                drive: 'C',
                                free: 3 * GIB,
                            }),
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-webview",
                        Model {
                            webview_missing: true,
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-update",
                        Model {
                            update: true,
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-update-open",
                        Model {
                            update: true,
                            present: Present {
                                version: Some("0.0.9".into()),
                                open: true,
                                ..Present::default()
                            },
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-same-game",
                        Model {
                            update: true,
                            present: Present {
                                version: Some(version::OURS.into()),
                                standing: Standing::Same,
                                open: true,
                                game: true,
                                ..Present::default()
                            },
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-same-waiting",
                        Model {
                            update: true,
                            present: Present {
                                version: Some(version::OURS.into()),
                                standing: Standing::Same,
                                open: true,
                                game: true,
                                waiting: true,
                            },
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-update-waiting",
                        Model {
                            update: true,
                            present: Present {
                                version: Some("0.0.9".into()),
                                open: true,
                                game: true,
                                waiting: true,
                                ..Present::default()
                            },
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "main-newer",
                        Model {
                            update: true,
                            present: Present {
                                version: Some("10.20.30-beta.4".into()),
                                standing: Standing::Newer,
                                ..Present::default()
                            },
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "old-windows",
                        sample(lang, dark, Screen::OldWindows(Some("8.1"))),
                    ),
                    (
                        "old-windows-unknown",
                        sample(lang, dark, Screen::OldWindows(None)),
                    ),
                    ("settings", sample(lang, dark, Screen::Settings)),
                    ("settings-problems", {
                        let mut m = sample(lang, dark, Screen::Settings);
                        m.data.problem = Some(Problem::AlreadyThere);
                        m.program.problem = Some(Problem::Path(PathProblem::Network));
                        m
                    }),
                    ("settings-portable", {
                        let mut m = sample(lang, dark, Screen::Settings);
                        m.portable = true;
                        m.program.path = r"E:\Fenek Launcher".into();
                        m.data.path = r"E:\Fenek Launcher\launcher-data".into();
                        m
                    }),
                    ("settings-cloud", {
                        let mut m = sample(lang, dark, Screen::Settings);
                        m.data.path = r"D:\Dropbox\Minecraft".into();
                        m.data.risk = Some(data_place::Risk::Cloud(data_place::Cloud::Dropbox));
                        m
                    }),
                    ("settings-portable-cloud", {
                        let mut m = sample(lang, dark, Screen::Settings);
                        m.portable = true;
                        m.program.path = r"C:\Users\Alex\OneDrive\Documents\Fenek Launcher".into();
                        m.data.path =
                            r"C:\Users\Alex\OneDrive\Documents\Fenek Launcher\launcher-data".into();
                        m.data.risk = Some(data_place::Risk::Cloud(data_place::Cloud::OneDrive));
                        m
                    }),
                    ("settings-autostart", {
                        let mut m = sample(lang, dark, Screen::Settings);
                        m.autostart = true;
                        m
                    }),
                    ("settings-admin", {
                        let mut m = sample(lang, dark, Screen::Settings);
                        m.program.path = r"C:\Program Files\Fenek Launcher".into();
                        m.program.admin = true;
                        m
                    }),
                    ("settings-admin-declined", {
                        let mut m = sample(lang, dark, Screen::Settings);
                        m.program.path = r"C:\Program Files\Fenek Launcher".into();
                        m.program.admin = true;
                        m.program.problem = Some(Problem::AdminDeclined);
                        m
                    }),
                    ("main-admin", {
                        let mut m = sample(lang, dark, Screen::Main);
                        m.program.path = r"C:\Program Files\Fenek Launcher".into();
                        m.program.admin = true;
                        m
                    }),
                    (
                        "settings-update",
                        Model {
                            update: true,
                            ..sample(lang, dark, Screen::Settings)
                        },
                    ),
                    ("working-found", sample(lang, dark, Screen::Working)),
                    ("working", {
                        let mut m = sample(lang, dark, Screen::Working);
                        m.progress.found.clear();
                        m
                    }),
                    ("working-webview", {
                        let mut m = sample(lang, dark, Screen::Working);
                        m.progress.phase = Phase::WebView;
                        m.progress.value = None;
                        m.progress.elapsed = 47;
                        m
                    }),
                    (
                        "wv-download",
                        webview_sample(lang, dark, Phase::Download, None),
                    ),
                    (
                        "wv-install",
                        webview_sample(lang, dark, Phase::WebView, None),
                    ),
                    ("wv-slow", {
                        let mut m = webview_sample(lang, dark, Phase::WebView, None);
                        m.progress.elapsed = 312;
                        m
                    }),
                    ("wv-files", webview_sample(lang, dark, Phase::Files, None)),
                    (
                        "wv-offline",
                        webview_sample(
                            lang,
                            dark,
                            Phase::Download,
                            Some(Failure::Download(86 << 20)),
                        ),
                    ),
                    (
                        "wv-disk",
                        webview_sample(lang, dark, Phase::Download, Some(Failure::DownloadDisk)),
                    ),
                    (
                        "wv-signature",
                        webview_sample(lang, dark, Phase::Download, Some(Failure::Signature)),
                    ),
                    (
                        "wv-failed",
                        webview_sample(
                            lang,
                            dark,
                            Phase::WebView,
                            Some(Failure::WebView(Some(-2147219440))),
                        ),
                    ),
                    ("opening", sample(lang, dark, Screen::Opening)),
                    ("not-opened", sample(lang, dark, Screen::NotOpened)),
                    (
                        "failed",
                        sample(lang, dark, Screen::Failed(Failure::Package(Some(2)))),
                    ),
                    ("un", removal_sample(lang, dark, Screen::Remove, |_| {})),
                    (
                        "un-counting",
                        removal_sample(lang, dark, Screen::Remove, |r| r.scan = None),
                    ),
                    (
                        "un-all",
                        removal_sample(lang, dark, Screen::Remove, |r| r.everything = true),
                    ),
                    (
                        "un-all-long",
                        removal_sample(lang, dark, Screen::Remove, |r| {
                            r.everything = true;
                            r.data =
                                format!(r"D:\{}\Fenek Launcher", "Очень длинная папка ".repeat(8));
                        }),
                    ),
                    (
                        "un-game",
                        removal_sample(lang, dark, Screen::Remove, |r| r.game = true),
                    ),
                    (
                        "un-game-wait",
                        removal_sample(lang, dark, Screen::Remove, |r| {
                            r.game = true;
                            r.waiting = true;
                        }),
                    ),
                    (
                        "un-all-game",
                        removal_sample(lang, dark, Screen::Remove, |r| {
                            r.everything = true;
                            r.game = true;
                            r.waiting = true;
                        }),
                    ),
                    (
                        "un-nothing",
                        removal_sample(lang, dark, Screen::Remove, |r| r.erasable = false),
                    ),
                    (
                        "un-removing",
                        removal_sample(lang, dark, Screen::Removing, |r| {
                            r.phase = RemovePhase::Data;
                        }),
                    ),
                    (
                        "un-done",
                        removal_sample(lang, dark, Screen::Removed, |_| {}),
                    ),
                    (
                        "un-done-all",
                        removal_sample(lang, dark, Screen::Removed, |r| r.everything = true),
                    ),
                    (
                        "un-done-left",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.everything = true;
                            r.left = true;
                        }),
                    ),
                    (
                        "un-done-accounts-left",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.everything = true;
                            r.accounts_left = true;
                        }),
                    ),
                    (
                        "un-done-steam",
                        removal_sample(lang, dark, Screen::Removed, |r| r.steam_open = 2),
                    ),
                    (
                        "un-done-steam-ask",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.steam_open = 1;
                            r.asks = true;
                        }),
                    ),
                    (
                        "un-done-sandbox",
                        removal_sample(lang, dark, Screen::Removed, |r| r.game_accounts = 3),
                    ),
                    (
                        "un-done-stayed-ask",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.steam_open = 1;
                            r.game_accounts = 3;
                            r.asks = true;
                        }),
                    ),
                    (
                        "un-done-network",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.data = r"\\nas\games\Fenek".into();
                        }),
                    ),
                    (
                        "un-done-ask",
                        removal_sample(lang, dark, Screen::Removed, |r| r.asks = true),
                    ),
                    (
                        "un-done-picked",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.reason = Some(3);
                        }),
                    ),
                    (
                        "un-done-sending",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.reason = Some(0);
                            r.feedback = Feedback::Sending;
                        }),
                    ),
                    (
                        "un-done-sent",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.reason = Some(0);
                            r.feedback = Feedback::Sent;
                        }),
                    ),
                    (
                        "un-done-failed-send",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.reason = Some(5);
                            r.feedback = Feedback::Failed;
                        }),
                    ),
                    (
                        "un-done-typed",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.caret = true;
                            r.note = "Didn't find how to add shaders, and my friend plays in another launcher".into();
                        }),
                    ),
                    (
                        "un-done-typed-long",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.caret = true;
                            r.note = "word ".repeat(100).trim_end().into();
                        }),
                    ),
                    (
                        "un-done-typed-sending",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.note = "Runs slowly on my laptop".into();
                            r.feedback = Feedback::Sending;
                        }),
                    ),
                    (
                        "failed-telling",
                        Model {
                            told: Told::Sending,
                            ..sample(lang, dark, Screen::Failed(Failure::Package(Some(2))))
                        },
                    ),
                    (
                        "failed-told",
                        Model {
                            told: Told::Sent("3F2A-91C4".into()),
                            ..sample(lang, dark, Screen::Failed(Failure::Package(Some(2))))
                        },
                    ),
                    (
                        "failed-told-failed",
                        Model {
                            told: Told::Failed,
                            ..sample(lang, dark, Screen::Failed(Failure::Folder))
                        },
                    ),
                    (
                        "un-failed-told",
                        Model {
                            told: Told::Sent("3F2A-91C4".into()),
                            ..removal_sample(
                                lang,
                                dark,
                                Screen::Failed(Failure::Remove(Some(5))),
                                |_| {},
                            )
                        },
                    ),
                    (
                        "un-done-left-ask",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.asks = true;
                            r.everything = true;
                            r.left = true;
                        }),
                    ),
                    (
                        "un-failed",
                        removal_sample(
                            lang,
                            dark,
                            Screen::Failed(Failure::Remove(Some(2))),
                            |_| {},
                        ),
                    ),
                    (
                        "un-not-installed",
                        removal_sample(lang, dark, Screen::Failed(Failure::NotInstalled), |_| {}),
                    ),
                    (
                        "lang-open",
                        Model {
                            picker: Some(Picker::open(lang)),
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "lang-search",
                        Model {
                            picker: Some(searched(lang, "por")),
                            ..sample(lang, dark, Screen::Main)
                        },
                    ),
                    (
                        "lang-none",
                        Model {
                            picker: Some(searched(lang, "klingon")),
                            ..sample(lang, dark, Screen::Settings)
                        },
                    ),
                ];
                // The words for the game the player came for (`look.rs`).
                let game: Vec<(String, Model)> = screens
                    .iter()
                    .filter(|(name, _)| GAME_SAMPLES.contains(name))
                    .map(|(name, m)| {
                        let mut m = m.clone();
                        m.look = Some(Look {
                            version: (*name != "main-low").then(|| "1.21.4".to_owned()),
                        });
                        (format!("game-{name}"), m)
                    })
                    .collect();
                let screens = screens
                    .into_iter()
                    .map(|(name, m)| (name.to_owned(), m))
                    .chain(game);
                for (name, m) in screens {
                    out.push((
                        format!(
                            "{name}-{}-{}",
                            lang.tag(),
                            if dark { "dark" } else { "light" }
                        ),
                        m,
                    ));
                }
            }
        }
        out
    }

    /// The picture sits inside the content, clear of every word and control, on each
    /// screen that draws it.
    #[test]
    fn the_pictures_keep_clear_of_the_words() {
        let mut drawn = 0;
        for (name, m) in all_samples() {
            let items = build(&m, &Rough);
            let pictures: Vec<&Item> = items
                .iter()
                .filter(|i| matches!(i.kind, Kind::Picture(_)))
                .collect();
            for p in &pictures {
                drawn += 1;
                let r = p.rect;
                assert!(
                    r.y >= CARD.y && r.bottom() <= CONTENT_BOTTOM + 0.5,
                    "{name} {r:?}"
                );
                assert!(r.x >= CARD.x && r.right() <= CARD.right(), "{name} {r:?}");
                assert!(r.h >= MIN_ART && r.h <= ART_H, "{name} {r:?}");
                for other in &items {
                    let words = matches!(other.kind, Kind::Text { .. }) || other.action.is_some();
                    if words && !std::ptr::eq(other, *p) {
                        assert!(other.rect.intersect(&r).is_none(), "{name}: {other:?}");
                    }
                }
            }
        }
        assert!(drawn > 0);
    }

    #[test]
    fn the_portable_choice_sits_beside_the_desktop_icon_on_a_first_install() {
        for &lang in langs() {
            let mut m = sample(lang, false, Screen::Settings);
            m.portable = true;
            let items = build(&m, &Rough);
            let row = |a: Action| {
                items
                    .iter()
                    .find(|i| i.action == Some(a))
                    .map(|i| i.rect)
                    .unwrap()
            };
            let (desktop, portable) = (row(Action::ToggleDesktop), row(Action::TogglePortable));
            // Beside the desktop icon (mirrored right to left, apart either way round), or
            // where the words are long on the next line.
            let autostart = row(Action::ToggleAutostart);
            let apart = |a: Rect, b: Rect| a.right() < b.x || b.right() < a.x;
            assert!(
                desktop.y == portable.y && apart(desktop, portable)
                    || portable.y >= desktop.bottom()
                        && (portable.y != autostart.y || apart(autostart, portable)),
                "{lang:?}: beside or under"
            );
            assert!(
                portable.x >= CARD.x + 12.0 && portable.right() <= CARD.x + CARD.w - 12.0,
                "{lang:?}: inside the card"
            );
            // The games then go where the program goes, and are not chosen apart.
            assert!(!items.iter().any(|i| i.action == Some(Action::ChangeData)));
            m.update = true;
            m.portable = false;
            let items = build(&m, &Rough);
            assert!(
                !items
                    .iter()
                    .any(|i| i.action == Some(Action::TogglePortable))
            );
        }
    }

    #[test]
    fn the_start_with_windows_is_offered_on_a_first_install_only() {
        for &lang in langs() {
            let m = sample(lang, false, Screen::Settings);
            assert!(!m.autostart, "off unless the player ticks it");
            let items = build(&m, &Rough);
            let row = |a: Action| {
                items
                    .iter()
                    .find(|i| i.action == Some(a))
                    .map(|i| i.rect)
                    .unwrap()
            };
            let (desktop, autostart) = (row(Action::ToggleDesktop), row(Action::ToggleAutostart));
            assert!(
                autostart.y >= desktop.bottom(),
                "{lang:?}: a line of its own"
            );
            assert!(
                autostart.x >= CARD.x + 12.0 && autostart.right() <= CARD.x + CARD.w - 12.0,
                "{lang:?}: inside the card"
            );
            let mut update = sample(lang, false, Screen::Settings);
            update.update = true;
            assert!(
                !build(&update, &Rough)
                    .iter()
                    .any(|i| i.action == Some(Action::ToggleAutostart)),
                "{lang:?}: an installed launcher keeps its own setting"
            );
        }
    }

    #[test]
    fn everything_stays_inside_the_window_and_above_the_buttons() {
        for (name, m) in all_samples() {
            let items = build(&m, &Rough);
            for item in &items {
                let r = item.rect;
                assert!(
                    r.x >= 0.0
                        && r.y >= 0.0
                        && r.right() <= WIDTH + 0.01
                        && r.bottom() <= HEIGHT + 0.01,
                    "{name}: {item:?} leaves the window"
                );
            }
            // The screen's own text stays above the rule over the buttons (the open
            // language list lies over it).
            for item in items.iter().filter(|_| m.picker.is_none()) {
                if let Kind::Text { .. } = item.kind {
                    let r = item.rect;
                    let in_card = r.y > CARD.y && r.y < BUTTON_Y;
                    if in_card {
                        assert!(
                            r.bottom() <= RULE_Y,
                            "{name}: text runs into the buttons: {item:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_uninstaller_offers_what_it_can_do() {
        let actions = |edit: fn(&mut Removal)| -> Vec<Action> {
            build(
                &removal_sample(Lang::Ru, false, Screen::Remove, edit),
                &Rough,
            )
            .iter()
            .filter_map(|i| i.action)
            .collect()
        };
        let plain = actions(|_| {});
        assert!(plain.contains(&Action::Remove) && plain.contains(&Action::ToggleEverything));
        assert!(!plain.contains(&Action::OpenFolder));
        let all = actions(|r| r.everything = true);
        assert!(all.contains(&Action::OpenFolder) && all.contains(&Action::Remove));
        // While it waits for the game, only Cancel and the box are there.
        let waiting = actions(|r| {
            r.game = true;
            r.waiting = true;
        });
        assert!(!waiting.contains(&Action::Remove) && waiting.contains(&Action::Cancel));
        // Before "Uninstall" a running game does not stop it.
        assert!(actions(|r| r.game = true).contains(&Action::Remove));
        // Nothing to erase: no box.
        assert!(!actions(|r| r.erasable = false).contains(&Action::ToggleEverything));
        // The danger panel shows only when everything goes.
        let panels = |edit: fn(&mut Removal)| {
            let m = removal_sample(Lang::Ru, false, Screen::Remove, edit);
            build(&m, &Rough)
                .iter()
                .filter(
                    |i| matches!(i.kind, Kind::Box { fill: Some(c), .. } if c == m.theme.danger_bg),
                )
                .count()
        };
        assert_eq!(panels(|_| {}), 0);
        assert_eq!(panels(|r| r.everything = true), 1);
    }

    #[test]
    fn the_answer_in_words_is_sent_only_once_typed() {
        let actions = |edit: fn(&mut Removal)| -> Vec<Action> {
            let mut m = removal_sample(Lang::Ru, false, Screen::Removed, edit);
            if let Some(r) = m.removal.as_mut() {
                r.ask = crate::reason::Ask::Text;
            }
            build(&m, &Rough)
                .iter()
                .filter_map(|i| i.action)
                .filter(|a| *a != Action::Language)
                .collect()
        };
        // No room for what stayed and the question too: what stayed is said.
        let full = actions(|r| {
            r.asks = true;
            r.steam_open = 1;
            r.game_accounts = 3;
        });
        assert!(full.contains(&Action::Close) && !full.contains(&Action::Note));
        let empty = actions(|r| r.asks = true);
        assert!(empty.contains(&Action::Note) && !empty.contains(&Action::Send));
        let spaces = actions(|r| {
            r.asks = true;
            r.note = "   ".into();
        });
        assert!(!spaces.contains(&Action::Send));
        let typed = actions(|r| {
            r.asks = true;
            r.note = "slow".into();
        });
        assert!(typed.contains(&Action::Send));
        let sending = actions(|r| {
            r.asks = true;
            r.note = "slow".into();
            r.feedback = Feedback::Sending;
        });
        assert_eq!(sending, vec![Action::Close]);
    }

    #[test]
    fn the_reason_is_asked_only_when_allowed_and_sent_only_when_picked() {
        let actions = |edit: fn(&mut Removal)| -> Vec<Action> {
            let mut m = removal_sample(Lang::Ru, false, Screen::Removed, edit);
            if let Some(r) = m.removal.as_mut() {
                r.ask = crate::reason::Ask::Reasons;
            }
            build(&m, &Rough)
                .iter()
                .filter_map(|i| i.action)
                .filter(|a| *a != Action::Language)
                .collect()
        };
        // Statistics off: only "Close".
        assert_eq!(actions(|_| {}), vec![Action::Close]);
        // Asked: six answers and "Close"; "Send" once one is picked.
        let asked = actions(|r| r.asks = true);
        assert_eq!(
            asked
                .iter()
                .filter(|a| matches!(a, Action::Reason(_)))
                .count(),
            6
        );
        assert!(asked.contains(&Action::Close) && !asked.contains(&Action::Send));
        let picked = actions(|r| {
            r.asks = true;
            r.reason = Some(2);
        });
        assert!(picked.contains(&Action::Send));
        // While it is sent nothing changes it; once sent, only "Close".
        let sending = actions(|r| {
            r.asks = true;
            r.reason = Some(2);
            r.feedback = Feedback::Sending;
        });
        assert_eq!(sending, vec![Action::Close]);
        let sent = actions(|r| {
            r.asks = true;
            r.reason = Some(2);
            r.feedback = Feedback::Sent;
        });
        assert_eq!(sent, vec![Action::Close]);
        // A failure leaves it to send again.
        let failed = actions(|r| {
            r.asks = true;
            r.reason = Some(2);
            r.feedback = Feedback::Failed;
        });
        assert!(failed.contains(&Action::Send));
    }

    #[test]
    fn every_screen_can_be_left() {
        for (name, m) in all_samples() {
            let actions: Vec<Action> = build(&m, &Rough).iter().filter_map(|i| i.action).collect();
            let way_on = [
                Action::Install,
                Action::OpenInstalled,
                Action::Remove,
                Action::Retry,
                Action::Cancel,
                Action::Minimize,
                Action::Close,
            ];
            if m.picker.is_some() {
                // The list is left by a language or by its button again.
                assert!(actions.iter().all(|a| a.in_language_list()), "{name}");
            } else if m.screen != Screen::Opening {
                assert!(
                    actions.iter().any(|a| way_on.contains(a)),
                    "{name}: {actions:?}"
                );
            }
            assert!(actions.contains(&Action::Language), "{name}");
        }
    }

    #[test]
    fn the_webview_notes_fit() {
        for (name, m) in all_samples() {
            if !name.starts_with("wv-") || name.starts_with("wv-files") {
                continue;
            }
            let t = m.theme;
            let panel = build(&m, &Rough).iter().any(|i| {
                matches!(i.kind, Kind::Box { fill: Some(f), .. }
                    if f == t.info_bg || f == t.warn_bg || f == t.danger_bg)
            });
            assert!(panel, "{name}: its note did not fit");
        }
    }

    #[test]
    fn right_to_left_is_mirrored() {
        let ru = build(&sample(Lang::Ru, false, Screen::Main), &Rough);
        let ar = build(&sample(Lang::Ar, false, Screen::Main), &Rough);
        let logo = |items: &[Item]| items.iter().find(|i| i.kind == Kind::Logo).map(|i| i.rect);
        assert!(logo(&ru).unwrap().x < WIDTH / 2.0);
        assert!(logo(&ar).unwrap().x > WIDTH / 2.0);
    }

    #[test]
    fn problems_land_under_their_folder() {
        let mut m = sample(Lang::Ru, false, Screen::Main);
        m.show_problem(PlanError::Data(PathProblem::Network));
        assert_eq!(m.screen, Screen::Settings);
        assert_eq!(m.data.problem, Some(Problem::Path(PathProblem::Network)));
        m.show_problem(PlanError::ProgramNotEmpty);
        assert_eq!(m.program.problem, Some(Problem::NotEmpty));
    }

    #[test]
    fn updating_card_fits_bounds_and_mirrors_rtl() {
        let en = updating_items(theme::theme(false), Lang::En, "1.0.6", 0.35);
        let ru = updating_items(theme::theme(true), Lang::Ru, "1.0.6", 0.35);
        let ar = updating_items(theme::theme(false), Lang::Ar, "1.0.6", 0.35);
        for items in [&en, &ru, &ar] {
            assert!(items.iter().any(|i| i.kind == Kind::Logo));
            assert!(
                items
                    .iter()
                    .any(|i| matches!(i.kind, Kind::Progress { value: None, .. }))
            );
            for item in items {
                assert!(item.rect.x >= 0.0 && item.rect.right() <= UPDATING_WIDTH + 0.01);
                assert!(item.rect.y >= 0.0 && item.rect.bottom() <= UPDATING_HEIGHT + 0.01);
            }
        }
        let logo_x = |items: &[Item]| items.iter().find(|i| i.kind == Kind::Logo).unwrap().rect.x;
        assert!(logo_x(&en) < UPDATING_WIDTH / 2.0);
        assert!(logo_x(&ar) > UPDATING_WIDTH / 2.0);
    }
}
