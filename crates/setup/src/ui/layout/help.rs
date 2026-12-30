//! The screens behind "Something wrong? We can help": six tiles under the
//! uninstaller's question, and what each of them offers instead of the removal.

use super::{
    Align, BUTTON_H, BUTTON_Y, CONTENT_BOTTOM, CW, Color, Font, Icon, Kind, Out, Rect, Screen,
    Span, TOP, Weight, X, busy_screen, pressed_down, text, told_screen, under, words_field,
};
use crate::help::{Cure, Look, MANY, Reply, Topic, Verdict, When};
use crate::look::{Emote, Scene};
use crate::ui::Action;

/// A screen of the help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Help {
    /// The last game's crash and its fix; `first` when the uninstaller opened with it.
    Crash {
        first: bool,
    },
    /// The last game crashed and the launcher knows no fix: Fenek may read its log.
    Ask,
    /// No crash is seen: the player tells Fenek what does not work.
    Tell,
    /// Fenek reads.
    Reading,
    /// What he said ([`Known::reply`]).
    Told,
    Smooth,
    SignIn,
    NotBought,
    Friends,
    Hard,
    /// The launcher's file is looked up at VirusTotal.
    Scan,
    Virus(Scanned),
}

/// What became of the look at the launcher's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scanned {
    Verdict(Verdict),
    /// The file is the one we signed, but VirusTotal's word on it did not come.
    Signed,
    /// It is not the file we signed.
    Changed,
    /// Neither is known: no connection, and no signature to go by.
    Unknown,
}

/// What the help knows of this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    pub look: Look,
    /// When the last game started, and when VirusTotal's word was read.
    pub played: Option<When>,
    pub checked: Option<When>,
    /// The version of the launcher installed here.
    pub version: String,
    /// What came of asking Fenek.
    pub reply: Option<Reply>,
}

const TITLE: Font = Font::new(28.0, Weight::Bold);
const LEAD: Font = Font::new(16.0, Weight::Regular);
const SMALL: Font = Font::new(14.0, Weight::Regular);

/// The six tiles, three in a row, and the least height they take under long words.
const TILE: (f32, f32) = ((CW - 24.0) / 3.0, 64.0);
const LOW_TILE: f32 = 50.0;
/// Between the two rows.
const TILE_GAP: f32 = 12.0;
/// Their title, and its line with the gap under it.
const ASK: Font = Font::new(16.0, Weight::Semibold);
const ASK_H: f32 = 34.0;
const TILE_ART: [Emote; 6] = [
    Emote::Dizzy,
    Emote::Lag,
    Emote::Portal,
    Emote::Fistbump,
    Emote::Shield,
    Emote::Lost,
];

/// "Something wrong? We can help" with its six tiles in the room under `y`, when there is
/// enough of it.
pub(super) fn tiles(o: &mut Out, y: f32) {
    let h = TILE
        .1
        .min((CONTENT_BOTTOM - y - 6.0 - ASK_H - TILE_GAP) / 2.0);
    if h < LOW_TILE {
        return;
    }
    let t = o.m.theme;
    let y = (CONTENT_BOTTOM - ASK_H - TILE_GAP - 2.0 * h).min(y + 24.0);
    let title = o.m.lang.un().help.title;
    o.line(X, y, CW, title, ASK, t.text, Align::Start);
    let top = y + ASK_H;
    let words = &o.m.lang.un().leave[..TILE_ART.len()];
    let room = (TILE.0 - 62.0 - 8.0, h - 4.0);
    let font = fitting(o, words, room, &[14.0, 13.0, 12.0, 11.0], Weight::Semibold);
    for (i, (label, art)) in words.iter().zip(TILE_ART).enumerate() {
        let x = X + (i % 3) as f32 * (TILE.0 + 12.0);
        let rect = Rect::new(x, top + (i / 3) as f32 * (h + TILE_GAP), TILE.0, h);
        let rect = card(o, rect, Action::Tile(i as u8));
        let side = h - 16.0;
        emote(o, art, rect.x + (62.0 - side) / 2.0, rect.y + 8.0, side);
        let words = Rect::new(rect.x + 62.0, rect.y, room.0, rect.h);
        middle(
            o,
            words,
            vec![Span::plain(*label)],
            font,
            t.text,
            Align::Start,
        );
    }
}

