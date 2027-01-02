//! What each screen shows, and where: the window of variant 1 "like a welcome"
//! from the design page, 640 × 608 device-independent pixels. Laid out left to right;
//! right to left the whole picture is mirrored and text runs right to left.

mod help;

pub use help::{Help, Known};
#[cfg(windows)]
pub use help::{Leads, Scanned, back, leads};

use super::picker::{self, Picker};
use super::text::{self, Lang};
use super::theme::Theme;
use super::{Action, Align, Color, Font, Icon, Item, Kind, Measure, Rect, Span, Weight};
use crate::found::Found;
use crate::health::Trouble;
use crate::look::{Emote, Look, Scene};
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
/// "Why are you leaving?" on the uninstaller's last screen: the words' font, the gap over
/// it at least and at most, the answers three in a row, the field, and the panel of "?".
const NOTE_FONT: Font = Font::new(15.0, Weight::Regular);
const ASK_GAP: (f32, f32) = (14.0, 36.0);
const TILE_H: f32 = 38.0;
const TILE_GAP: (f32, f32) = (12.0, 8.0);
const NOTE_H: f32 = 46.0;
const HELP_W: f32 = 356.0;
/// The tile "Worried it's a virus", by its place among the six.
pub const VIRUS_TILE: u8 = 4;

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
    /// The uninstaller: `launcher.exe` stayed; how the package's own uninstaller ended
    /// and Windows' number (`remove::Ran`).
    Remove(Option<Code>),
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
    /// The uninstaller looks at the launcher itself first (`health.rs`).
    Checking,
    /// The launcher does not work, and how to mend it: asked before the removal.
    Broken(Trouble),
    /// A disk lacks room for the mending, which goes on by itself once there is some:
    /// its letter and the bytes missing.
    NoSpace(char, u64),
    Mending(MendPhase),
    /// Mended, and the launcher opens.
    Mended,
    /// The mending waits for something, or did not work out.
    Stuck(Stuck, Code),
    /// The help the uninstaller offers in place of the removal.
    Help(Help),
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

/// What the mending of a broken launcher is doing (`win::mend`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MendPhase {
    /// Which version, from where and whether it fits.
    Find,
    Download,
    /// The checked copy takes its place.
    Put,
    /// Microsoft's WebView2.
    Webview,
}

/// Why a mending waits or did not work out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stuck {
    /// No good copy came yet: it is tried again by itself.
    Download,
    /// It could not be put in place, which a restart of the computer mends.
    Put,
    /// It is in place, but the launcher's window did not show.
    Open,
    /// A restart did not help either.
    Still,
}

/// What went wrong, as the player reads it out to us: the step's letter and Windows' or
/// the service's number (`P-32`): D the download, S its signature, T the temporary folder,
/// P putting the files in place, W WebView2, L the launcher's start. A removal's letter
/// says how the package's own uninstaller ended (`uninstall::Ran`), and the number why
/// `launcher.exe` stayed: E well, X with an error, B it was damaged or not started, N it was gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code(pub char, pub u32);

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A program's crash code is known by its hexadecimal form.
        if self.1 > 0xffff {
            write!(f, "{}-{:X}", self.0, self.1)
        } else {
            write!(f, "{}-{}", self.0, self.1)
        }
    }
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
    /// Opened to mend the launcher, by a player who did not ask to remove it: no screen
    /// of the mending offers that.
    pub only_mend: bool,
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
    /// The player's own words beside the answer.
    pub note: String,
    /// What they tell Fenek.
    pub words: String,
    /// The field has the keys, and its caret is drawn now (it blinks).
    pub typing: bool,
    pub caret: bool,
    /// Some of what was to be erased is still there.
    pub left: bool,
    /// Some of the launcher's sign-ins are still in Windows.
    pub accounts_left: bool,
    /// Tiles of ours that stayed in Steam because it was open.
    pub steam_open: u32,
    /// The mod sandbox's hidden Windows accounts that stayed.
    pub game_accounts: u32,
    /// The answer picked, by its place in `reason::REASONS`.
    pub reason: Option<u8>,
    /// "Send logs so we can find the problem".
    pub logs: bool,
    /// What the logs hold is open over the answers.
    pub help: bool,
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
    /// What its help knows of the last game and sign-in.
    pub known: Known,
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

/// A button under a press gives way by a pixel, as the launcher's do.
fn pressed_down(rect: Rect, pressed: bool) -> Rect {
    Rect {
        y: rect.y + if pressed { 1.0 } else { 0.0 },
        ..rect
    }
}