/// The largest of `sizes` at which every one of `labels` fits `room`, each word whole.
fn fitting(o: &Out, labels: &[&str], room: (f32, f32), sizes: &[f32], weight: Weight) -> Font {
    let fits = |font: Font| {
        labels.iter().all(|label| {
            let one = |w: &str| o.measure.width(&[Span::plain(w)], font) <= room.0;
            label.split(' ').all(one)
                && o.measure.height(&[Span::plain(*label)], font, room.0) <= room.1
        })
    };
    let fonts = sizes.iter().map(|&size| Font::new(size, weight));
    let last = Font::new(sizes[sizes.len() - 1], weight);
    fonts.into_iter().find(|f| fits(*f)).unwrap_or(last)
}

/// A card that can be pressed; where it is drawn now.
fn card(o: &mut Out, rect: Rect, action: Action) -> Rect {
    let t = o.m.theme;
    let (hover, pressed) = o.state(action);
    let rect = pressed_down(rect, pressed);
    let edge = match (pressed, hover) {
        (true, _) => t.accent,
        (_, true) => t.border_strong,
        _ => t.border,
    };
    let ground = Kind::Box {
        fill: Some(under(t, hover, pressed).unwrap_or(t.surface)),
        stroke: Some(edge),
        radius: 10.0,
    };
    o.push(rect, ground, Some(action), 10.0);
    rect
}

fn emote(o: &mut Out, emote: Emote, x: f32, y: f32, side: f32) {
    let kind = Kind::Picture(Scene::Emote(emote));
    o.push(Rect::new(x, y, side, side), kind, None, 0.0);
}

/// Words in the middle of `rect`'s height.
fn middle(o: &mut Out, rect: Rect, spans: Vec<Span>, font: Font, color: Color, align: Align) {
    let h = o.measure.height(&spans, font, rect.w).max(font.line());
    let words = Rect::new(rect.x, rect.y + (rect.h - h) / 2.0, rect.w, h);
    o.text(words, spans, font, color, align);
}

/// The screen's title, in one or two lines; where the content under it starts.
fn title(o: &mut Out, words: &str) -> f32 {
    let t = o.m.theme;
    let rect = Rect::new(X, TOP, CW, TITLE.line());
    let h = o.text(rect, vec![Span::plain(words)], TITLE, t.text, Align::Start);
    TOP + h + 20.0
}

/// The footer: "Back" and, quietly, "Uninstall" at the left, what to do at the right.
fn footer(o: &mut Out, back: bool, does: Option<(&str, Action)>) {
    o.rule();
    let font = Font::new(16.0, Weight::Semibold);
    let mut x = X + 8.0;
    if back {
        let label = o.m.lang.words().back;
        let w = o.button_w(label, font, 112.0);
        let rect = Rect::new(X, BUTTON_Y, w, BUTTON_H);
        o.button(rect, label, Action::Back, false, font);
        x = X + w + 20.0;
    }
    let remove = o.m.lang.un().remove;
    let muted = o.m.theme.muted;
    o.quiet_in(x, BUTTON_Y, Icon::Trash, remove, Action::Remove, muted);
    if let Some((label, action)) = does {
        o.footer_right(&[(label, action, true)]);
    }
}

/// A picture of Fenek beside what he says, from `y` down; where the words' bubble ends.
fn says(o: &mut Out, y: f32, who: Emote, side: f32, spans: Vec<Span>, font: Font) -> f32 {
    let t = o.m.theme;
    let left = X + side + 10.0;
    let w = X + CW - left;
    let pad = (20.0, 16.0);
    let h = o.measure.height(&spans, font, w - 2.0 * pad.0) + 2.0 * pad.1;
    let h = h.max(side - 38.0);
    emote(o, who, X - 4.0, y - 2.0, side);
    let bubble = Rect::new(left, y, w, h);
    o.push(
        Rect::new(left - 8.0, y + side / 2.0 - 18.0, 16.0, 16.0),
        Kind::Tail(t.hover),
        None,
        0.0,
    );
    o.fill(bubble, t.hover, 12.0);
    let words = Rect::new(left + pad.0, y, w - 2.0 * pad.0, h);
    middle(o, words, spans, font, t.text, Align::Start);
    bubble.bottom()
}

/// What a card is about: a block, a name and a line under it.
fn about(o: &mut Out, y: f32, name: &str, line: &str) -> f32 {
    const H: f32 = 60.0;
    let t = o.m.theme;
    let ground = Kind::Box {
        fill: Some(t.surface),
        stroke: Some(t.border),
        radius: 10.0,
    };
    o.push(Rect::new(X, y, CW, H), ground, None, 0.0);
    emote(o, Emote::Grass, X + 12.0, y + 12.0, 36.0);
    let nf = Font::new(16.0, Weight::Semibold);
    let sf = Font::new(13.0, Weight::Regular);
    let x = X + 60.0;
    let w = CW - 76.0;
    if line.is_empty() {
        o.line(
            x,
            y + (H - nf.line()) / 2.0,
            w,
            name,
            nf,
            t.text,
            Align::Start,
        );
    } else {
        let top = y + (H - nf.line() - sf.line()) / 2.0;
        o.line(x, top, w, name, nf, t.text, Align::Start);
        o.line(x, top + nf.line(), w, line, sf, t.muted, Align::Start);
    }
    y + H + 30.0
}

const SAYS: Font = Font::new(17.0, Weight::Regular);
/// Fenek beside a card.
const WHO: f32 = 150.0;

/// The last game's name, when it was played, and what stands under it.
fn game(o: &mut Out, y: f32, line: impl Fn(&Known) -> String) -> f32 {
    let known = &o.m.known;
    let name = known.look.game.as_ref().map_or("", |g| g.name.as_str());
    let line = line(known);
    about(o, y, name, &line)
}

/// The last game and when it was played.
fn last_game(o: &mut Out, y: f32) -> f32 {
    let lang = o.m.lang;
    game(o, y, |k| {
        k.played
            .as_ref()
            .map(|at| text::played(lang, at))
            .unwrap_or_default()
    })
}

/// A quiet line or two under Fenek's bubble or beside him.
fn aside(o: &mut Out, y: f32, words: &str) {
    let x = X + WHO + 10.0;
    let rect = Rect::new(x, y, X + CW - x, SMALL.line());
    let muted = o.m.theme.muted;
    o.text(rect, vec![Span::plain(words)], SMALL, muted, Align::Start);
}

/// The last game crashed: may Fenek read its log?
fn ask(o: &mut Out) {
    let u = &o.m.lang.un().help;
    let y = title(o, u.ask_title);
    let y = last_game(o, y);
    let words = vec![Span::plain(u.ask_says)];
    let y = says(o, y, Emote::Question, WHO, words, SAYS);
    aside(o, y + 16.0, u.ask_cut);
    footer(o, true, Some((u.ask_button, Action::AskFenek)));
}

/// Nothing broken is seen: what does not work, in the player's own words.
fn tell(o: &mut Out) {
    const H: f32 = 148.0;
    let u = &o.m.lang.un().help;
    let mut y = title(o, u.tell_title) - 10.0;
    let lead = Rect::new(X, y, CW, LEAD.line());
    let muted = o.m.theme.muted;
    let words = vec![Span::plain(u.tell_lead)];
    y += o.text(lead, words, LEAD, muted, Align::Start) + 28.0;
    emote(o, Emote::Question, X - 4.0, y, WHO);
    let left = X + WHO + 10.0;
    let field = Rect::new(left, y, X + CW - left, H);
    if let Some(r) = &o.m.removal {
        words_field(o, field, Action::Words, &r.words, u.tell_hint, r);
    }
    aside(o, field.bottom() + 12.0, u.tell_reads);
    footer(o, true, Some((u.ask_button, Action::AskFenek)));
}

/// The button for what Fenek named.
fn press(o: &Out, topic: Topic) -> &'static str {
    let un = o.m.lang.un();
    let u = &un.help;
    match topic {
        Topic::DisableMod => u.cure_disable,
        Topic::UpdateMod => u.cure_update,
        Topic::Memory | Topic::Graphics => u.cure_play,
        Topic::Java | Topic::Repair => un.fix,
        Topic::Smooth => u.smooth_on,
        Topic::Nick => u.bought_nick,
        Topic::Again => u.told_again,
        // The rest are places: the launcher shows where to press.
        _ => u.told_show,
    }
}

/// What Fenek said, or why he did not.
fn told(o: &mut Out) {
    let lang = o.m.lang;
    let u = &lang.un().help;
    let crashed = o.m.known.look.crashed();
    let chat = (u.told_chat, Action::Help(Topic::Fenek));
    let lead = match &o.m.known.reply {
        Some(Reply::Said(said)) => {
            let found = said.button.map(|t| (press(o, t), Action::Help(t)));
            let words = text::with_name(&said.cause, &said.name);
            let aside = match said.button {
                Some(Topic::DisableMod) => u.told_mod,
                Some(_) => u.told_wrong,
                None => "",
            };
            let title = if found.is_some() {
                u.told_title
            } else {
                u.unseen_title
            };
            return spoken(o, title, words, aside, found.unwrap_or(chat));
        }
        Some(Reply::Unseen) => {
            let words = vec![Span::plain(u.unseen_says)];
            return spoken(o, u.unseen_title, words, "", chat);
        }
        Some(Reply::Offline) => {
            let [_, lead] = u.unknown;
            told_screen(o, Scene::Oops, u.offline_title, lead, None);
            let again = (lang.words().retry, Action::AskFenek);
            return footer(o, true, Some(again));
        }
        _ if crashed => u.busy_crash,
        _ => u.busy_chat,
    };
    told_screen(o, Scene::Oops, u.busy_title, lead, None);
    let show = (u.told_show, Action::Help(Topic::Crash));
    footer(o, true, Some(if crashed { show } else { chat }));
}