/// What lies under something without a ground of its own while it is pointed at or pressed.
fn under(t: &Theme, hover: bool, pressed: bool) -> Option<Color> {
    if pressed {
        Some(t.selected)
    } else {
        hover.then_some(t.hover)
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
        let (fill, stroke) = match (primary, pressed, hover) {
            (true, true, _) => (t.accent_hover.shaded(), None),
            (true, _, true) => (t.accent_hover, None),
            (true, ..) => (t.accent, None),
            (_, true, _) => (t.selected, Some(t.accent)),
            (_, _, true) => (t.hover, Some(t.border_strong)),
            _ => (t.surface, Some(t.border_strong)),
        };
        let color = if primary { t.accent_contrast } else { t.text };
        let rect = pressed_down(rect, pressed);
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
            let (x, tw) = self.beside_icon(rect, label, font);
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
        let (hover, pressed) = (hover && enabled, pressed && enabled);
        let fill = if hover || pressed {
            t.danger_bg
        } else {
            t.surface
        };
        let edge = if pressed {
            t.danger_text
        } else {
            t.border_strong
        };
        let rect = pressed_down(rect, pressed);
        let alpha = if enabled { 255 } else { 110 };
        self.push(
            rect,
            Kind::Box {
                fill: Some(fill),
                stroke: Some(edge.alpha(alpha)),
                radius: 8.0,
            },
            enabled.then_some(action),
            8.0,
        );
        let color = t.danger_text.alpha(alpha);
        let (x, tw) = self.beside_icon(rect, label, font);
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

    /// Where a button's icon begins, with its words in the middle of `rect`, and the room
    /// its words get: past their measured width up to the edge, and never cut for a pixel.
    fn beside_icon(&self, rect: Rect, label: &str, font: Font) -> (f32, f32) {
        let words = self.measure.width(&[Span::plain(label)], font).ceil();
        let x = rect.x + ((rect.w - words - 28.0) / 2.0).max(8.0).round();
        (x, rect.right() - x - 28.0 - 4.0)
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
        self.quiet_in(x, y, icon, label, action, self.m.theme.accent_text);
    }

    /// The same in `color`.
    fn quiet_in(&mut self, x: f32, y: f32, icon: Icon, label: &str, action: Action, color: Color) {
        let t = self.m.theme;
        let font = Font::new(15.0, Weight::Semibold);
        let tw = self.measure.width(&[Span::plain(label)], font).ceil() + 6.0;
        let (hover, pressed) = self.state(action);
        let y = if pressed { y + 1.0 } else { y };
        let rect = Rect::new(x - 8.0, y, tw + 46.0, BUTTON_H);
        self.push(
            rect,
            Kind::Box {
                fill: under(t, hover, pressed),
                stroke: pressed.then_some(t.accent),
                radius: 8.0,
            },
            Some(action),
            8.0,
        );
        self.push(
            Rect::new(x, y + (BUTTON_H - 20.0) / 2.0, 20.0, 20.0),
            Kind::Icon { icon, color },
            None,
            0.0,
        );
        self.line(
            x + 30.0,
            y + (BUTTON_H - font.line()) / 2.0,
            tw,
            label,
            font,
            color,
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
        let w = scene.width_at(h);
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

/// "Cancel" takes the place of "Install" the moment it is pressed, so the second press of
/// a double click lands on it and stopped the install (most canceled installs ended in
/// the first 30 seconds). Until this long after the start it is not taken.
const CANCEL_AFTER: std::time::Duration = std::time::Duration::from_secs(2);

/// Whether "Cancel" comes too soon after the install began to be meant.
pub fn cancel_too_soon(since_start: std::time::Duration) -> bool {
    since_start < CANCEL_AFTER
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
    let fill = under(t, hover || open, pressed).unwrap_or(t.surface);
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
        let lit = current || hover || p.active == Some(i);
        o.push(
            c,
            Kind::Box {
                fill: under(t, lit, pressed),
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
    let room = X + CW - x - if toggle { 46.0 } else { 28.0 };
    check_in(o, x, y, room, label, on, action, toggle).1
}

const CHECK_FONT: Font = Font::new(15.0, Weight::Regular);
/// A check row of one line.
const CHECK_ROW: f32 = 24.0;

/// How tall a check row is whose words have `room`.
fn check_h(o: &Out, label: &str, room: f32) -> f32 {
    let spans = [Span::plain(label)];
    if o.measure.width(&spans, CHECK_FONT).ceil() <= room {
        CHECK_ROW
    } else {
        o.measure.height(&spans, CHECK_FONT, room) + CHECK_ROW - CHECK_FONT.line()
    }
}

/// A check row whose words wrap past `room`; its width, up to the end of the words, and
/// its height.
#[allow(clippy::too_many_arguments)]
fn check_in(
    o: &mut Out,
    x: f32,
    y: f32,
    room: f32,
    label: &str,
    on: bool,
    action: Action,
    toggle: bool,
) -> (f32, f32) {
    let t = o.m.theme;
    let font = CHECK_FONT;
    let natural = o.measure.width(&[Span::plain(label)], font).ceil();
    let tw = natural.min(room);
    let row = check_h(o, label, room);
    let (cw, ch) = if toggle { (36.0, 20.0) } else { (18.0, 18.0) };
    let (hover, pressed) = o.state(action);
    let fill = under(t, hover, pressed);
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
    // Beside the first line.
    let top = y + (CHECK_ROW - ch) / 2.0;
    o.push(Rect::new(x, top, cw, ch), kind, None, 0.0);
    let left = x + cw + 10.0;
    let top = y + (CHECK_ROW - font.line()) / 2.0;
    if natural > room {
        let rect = Rect::new(left, top, room, font.line());
        o.text(rect, vec![Span::plain(label)], font, t.text, Align::Start);
    } else {
        let w = (tw + 24.0).min(room);
        o.line(left, top, w, label, font, t.text, Align::Start);
    }
    (cw + 10.0 + tw, row)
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
    } else if !r.everything {
        help::tiles(o, y);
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
    let rw = o.button_w(label, font, 140.0) + 28.0;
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

/// The footer of a screen that mends the launcher: what to do at its right, and
/// "Uninstall", which leads to the question, quietly at its left.
fn mend_footer(o: &mut Out, instead: Option<(&str, Action)>) {
    o.rule();
    let only_mend = o.m.removal.as_ref().is_some_and(|r| r.only_mend);
    let close = (o.m.lang.words().close, Action::Close, false);
    let mut buttons: Vec<_> = only_mend.then_some(close).into_iter().collect();
    buttons.extend(instead.map(|(label, action)| (label, action, true)));
    o.footer_right(&buttons);
    if only_mend {
        return;
    }
    let remove = o.m.lang.un().remove;
    let muted = o.m.theme.muted;
    o.quiet_in(
        X + 8.0,
        BUTTON_Y,
        Icon::Trash,
        remove,
        Action::Remove,
        muted,
    );
}

/// A large picture, one thing said in a title, what it means under it, and `small` print
/// under both.
fn told_screen(o: &mut Out, scene: Scene, title: &str, lead: &str, small: Option<&str>) {
    const GAP: f32 = 16.0;
    const SMALL: Font = Font::new(14.0, Weight::Regular);
    let t = o.m.theme;
    let tf = Font::new(28.0, Weight::Bold);
    let lf = Font::new(16.0, Weight::Regular);
    let lead_w = CW - 44.0;
    let height = |s: &str, f: Font, w: f32| o.measure.height(&[Span::plain(s)], f, w).max(f.line());
    let under = small.map_or(0.0, |_| 10.0 + SMALL.line());
    let words = height(title, tf, CW) + 11.0 + height(lead, lf, lead_w) + under;
    let room = CONTENT_BOTTOM - ART_TOP - GAP - words;
    let h = room.min(ART_H).floor();
    let mut y = ART_TOP + ((room - h) / 2.0).clamp(0.0, 20.0).round();
    if h >= MIN_ART {
        o.picture(scene, y, h);
        y += h + GAP;
    }
    y += o.text(
        Rect::new(X, y, CW, tf.line()),
        vec![Span::plain(title)],
        tf,
        t.text,
        Align::Center,
    ) + 11.0;
    y += o.text(
        Rect::new(X + (CW - lead_w) / 2.0, y, lead_w, lf.line()),
        vec![Span::plain(lead)],
        lf,
        t.muted,
        Align::Center,
    ) + 10.0;
    if let Some(small) = small {
        o.line(X, y, CW, small, SMALL, t.muted, Align::Center);
    }
}

/// Work on the launcher: a picture, a title, a bar (`None` while its share is not
/// known) and what is done now.
fn busy_screen(o: &mut Out, scene: Scene, h: f32, title: &str, value: Option<f32>, status: &str) {
    const BAR: f32 = 340.0;
    const BOTTOM: f32 = 302.0;
    let t = o.m.theme;
    o.picture(scene, BOTTOM - (ART_H + h) / 2.0, h);
    let tf = Font::new(22.0, Weight::Bold);
    let mut y = BOTTOM + 12.0;
    y += o.line(X, y, CW, title, tf, t.text, Align::Center) + 17.0;
    let track = if t.dark { t.border_strong } else { t.border };
    o.push(
        Rect::new((WIDTH - BAR) / 2.0, y, BAR, super::BAR_HEIGHT),
        Kind::Progress {
            value,
            track,
            fill: t.accent,
            phase: o.m.progress.band,
        },
        None,
        0.0,
    );
    y += super::BAR_HEIGHT + 12.0;
    let sf = Font::new(14.0, Weight::Regular);
    let rect = Rect::new(X, y, CW, sf.line());
    o.text(rect, vec![Span::plain(status)], sf, t.muted, Align::Center);
}

fn broken_screen(o: &mut Out, trouble: Trouble) {
    let u = o.m.lang.un();
    let (scene, title, lead, button) = match trouble {
        Trouble::Missing => (Scene::Oops, u.broken_title, u.broken_missing, u.fix),
        Trouble::Damaged => (Scene::Oops, u.broken_title, u.broken_damaged, u.fix),
        Trouble::Webview => (Scene::Oops, u.broken_title, u.broken_webview, u.fix),
        Trouble::Shortcut => (
            Scene::Idle,
            u.shortcut_title,
            u.shortcut_lead,
            u.shortcut_restore,
        ),
    };
    told_screen(o, scene, title, lead, None);
    mend_footer(o, Some((button, Action::Mend)));
}

fn mending_screen(o: &mut Out, phase: MendPhase) {
    let lang = o.m.lang;
    let u = lang.un();
    let value = o.m.progress.value;
    let status = match (phase, value) {
        (MendPhase::Download, Some(v)) => text::mend_download(lang, v),
        (MendPhase::Find | MendPhase::Download, _) => u.mend_find.to_owned(),
        (MendPhase::Put, _) => u.mend_put.to_owned(),
        (MendPhase::Webview, _) => u.mend_webview.to_owned(),
    };
    busy_screen(o, Scene::Build, ART_H, u.mend_title, value, &status);
    o.rule();
    o.footer_right(&[(lang.words().minimize, Action::Minimize, false)]);
}

fn stuck_screen(o: &mut Out, stuck: Stuck, code: Code) {
    let (u, w) = (o.m.lang.un(), o.m.lang.words());
    let [title, lead] = match stuck {
        Stuck::Download => u.stuck_download,
        Stuck::Put => u.stuck_put,
        Stuck::Open => u.stuck_open,
        Stuck::Still => u.stuck_still,
    };
    if stuck == Stuck::Still && o.m.told != Told::Idle {
        return telling_screen(o, title, lead, code);
    }
    let code = text::code(o.m.lang, code);
    told_screen(o, Scene::Oops, title, lead, Some(&code));
    let instead = match stuck {
        Stuck::Download => (w.retry, Action::Mend),
        Stuck::Put | Stuck::Open => (u.restart, Action::Restart),
        Stuck::Still => (w.report, Action::Report),
    };
    mend_footer(o, Some(instead));
}

/// After "Tell us" about a launcher that could not be mended: on its way, arrived (with
/// the number to give us on Discord) or not sent.
fn telling_screen(o: &mut Out, title: &str, lead: &str, code: Code) {
    let (u, w) = (o.m.lang.un(), o.m.lang.words());
    let code = text::code(o.m.lang, code);
    match o.m.told.clone() {
        Told::Sent(number) => {
            let [title, lead] = u.told_sent;
            let number = text::told_number(o.m.lang, &number);
            told_screen(o, Scene::Idle, title, lead, Some(&number));
            mend_footer(o, Some((w.discord, Action::Discord)));
        }
        Told::Failed => {
            let [title, lead] = u.told_failed;
            told_screen(o, Scene::Oops, title, lead, Some(&code));
            mend_footer(o, Some((w.retry, Action::Report)));
        }
        Told::Idle | Told::Sending => {
            told_screen(o, Scene::Oops, title, lead, Some(&code));
            mend_footer(o, None);
            let font = Font::new(15.0, Weight::Semibold);
            let y = BUTTON_Y + (BUTTON_H - font.line()) / 2.0;
            o.line(X, y, CW, u.sending, font, o.m.theme.muted, Align::End);
        }
    }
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
    // What stayed on the computer matters more than our question: with little room the
    // field goes first, then the question.
    let most = CONTENT_BOTTOM - ASK_GAP.0 - y;
    let Some(field) = [true, false]
        .into_iter()
        .find(|field| ask_h(o, *field) <= most)
    else {
        o.picture_below(Scene::Bye, y);
        o.footer_right(&[(lang.words().close, Action::Close, true)]);
        return;
    };
    let gap = (CONTENT_BOTTOM - y - ask_h(o, field)).clamp(ASK_GAP.0, ASK_GAP.1);
    ask(o, y + gap, &r, field);
    o.footer_right(&[(u.done, Action::Done, true)]);
}

fn why(lang: Lang) -> [Span; 2] {
    let why = lang.un().why;
    [Span::bold(why[0]), Span::plain(why[1])]
}

/// How tall the question is, with its field or without.
fn ask_h(o: &Out, field: bool) -> f32 {
    let rows = crate::reason::REASONS.len().div_ceil(3) as f32;
    let tiles = rows * (TILE_H + TILE_GAP.1) - TILE_GAP.1;
    let field = if field { NOTE_H + 18.0 } else { 0.0 };
    let logs = check_h(o, o.m.lang.un().logs, LOGS_ROOM);
    o.measure.height(&why(o.m.lang), NOTE_FONT, CW) + 8.0 + tiles + 16.0 + field + logs
}

/// The room the words beside "Send logs" have, up to the "?".
const LOGS_ROOM: f32 = CW - 28.0 - 40.0;

/// "Why are you leaving?": nine answers, a line in the player's own words, and the
/// logs' box with what they hold behind "?".
fn ask(o: &mut Out, mut y: f32, r: &Removal, field: bool) {
    let t = o.m.theme;
    let u = o.m.lang.un();
    let rect = Rect::new(X, y, CW, 20.0);
    y += o.text(
        rect,
        why(o.m.lang).to_vec(),
        NOTE_FONT,
        t.text,
        Align::Start,
    ) + 8.0;
    let w = (CW - 2.0 * TILE_GAP.0) / 3.0;
    let inner = w - 16.0;
    // One size for all nine: the largest at which every answer stays on one line.
    let size = [14.0, 13.0, 12.0].into_iter().find(|&size| {
        let font = Font::new(size, Weight::Semibold);
        u.leave
            .iter()
            .all(|l| o.measure.width(&[Span::plain(*l)], font) <= inner)
    });
    let first = o.items.len();
    for (i, label) in u.leave.iter().enumerate() {
        let x = X + (i % 3) as f32 * (w + TILE_GAP.0);
        let top = y + (i / 3) as f32 * (TILE_H + TILE_GAP.1);
        let on = r.reason == Some(i as u8);
        tile(
            o,
            Rect::new(x, top, w, TILE_H),
            label,
            on,
            i as u8,
            size.unwrap_or(12.0),
        );
    }
    y += u.leave.len().div_ceil(3) as f32 * (TILE_H + TILE_GAP.1) - TILE_GAP.1 + 16.0;
    if field {
        let hint = r.reason.and_then(|i| u.hints.get(usize::from(i)));
        let field = Rect::new(X, y, CW, NOTE_H);
        words_field(o, field, Action::Note, &r.note, hint.unwrap_or(&u.hint), r);
        y += NOTE_H + 18.0;
    }
    let (row_w, _) = check_in(
        o,
        X,
        y,
        LOGS_ROOM,
        u.logs,
        r.logs,
        Action::ToggleLogs,
        false,
    );
    let (hover, pressed) = o.state(Action::LogsHelp);
    let q = Rect::new(X + row_w + 14.0, y + 2.0, 20.0, 20.0);
    o.push(
        q,
        Kind::Box {
            fill: under(t, hover, pressed),
            stroke: Some(if pressed || r.help {
                t.accent
            } else {
                t.border_strong
            }),
            radius: 10.0,
        },
        Some(Action::LogsHelp),
        10.0,
    );
    let font = Font::new(13.0, Weight::Semibold);
    let top = q.y + (q.h - font.line()) / 2.0;
    o.line(q.x, top, q.w, "?", font, t.muted, Align::Center);
    if r.help {
        logs_help(o, first, Rect::new(q.x, y - 10.0, 0.0, 0.0));
    }
}

/// One answer: pressed again, it is taken back.
fn tile(o: &mut Out, rect: Rect, label: &str, on: bool, i: u8, size: f32) {
    let t = o.m.theme;
    let (hover, pressed) = o.state(Action::Reason(i));
    let rect = pressed_down(rect, pressed);
    let ground = Kind::Box {
        fill: Some(if on && !pressed {
            if hover { t.selected } else { t.hover }
        } else {
            under(t, hover, pressed).unwrap_or(t.surface)
        }),
        stroke: Some(if on || pressed {
            t.accent
        } else {
            t.border_strong
        }),
        radius: 8.0,
    };
    o.push(rect, ground, Some(Action::Reason(i)), 8.0);
    if on {
        ring(o, rect);
    }
    let weight = if on {
        Weight::Semibold
    } else {
        Weight::Regular
    };
    let font = Font::new(size, weight);
    let spans = vec![Span::plain(label)];
    let w = rect.w - 16.0;
    let h = o.measure.height(&spans, font, w).max(font.line());
    let words = Rect::new(rect.x + 8.0, rect.y + (rect.h - h) / 2.0, w, h);
    o.text(words, spans, font, t.text, Align::Center);
}

/// The second pixel of a border in the accent.
fn ring(o: &mut Out, rect: Rect) {
    o.push(
        rect.inset(1.0),
        Kind::Box {
            fill: None,
            stroke: Some(o.m.theme.accent),
            radius: 7.0,
        },
        None,
        0.0,
    );
}

/// A field for the player's own words, with a `hint` while it is empty: one line in its
/// middle, or as many as fit it.
fn words_field(o: &mut Out, field: Rect, action: Action, words: &str, hint: &str, r: &Removal) {
    let t = o.m.theme;
    let (hover, _) = o.state(action);
    let stroke = match (r.typing, hover) {
        (true, _) => t.accent,
        (_, true) => t.muted,
        _ => t.border_strong,
    };
    o.push(
        field,
        Kind::Box {
            fill: Some(t.surface),
            stroke: Some(stroke),
            radius: 8.0,
        },
        Some(action),
        8.0,
    );
    if r.typing {
        ring(o, field);
    }
    let line = NOTE_FONT.line();
    let lines = (((field.h - 20.0) / line).floor()).max(1.0);
    let top = if lines > 1.0 {
        12.0
    } else {
        (field.h - line) / 2.0
    };
    let inner = Rect::new(field.x + 14.0, field.y + top, field.w - 28.0, lines * line);
    if words.is_empty() && lines > 1.0 {
        let words = vec![Span::plain(hint)];
        o.text(inner, words, NOTE_FONT, t.muted, Align::Start);
    } else if words.is_empty() {
        let (x, y, w) = (inner.x, inner.y, inner.w);
        o.line(x, y, w, hint, NOTE_FONT, t.muted, Align::Start);
    }
    o.push(
        inner,
        Kind::Field {
            text: words.to_owned(),
            font: NOTE_FONT,
            color: t.text,
            caret: (r.typing && r.caret).then_some(t.text),
        },
        None,
        0.0,
    );
}

/// What the logs hold, over the answers: its foot at `at`. What it covers, from `first`
/// on, takes no presses while it is open.
fn logs_help(o: &mut Out, first: usize, at: Rect) {
    let t = o.m.theme;
    let [title, what, cut] = o.m.lang.un().logs_help;
    let font = Font::new(14.0, Weight::Regular);
    let w = HELP_W - 32.0;
    let parts = [
        (Span::bold(title), t.text),
        (Span::plain(what), t.text),
        (Span::plain(cut), t.muted),
    ];
    let h: f32 = parts
        .iter()
        .map(|(s, _)| {
            o.measure
                .height(std::slice::from_ref(s), font, w)
                .max(font.line())
                + 4.0
        })
        .sum::<f32>()
        + 20.0;
    let x = (at.x - 150.0).clamp(X, X + CW - HELP_W);
    let panel = Rect::new(x, at.y - h, HELP_W, h);
    let covered = o.items.split_off(first);
    for mut item in covered {
        match item.rect.intersect(&panel) {
            None => {}
            Some(part) if part == item.rect => continue,
            Some(_) => item.action = None,
        }
        o.items.push(item);
    }
    shadow(o, panel);
    o.push(
        panel,
        Kind::Box {
            fill: Some(t.surface),
            stroke: Some(t.border_strong),
            radius: 10.0,
        },
        None,
        0.0,
    );
    let mut y = panel.y + 12.0;
    for (span, color) in parts {
        let rect = Rect::new(panel.x + 16.0, y, w, 20.0);
        y += o.text(rect, vec![span], font, color, Align::Start) + 4.0;
    }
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
        Screen::Checking => {
            let [title, status] = m.lang.un().check;
            busy_screen(
                &mut o,
                Scene::Emote(Emote::Peek),
                180.0,
                title,
                None,
                status,
            );
            mend_footer(&mut o, None);
        }
        Screen::Broken(trouble) => broken_screen(&mut o, trouble),
        Screen::NoSpace(drive, missing) => {
            let u = m.lang.un();
            let lead = text::space_lead(m.lang, drive, missing);
            told_screen(
                &mut o,
                Scene::Emote(Emote::Full),
                u.space_title,
                &lead,
                None,
            );
            mend_footer(&mut o, Some((u.space_free, Action::FreeSpace)));
        }
        Screen::Mending(phase) => mending_screen(&mut o, phase),
        Screen::Mended => {
            let scan = m.removal.as_ref().and_then(|r| r.scan);
            let lead = text::mended_lead(m.lang, scan);
            // The launcher opens and this window closes, both by themselves.
            told_screen(&mut o, Scene::Done, m.lang.un().mended_title, &lead, None);
        }
        Screen::Stuck(stuck, code) => stuck_screen(&mut o, stuck, code),
        Screen::Help(help) => help::screen(&mut o, help),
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
            known: Known::default(),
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
            logs: true,
            ..Removal::default()
        };
        edit(&mut r);
        m.removal = Some(r);
        m
    }

    /// The launcher being mended, with `value` of the phase's share done.
    fn mending_sample(lang: Lang, dark: bool, phase: MendPhase, value: Option<f32>) -> Model {
        let mut m = removal_sample(lang, dark, Screen::Mending(phase), |_| {});
        m.progress.value = value;
        m.progress.band = 0.4;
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
                        "un-done-sandbox",
                        removal_sample(lang, dark, Screen::Removed, |r| r.game_accounts = 3),
                    ),
                    (
                        "un-done-stayed",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.steam_open = 1;
                            r.game_accounts = 3;
                        }),
                    ),
                    (
                        "un-done-network",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.data = r"\\nas\games\Fenek".into();
                        }),
                    ),
                    (
                        "un-done-picked",
                        removal_sample(lang, dark, Screen::Removed, |r| r.reason = Some(6)),
                    ),
                    (
                        "un-done-no-logs",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.reason = Some(8);
                            r.logs = false;
                        }),
                    ),
                    (
                        "un-done-logs-help",
                        removal_sample(lang, dark, Screen::Removed, |r| r.help = true),
                    ),
                    (
                        "un-done-typed",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.reason = Some(1);
                            r.typing = true;
                            r.caret = true;
                            r.note = "In the game, near my village".into();
                        }),
                    ),
                    (
                        "un-done-typed-long",
                        removal_sample(lang, dark, Screen::Removed, |r| {
                            r.typing = true;
                            r.caret = true;
                            r.note = "word ".repeat(100).trim_end().into();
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
                                Screen::Failed(Failure::Remove(Some(Code('E', 5)))),
                                |_| {},
                            )
                        },
                    ),
                    (
                        "un-failed",
                        removal_sample(
                            lang,
                            dark,
                            Screen::Failed(Failure::Remove(Some(Code('E', 32)))),
                            |_| {},
                        ),
                    ),
                    (
                        "un-not-installed",
                        removal_sample(lang, dark, Screen::Failed(Failure::NotInstalled), |_| {}),
                    ),
                    (
                        "un-checking",
                        removal_sample(lang, dark, Screen::Checking, |_| {}),
                    ),
                    (
                        "un-damaged",
                        removal_sample(lang, dark, Screen::Broken(Trouble::Damaged), |_| {}),
                    ),
                    (
                        "un-missing",
                        removal_sample(lang, dark, Screen::Broken(Trouble::Missing), |_| {}),
                    ),
                    (
                        "un-no-webview",
                        removal_sample(lang, dark, Screen::Broken(Trouble::Webview), |_| {}),
                    ),
                    (
                        "un-shortcut",
                        removal_sample(lang, dark, Screen::Broken(Trouble::Shortcut), |_| {}),
                    ),
                    (
                        "un-no-space",
                        removal_sample(lang, dark, Screen::NoSpace('C', 80 << 20), |_| {}),
                    ),
                    (
                        "un-mend-find",
                        mending_sample(lang, dark, MendPhase::Find, None),
                    ),
                    (
                        "un-mending",
                        mending_sample(lang, dark, MendPhase::Download, Some(0.35)),
                    ),
                    (
                        "un-mend-put",
                        mending_sample(lang, dark, MendPhase::Put, None),
                    ),
                    (
                        "un-mend-webview",
                        mending_sample(lang, dark, MendPhase::Webview, Some(0.6)),
                    ),
                    (
                        "un-mended",
                        removal_sample(lang, dark, Screen::Mended, |_| {}),
                    ),
                    (
                        "un-mended-uncounted",
                        removal_sample(lang, dark, Screen::Mended, |r| r.scan = None),
                    ),
                    (
                        "un-stuck-download",
                        removal_sample(
                            lang,
                            dark,
                            Screen::Stuck(Stuck::Download, Code('D', 12007)),
                            |_| {},
                        ),
                    ),
                    (
                        "un-stuck-put",
                        removal_sample(
                            lang,
                            dark,
                            Screen::Stuck(Stuck::Put, Code('P', 32)),
                            |_| {},
                        ),
                    ),
                    (
                        "un-stuck-open",
                        removal_sample(
                            lang,
                            dark,
                            Screen::Stuck(Stuck::Open, Code('L', 1)),
                            |_| {},
                        ),
                    ),
                    (
                        "un-only-mend-stuck",
                        removal_sample(
                            lang,
                            dark,
                            Screen::Stuck(Stuck::Download, Code('D', 12007)),
                            |r| r.only_mend = true,
                        ),
                    ),
                    (
                        "un-stuck-still",
                        removal_sample(
                            lang,
                            dark,
                            Screen::Stuck(Stuck::Still, Code('P', 5)),
                            |_| {},
                        ),
                    ),
                    (
                        "un-stuck-still-sending",
                        Model {
                            told: Told::Sending,
                            ..removal_sample(
                                lang,
                                dark,
                                Screen::Stuck(Stuck::Still, Code('P', 5)),
                                |_| {},
                            )
                        },
                    ),
                    (
                        "un-stuck-still-told",
                        Model {
                            told: Told::Sent("3F2A-91C4".into()),
                            ..removal_sample(
                                lang,
                                dark,
                                Screen::Stuck(Stuck::Still, Code('P', 5)),
                                |_| {},
                            )
                        },
                    ),
                    (
                        "un-stuck-still-failed",
                        Model {
                            told: Told::Failed,
                            ..removal_sample(
                                lang,
                                dark,
                                Screen::Stuck(Stuck::Still, Code('P', 5)),
                                |_| {},
                            )
                        },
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
                    .chain(help::samples(lang, dark))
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
                // The help's emotes stand small in its tiles and rows.
                let help = matches!(m.screen, Screen::Help(_) | Screen::Remove);
                let least = if help { 36.0 } else { MIN_ART };
                assert!(r.h >= least && r.h <= ART_H, "{name} {r:?}");
                for other in &items {
                    let o = other.rect;
                    let on_it = help
                        && matches!(other.kind, Kind::Box { .. })
                        && (o.x - 0.1..=o.right()).contains(&r.x)
                        && o.right() + 0.1 >= r.right()
                        && o.y <= r.y
                        && o.bottom() >= r.bottom();
                    let words = matches!(other.kind, Kind::Text { .. }) || other.action.is_some();
                    if words && !on_it && !std::ptr::eq(other, *p) {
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
    fn a_launcher_that_can_be_mended_can_still_be_removed() {
        let actions = |screen| -> Vec<Action> {
            build(&removal_sample(Lang::Ru, false, screen, |_| {}), &Rough)
                .iter()
                .filter_map(|i| i.action)
                .collect()
        };
        let offers = [
            Screen::Broken(Trouble::Missing),
            Screen::Broken(Trouble::Damaged),
            Screen::Broken(Trouble::Webview),
            Screen::Broken(Trouble::Shortcut),
            Screen::Stuck(Stuck::Download, Code('D', 12007)),
        ];
        let ways = offers.map(|s| (s, Action::Mend)).into_iter().chain([
            (Screen::Stuck(Stuck::Put, Code('P', 32)), Action::Restart),
            (Screen::Stuck(Stuck::Open, Code('L', 1)), Action::Restart),
            (Screen::Stuck(Stuck::Still, Code('P', 5)), Action::Report),
        ]);
        for (screen, way) in ways {
            let found = actions(screen);
            assert!(
                found.contains(&way) && found.contains(&Action::Remove),
                "{screen:?}"
            );
        }
        assert_eq!(Code('P', 32).to_string(), "P-32");
        assert_eq!(Code('L', 0xc000_0135).to_string(), "L-C0000135");
        // Opened by the launcher that could not show its window: nobody asked to remove it.
        let only = removal_sample(
            Lang::Ru,
            false,
            Screen::Stuck(Stuck::Download, Code('D', 12007)),
            |r| r.only_mend = true,
        );
        let only: Vec<Action> = build(&only, &Rough)
            .iter()
            .filter_map(|i| i.action)
            .collect();
        assert!(only.contains(&Action::Mend) && !only.contains(&Action::Remove));
        let full = actions(Screen::NoSpace('C', 1));
        assert!(full.contains(&Action::FreeSpace) && full.contains(&Action::Remove));
        assert!(actions(Screen::Checking).contains(&Action::Remove));
        // A mending at work is not left halfway, and a launcher that works again is not
        // offered for removal.
        for screen in [Screen::Mending(MendPhase::Put), Screen::Mended] {
            assert!(!actions(screen).contains(&Action::Remove), "{screen:?}");
        }
    }

    #[test]
    fn the_last_screen_asks_what_it_has_room_for() {
        let actions = |edit: fn(&mut Removal)| -> Vec<Action> {
            let m = removal_sample(Lang::Ru, false, Screen::Removed, edit);
            build(&m, &Rough)
                .iter()
                .filter_map(|i| i.action)
                .filter(|a| *a != Action::Language)
                .collect()
        };
        let answers = |found: &[Action]| {
            let answer = |a: &&Action| matches!(a, Action::Reason(_));
            found.iter().filter(answer).count()
        };
        let all = actions(|_| {});
        assert_eq!(answers(&all), crate::reason::REASONS.len());
        for part in [Action::Note, Action::ToggleLogs, Action::LogsHelp] {
            assert!(all.contains(&part), "{part:?}");
        }
        // One button, which needs no answer.
        assert_eq!(all.last(), Some(&Action::Done));
        assert!(!all.contains(&Action::Close));
        // Something stayed: said first, and the field makes room for it.
        let less = actions(|r| {
            r.steam_open = 1;
        });
        assert!(answers(&less) == 9 && less.contains(&Action::ToggleLogs));
        // No room for the question either: what stayed is said.
        let full = actions(|r| {
            r.steam_open = 1;
            r.game_accounts = 3;
            r.everything = true;
            r.left = true;
        });
        assert_eq!(full, vec![Action::Close]);
        // What the open panel covers takes no presses; "Done" and "?" do.
        let help = actions(|r| r.help = true);
        assert!(answers(&help) < 9 && !help.contains(&Action::Note));
        assert!(help.contains(&Action::LogsHelp) && help.contains(&Action::Done));
    }

    /// Whatever can be pressed shows that it is pointed at, and shows a press in another
    /// way: on every screen, in both themes.
    #[test]
    fn everything_that_can_be_pressed_answers_the_pointer() {
        for (name, m) in all_samples() {
            let still = build(&m, &Rough);
            let actions: Vec<Action> = still.iter().filter_map(|i| i.action).collect();
            for action in actions {
                // Fields to type in show the caret instead.
                if matches!(
                    action,
                    Action::Note | Action::Words | Action::LanguageSearch
                ) {
                    continue;
                }
                let hover = build(
                    &Model {
                        hover: Some(action),
                        ..m.clone()
                    },
                    &Rough,
                );
                let pressed = build(
                    &Model {
                        hover: Some(action),
                        pressed: Some(action),
                        ..m.clone()
                    },
                    &Rough,
                );
                // The open list's button and the current language are lit already.
                let lit = m.picker.is_some() && action.in_language_list();
                assert!(lit || hover != still, "{name}: {action:?} pointed at");
                assert!(pressed != hover, "{name}: {action:?} pressed");
            }
        }
    }

    #[test]
    fn a_double_click_on_install_does_not_cancel_it() {
        use std::time::Duration;
        let at = |m: &Model, action: Action| {
            let items = build(m, &Rough);
            let item = items.iter().find(|i| i.action == Some(action)).unwrap();
            item.rect
        };
        // The two buttons share their place, which is why the time counts.
        let install = at(&sample(Lang::En, false, Screen::Main), Action::Install);
        let mut working = sample(Lang::En, false, Screen::Working);
        working.progress.cancellable = true;
        let cancel = at(&working, Action::Cancel);
        assert!(install.contains(cancel.x + cancel.w / 2.0, cancel.y + cancel.h / 2.0));
        assert!(cancel_too_soon(Duration::ZERO));
        assert!(cancel_too_soon(Duration::from_millis(1500)));
        assert!(!cancel_too_soon(Duration::from_secs(2)));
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
                Action::Done,
            ];
            if m.picker.is_some() {
                // The list is left by a language or by its button again.
                assert!(actions.iter().all(|a| a.in_language_list()), "{name}");
            } else if !matches!(m.screen, Screen::Opening | Screen::Mended) {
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