/// Fenek's words with the last game over them, when they are about its crash.
fn spoken(
    o: &mut Out,
    title_words: &str,
    words: Vec<Span>,
    under: &str,
    does: (&'static str, Action),
) {
    let mut y = title(o, title_words);
    if o.m.known.look.crashed() {
        y = last_game(o, y);
    }
    let room = CONTENT_BOTTOM - y - 72.0;
    let w = CW - WHO - 10.0 - 40.0;
    let fits = |size: f32| {
        let font = Font::new(size, Weight::Regular);
        o.measure.height(&words, font, w) <= room
    };
    let size = [17.0, 16.0, 15.0, 14.0, 13.0]
        .into_iter()
        .find(|s| fits(*s));
    let font = Font::new(size.unwrap_or(12.0), Weight::Regular);
    let y = says(o, y, Emote::Think, WHO, words, font);
    aside(o, y + 16.0, under);
    footer(o, true, Some(does));
}

fn crash(o: &mut Out, first: bool) {
    let lang = o.m.lang;
    let u = &lang.un().help;
    let Some(cure) = o.m.known.look.cure() else {
        return footer(o, !first, None);
    };
    let y = title(o, u.crash_title);
    let y = last_game(o, y);
    says(o, y, Emote::Idea, WHO, text::cure(lang, cure), SAYS);
    let button = match cure {
        Cure::Add { .. } => u.cure_add,
        Cure::Update(_) => u.cure_update,
        Cure::Disable(_) => u.cure_disable,
        Cure::Memory | Cure::Graphics => u.cure_play,
        Cure::Java | Cure::Repair => lang.un().fix,
    };
    footer(o, !first, Some((button, Action::Help(Topic::CrashFix))));
}

fn smooth(o: &mut Out) {
    let lang = o.m.lang;
    let u = &lang.un().help;
    let y = title(o, u.smooth_title);
    let y = game(o, y, |k| {
        let fps = k.look.game.as_ref().and_then(|g| g.fps);
        k.played
            .as_ref()
            .map(|at| text::frames(lang, at, fps))
            .unwrap_or_default()
    });
    says(
        o,
        y,
        Emote::Lag,
        WHO,
        vec![Span::plain(u.smooth_says)],
        SAYS,
    );
    footer(o, true, Some((u.smooth_on, Action::Help(Topic::Smooth))));
}

fn not_bought(o: &mut Out) {
    let u = &o.m.lang.un().help;
    let y = title(o, u.bought_title);
    let y = about(o, y, u.bought_account, u.bought_line);
    let words = text::marked(u.bought_says);
    let y = says(o, y, Emote::Hi, WHO, words, SAYS);
    // Under the bubble, from its edge.
    let font = Font::new(15.0, Weight::Semibold);
    let label = u.bought_other;
    let action = Action::Help(Topic::Account);
    let w = o.measure.width(&[Span::plain(label)], font).ceil() + 24.0;
    let (hover, pressed) = o.state(action);
    let t = o.m.theme;
    let rect = Rect::new(X + WHO + 10.0, y + 8.0, w.min(CW - WHO - 10.0), 36.0);
    let rect = pressed_down(rect, pressed);
    let ground = Kind::Box {
        fill: under(t, hover, pressed),
        stroke: pressed.then_some(t.accent),
        radius: 8.0,
    };
    o.push(rect, ground, Some(action), 8.0);
    let top = rect.y + (rect.h - font.line()) / 2.0;
    o.line(
        rect.x,
        top,
        rect.w,
        label,
        font,
        t.accent_text,
        Align::Center,
    );
    footer(o, true, Some((u.bought_nick, Action::Help(Topic::Nick))));
}

/// A question with three answers, each with what comes of it.
fn rows(o: &mut Out, ask: &str, answers: [(Emote, [&str; 2], Action); 3]) {
    const H: f32 = 88.0;
    let t = o.m.theme;
    let mut y = title(o, ask);
    let step = (H + 12.0).min((CONTENT_BOTTOM - y - H) / 2.0);
    for (art, [name, line], action) in answers {
        let rect = card(o, Rect::new(X, y, CW, H), action);
        emote(o, art, rect.x + 14.0, rect.y + 12.0, 64.0);
        let w = CW - 96.0 - 52.0;
        let nf = Font::new(17.0, Weight::Semibold);
        let x = rect.x + 96.0;
        let height = |s: &str, f: Font| o.measure.height(&[Span::plain(s)], f, w).max(f.line());
        let (nh, lh) = (height(name, nf), height(line, SMALL));
        let mut top = rect.y + (H - nh - lh - 2.0) / 2.0;
        let words = Rect::new(x, top, w, nh);
        top += o.text(words, vec![Span::plain(name)], nf, t.text, Align::Start) + 2.0;
        let words = Rect::new(x, top, w, lh);
        o.text(words, vec![Span::plain(line)], SMALL, t.muted, Align::Start);
        o.push(
            Rect::new(rect.right() - 36.0, rect.y + (H - 20.0) / 2.0, 20.0, 20.0),
            Kind::Icon {
                icon: Icon::Onward,
                color: t.muted,
            },
            None,
            0.0,
        );
        y += step;
    }
    footer(o, true, None);
}

fn hard(o: &mut Out) {
    const W: f32 = (CW - 12.0) / 2.0;
    const H: f32 = 136.0;
    let t = o.m.theme;
    let u = &o.m.lang.un().help;
    let mut y = title(o, u.hard_title) - 10.0;
    let lead = Rect::new(X, y, CW, LEAD.line());
    let words = vec![Span::plain(u.hard_lead)];
    y += o.text(lead, words, LEAD, t.muted, Align::Start) + 20.0;
    let h = H.min((CONTENT_BOTTOM - y - 12.0) / 2.0);
    let side = h - 60.0;
    let cards = [
        (Emote::Craft, Topic::Mods),
        (Emote::Highfive, Topic::Play),
        (Emote::Cool, Topic::Skin),
        (Emote::Question, Topic::Fenek),
    ];
    let font = fitting(
        o,
        &u.hard,
        (W - 16.0, 24.0),
        &[16.0, 15.0, 14.0, 13.0],
        Weight::Semibold,
    );
    for (i, ((art, topic), label)) in cards.into_iter().zip(u.hard).enumerate() {
        let x = X + (i % 2) as f32 * (W + 12.0);
        let top = y + (i / 2) as f32 * (h + 12.0);
        let rect = card(o, Rect::new(x, top, W, h), Action::Help(topic));
        emote(o, art, rect.x + (W - side) / 2.0, rect.y + 12.0, side);
        let top = rect.bottom() - 14.0 - font.line();
        o.line(
            rect.x + 8.0,
            top,
            W - 16.0,
            label,
            font,
            t.text,
            Align::Center,
        );
    }
    footer(o, true, None);
}

/// VirusTotal's yellow: a doubt, not an alarm.
const DOUBT: Color = Color::rgb(0x00ff_c93a);
/// The ring with its number.
const RING: f32 = 140.0;

fn verdict(o: &mut Out, v: Verdict) {
    let lang = o.m.lang;
    let u = &lang.un().help;
    let t = o.m.theme;
    let clean = v.flagged == 0;
    let (color, number) = match v.flagged {
        0 => (t.accent, t.accent),
        n if n < MANY => (DOUBT, t.text),
        _ => (t.danger_text, t.danger_text),
    };
    let words = if clean {
        u.clean_title.to_owned()
    } else {
        text::doubt(lang, v.flagged)
    };
    let y = title(o, &words);
    let ring = Rect::new(X + 8.0, y, RING, RING);
    o.push(ring, Kind::Ring { color, width: 12.0 }, None, 0.0);
    let nf = Font::new(52.0, Weight::Bold);
    let of = Font::new(15.0, Weight::Semibold);
    let top = y + (RING - nf.line() - of.line()) / 2.0 - 2.0;
    let count = v.flagged.to_string();
    o.line(ring.x, top, RING, &count, nf, number, Align::Center);
    let all = text::of_antiviruses(lang, v.clean + v.flagged);
    let under = top + nf.line() - 4.0;
    o.line(
        ring.x + 14.0,
        under,
        RING - 28.0,
        &all,
        of,
        t.muted,
        Align::Center,
    );
    let x = ring.right() + 28.0;
    let w = X + CW - x;
    let bf = Font::new(19.0, Weight::Semibold);
    let said = if clean {
        text::found_nothing(lang, v.clean)
    } else {
        text::others_clean(lang, v.clean)
    };
    let checked = o.m.known.checked.as_ref();
    let checked = checked
        .map(|at| text::checked(lang, &o.m.known.version, at))
        .unwrap_or_default();
    let height = |s: &str, f: Font| o.measure.height(&[Span::plain(s)], f, w).max(f.line());
    let (sh, ch) = (height(&said, bf), height(&checked, SMALL));
    let mut top = y + (RING - sh - 6.0 - ch) / 2.0;
    let rect = Rect::new(x, top, w, sh);
    top += o.text(rect, vec![Span::plain(said)], bf, t.text, Align::Start) + 6.0;
    let rect = Rect::new(x, top, w, ch);
    o.text(
        rect,
        vec![Span::plain(checked)],
        SMALL,
        t.muted,
        Align::Start,
    );
    let (who, says_words) = if clean {
        (Emote::Wink, u.clean_says)
    } else {
        (Emote::Think, u.doubt_says)
    };
    let words = text::marked(says_words);
    // A title of two lines leaves less room above the buttons.
    let y = y + RING + 28.0;
    let side = 126.0_f32.min(CONTENT_BOTTOM - y + 2.0);
    says(o, y, who, side, words, LEAD);
    let button = if clean { u.clean_open } else { u.doubt_open };
    footer(o, true, Some((button, Action::VirusTotal)));
}

fn virus(o: &mut Out, scanned: Scanned) {
    let u = &o.m.lang.un().help;
    let (scene, [title, lead], does) = match scanned {
        Scanned::Verdict(v) => return verdict(o, v),
        Scanned::Signed => (Scene::Done, u.signed, (u.signed_more, Action::Safety)),
        Scanned::Changed => (Scene::Oops, u.changed, (u.changed_fix, Action::Mend)),
        Scanned::Unknown => (
            Scene::Oops,
            u.unknown,
            (o.m.lang.words().retry, Action::Tile(super::VIRUS_TILE)),
        ),
    };
    told_screen(o, scene, title, lead, None);
    footer(o, true, Some(does));
}

pub(super) fn screen(o: &mut Out, help: Help) {
    let u = &o.m.lang.un().help;
    match help {
        Help::Crash { first } => crash(o, first),
        Help::Ask => ask(o),
        Help::Tell => tell(o),
        Help::Reading => {
            let status = if o.m.known.look.crashed() {
                u.reading_crash
            } else {
                u.reading
            };
            let scene = Scene::Emote(Emote::Nerdy);
            busy_screen(o, scene, 180.0, u.reading_title, None, status);
            footer(o, true, None);
        }
        Help::Told => told(o),
        Help::Smooth => smooth(o),
        Help::NotBought => not_bought(o),
        Help::SignIn => rows(
            o,
            u.sign_title,
            [
                (Emote::Grass, u.sign_bought, Action::NotBought),
                (Emote::Clock, u.sign_ends, Action::Help(Topic::Code)),
                (Emote::Think, u.sign_password, Action::Password),
            ],
        ),
        Help::Friends => rows(
            o,
            u.friends_title,
            [
                (
                    Emote::Globe,
                    u.friends_join,
                    Action::Help(Topic::FriendJoin),
                ),
                (
                    Emote::Backpack,
                    u.friends_mods,
                    Action::Help(Topic::FriendMods),
                ),
                (
                    Emote::Hi,
                    u.friends_invite,
                    Action::Help(Topic::FriendInvite),
                ),
            ],
        ),
        Help::Hard => hard(o),
        Help::Scan => {
            let [title, status] = u.scan;
            busy_screen(o, Scene::Emote(Emote::Shield), 180.0, title, None, status);
            footer(o, true, None);
        }
        Help::Virus(scanned) => virus(o, scanned),
    }
}

/// Where a tile leads, as far as the window knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leads {
    To(Screen),
    /// The launcher itself shows the place.
    Launcher(Topic),
}

/// Where the tile `i` leads with what is `known`.
pub fn leads(i: u8, look: &Look) -> Option<Leads> {
    let to = |help| Leads::To(Screen::Help(help));
    Some(match i {
        0 if look.cure().is_some() => to(Help::Crash { first: false }),
        0 => to(asks(look)),
        // Nothing was played, or the smoother game is on already: Fenek asks further.
        1 if look.game.as_ref().is_some_and(|g| !g.smooth) => to(Help::Smooth),
        1 => Leads::Launcher(Topic::Fenek),
        2 if look.not_bought => to(Help::NotBought),
        2 => to(Help::SignIn),
        3 => to(Help::Friends),
        super::VIRUS_TILE => to(Help::Scan),
        5 => to(Help::Hard),
        _ => return None,
    })
}

/// How Fenek is asked: about the crash, or in the player's own words.
fn asks(look: &Look) -> Help {
    if look.crashed() {
        Help::Ask
    } else {
        Help::Tell
    }
}

/// The screen "Back" goes to: the question, and for a card under a question that one.
pub fn back(help: Help, look: &Look) -> Screen {
    match help {
        Help::Reading | Help::Told => Screen::Help(asks(look)),
        Help::NotBought if !look.not_bought => Screen::Help(Help::SignIn),
        _ => Screen::Remove,
    }
}

/// Every state of the help, for the tests of `layout.rs` and the pictures.
#[cfg(test)]
pub(super) fn samples(lang: super::Lang, dark: bool) -> Vec<(&'static str, super::Model)> {
    use crate::help::{Game, Said};

    let game = |cure: Option<Cure>| Game {
        name: "Create Technic".into(),
        version: "1.21.1".into(),
        loader: "Fabric".into(),
        at: 1_798_438_545,
        crashed: cure.is_some(),
        cure,
        fps: Some(24),
        smooth: false,
    };
    let at = |help, cure, played| {
        let mut m = super::tests::removal_sample(lang, dark, Screen::Help(help), |_| {});
        m.known = Known {
            look: Look {
                game: Some(game(cure)),
                not_bought: false,
            },
            played: Some(played),
            checked: Some(When::Yesterday("18:40".into())),
            version: "1.2.10".into(),
            reply: None,
        };
        m
    };
    let yesterday = || When::Yesterday("18:40".into());
    let crash = |first, cure| at(Help::Crash { first }, Some(cure), yesterday());
    let virus = |scanned| at(Help::Virus(scanned), None, yesterday());
    let verdict = |clean, flagged| {
        virus(Scanned::Verdict(Verdict {
            clean,
            flagged,
            checked: 1_798_400_000,
        }))
    };
    let mod_name = || "Sodium Extra".to_owned();
    let mut asked = vec![];
    let mut ask = |name, help, crashed: bool, edit: &dyn Fn(&mut super::Model)| {
        let mut m = at(help, None, yesterday());
        if let Some(game) = &mut m.known.look.game {
            game.crashed = crashed;
        }
        edit(&mut m);
        asked.push((name, m));
    };
    let said = |button, name: &str, cause: &str| {
        Reply::Said(Said {
            cause: cause.into(),
            button,
            about: String::new(),
            name: name.into(),
        })
    };
    let weather = "The mod Storm Weather crashes the game: it went down when the rain started. The button turns it off and starts the game.";
    let several = "The game didn’t start: one of the mods was made for a newer mod loader than yours. We can’t see which one. On the mods page you can update them.";
    let slow =
        "The game runs, but it’s slow: 24 frames per second. The button turns on smooth play.";
    let hidden = "The game closed by itself during the last start, but its log doesn’t show why.";
    let typed = "I press Play, the window goes away at once and nothing has happened for two days";
    let off = said(Some(Topic::DisableMod), "Storm Weather", weather);
    let reply = |r: Reply| move |m: &mut super::Model| m.known.reply = Some(r.clone());
    ask("help-ask", Help::Ask, true, &|_| {});
    ask("help-tell", Help::Tell, false, &|_| {});
    ask("help-tell-typed", Help::Tell, false, &|m| {
        if let Some(r) = &mut m.removal {
            r.words = typed.into();
            r.typing = true;
            r.caret = true;
        }
    });
    ask("help-reading", Help::Reading, true, &|_| {});
    ask("help-reading-words", Help::Reading, false, &|_| {});
    ask("help-told-mod", Help::Told, true, &reply(off));
    let mods = said(Some(Topic::Mods), "", several);
    ask("help-told-mods", Help::Told, true, &reply(mods));
    let smooth = said(Some(Topic::Smooth), "", slow);
    ask("help-told-smooth", Help::Told, false, &reply(smooth));
    ask(
        "help-told-hidden",
        Help::Told,
        true,
        &reply(said(None, "", hidden)),
    );
    ask("help-told-unseen", Help::Told, false, &reply(Reply::Unseen));
    ask(
        "help-told-offline",
        Help::Told,
        true,
        &reply(Reply::Offline),
    );
    ask("help-told-busy", Help::Told, true, &reply(Reply::Busy));
    ask(
        "help-told-busy-words",
        Help::Told,
        false,
        &reply(Reply::Busy),
    );
    let mut all = vec![
        (
            "help-crash-add",
            crash(
                true,
                Cure::Add {
                    about: "Iris Shaders".into(),
                    needs: "Sodium".into(),
                },
            ),
        ),
        ("help-crash-update", crash(false, Cure::Update(mod_name()))),
        (
            "help-crash-disable",
            crash(false, Cure::Disable(mod_name())),
        ),
        ("help-crash-memory", crash(false, Cure::Memory)),
        ("help-crash-java", crash(false, Cure::Java)),
        ("help-crash-graphics", crash(true, Cure::Graphics)),
        ("help-crash-repair", crash(false, Cure::Repair)),
        ("help-smooth", at(Help::Smooth, None, yesterday())),
        (
            "help-smooth-old",
            at(Help::Smooth, None, When::Date("20 May 2026".into())),
        ),
        ("help-sign-in", at(Help::SignIn, None, yesterday())),
        ("help-not-bought", at(Help::NotBought, None, yesterday())),
        ("help-friends", at(Help::Friends, None, yesterday())),
        ("help-hard", at(Help::Hard, None, yesterday())),
        ("help-scan", at(Help::Scan, None, yesterday())),
        ("help-virus-0", verdict(70, 0)),
        ("help-virus-1", verdict(69, 1)),
        ("help-virus-12", verdict(58, 12)),
        ("help-virus-changed", virus(Scanned::Changed)),
        ("help-virus-signed", virus(Scanned::Signed)),
        ("help-virus-unknown", virus(Scanned::Unknown)),
    ];
    all.append(&mut asked);
    all
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Rough, removal_sample};
    use super::super::{Item, Lang, Model, Removal, build};
    use super::*;

    fn items(m: &Model) -> Vec<Item> {
        build(m, &Rough)
    }

    fn actions(m: &Model) -> Vec<Action> {
        items(m).iter().filter_map(|i| i.action).collect()
    }

    #[test]
    fn the_question_has_the_tiles_while_there_is_room() {
        let tiles = |edit: fn(&mut Removal)| {
            let m = removal_sample(Lang::Ru, false, Screen::Remove, edit);
            let tile = |a: &&Action| matches!(a, Action::Tile(_));
            actions(&m).iter().filter(tile).count()
        };
        assert_eq!(tiles(|_| {}), 6);
        assert_eq!(tiles(|r| r.erasable = false), 6);
        // What is said of everything going, or of the running game, comes first.
        assert_eq!(tiles(|r| r.everything = true), 0);
        assert_eq!(tiles(|r| r.game = true), 0);
    }

    /// Every tile leads somewhere, whatever is known, and never to an empty card.
    #[test]
    fn every_tile_leads_somewhere() {
        let mut look = Look::default();
        for i in 0..6 {
            assert!(leads(i, &look).is_some(), "{i}");
        }
        assert_eq!(leads(6, &look), None);
        assert_eq!(leads(0, &look), Some(Leads::To(Screen::Help(Help::Tell))));
        assert_eq!(leads(1, &look), Some(Leads::Launcher(Topic::Fenek)));
        let sample = samples(Lang::En, false).swap_remove(0).1;
        look = sample.known.look;
        let crash = Leads::To(Screen::Help(Help::Crash { first: false }));
        assert_eq!(leads(0, &look), Some(crash));
        assert_eq!(leads(1, &look), Some(Leads::To(Screen::Help(Help::Smooth))));
        look.not_bought = true;
        let bought = Help::NotBought;
        assert_eq!(leads(2, &look), Some(Leads::To(Screen::Help(bought))));
        assert_eq!(back(bought, &look), Screen::Remove);
        look.not_bought = false;
        assert_eq!(back(bought, &look), Screen::Help(Help::SignIn));
        let game = look.game.as_mut().unwrap();
        game.cure = None;
        game.smooth = true;
        // Crashed and no fix is known: Fenek is asked, and "Back" leads to his question.
        assert_eq!(leads(0, &look), Some(Leads::To(Screen::Help(Help::Ask))));
        for help in [Help::Reading, Help::Told] {
            assert_eq!(back(help, &look), Screen::Help(Help::Ask));
            assert_eq!(back(help, &Look::default()), Screen::Help(Help::Tell));
        }
        assert_eq!(leads(1, &look), Some(Leads::Launcher(Topic::Fenek)));
    }

    #[test]
    fn every_help_offers_something_and_the_way_out() {
        for (name, m) in samples(Lang::Ru, false) {
            let found = actions(&m);
            let first = matches!(m.screen, Screen::Help(Help::Crash { first: true }));
            assert!(found.contains(&Action::Remove), "{name}");
            assert_eq!(found.contains(&Action::Back), !first, "{name}");
            let help = |a: &Action| {
                !matches!(
                    a,
                    Action::Remove | Action::Back | Action::Language | Action::Minimize
                ) && *a != Action::Close
            };
            let waits = matches!(m.screen, Screen::Help(Help::Scan | Help::Reading));
            assert_eq!(found.iter().any(help), !waits, "{name}: {found:?}");
        }
    }
}
