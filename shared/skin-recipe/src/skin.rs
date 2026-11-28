//! Skins from recipes. A model never
//! draws pixels: it picks a body, a face, hair, clothes and colours from our
//! own parts, and this file draws the 64×64 skin. The same recipe always
//! gives the same picture, in the skins service and in the launcher.
//!
//! The parts follow what the skins players love have in common (the analysis
//! of the 1776 skinsdb skins): a front that mirrors, few colours in each part,
//! shading by a few tones of each colour rather than grain, hair and hats on
//! the outer layer, and a flat or a shaded style.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cape::{Rgb, color, contrast, hash01};

mod emblem;
mod hd;
mod more;
mod vary;
pub use emblem::{EMBLEM, INKS, emblem_ok};
pub use hd::{ANIMATIONS, SIZES, timing};
pub use vary::LOOK;

/// The picture's side.
pub const S: usize = 64;

pub const BODIES: [&str; 3] = ["human", "robot", "zombie"];
pub const ARMS: [&str; 2] = ["classic", "slim"];
pub const STYLES: [&str; 2] = ["flat", "shaded"];
pub const EYES: [&str; 10] = [
    "normal", "big", "small", "sleepy", "closed", "angry", "glow", "visor", "cat", "wink",
];
pub const MOUTHS: [&str; 6] = ["smile", "neutral", "open", "grin", "fangs", "none"];
pub const BROWS: [&str; 4] = ["none", "thin", "thick", "angry"];
pub const FACES: [&str; 10] = [
    "none",
    "blush",
    "freckles",
    "glasses",
    "sunglasses",
    "goggles",
    "mask",
    "eyepatch",
    "mustache",
    "beard",
];
pub const HAIRS: [&str; 16] = [
    "none",
    "buzz",
    "short",
    "side_part",
    "spiky",
    "curly",
    "bob",
    "long",
    "ponytail",
    "pigtails",
    "bun",
    "mohawk",
    "afro",
    "braid",
    "bangs",
    "swept",
];
pub const HEADWEAR: [&str; 18] = [
    "none",
    "cap",
    "beanie",
    "hood",
    "helmet",
    "open_helmet",
    "crown",
    "headphones",
    "cat_ears",
    "bandana",
    "headband",
    "wizard_hat",
    "straw_hat",
    "horns",
    "santa_hat",
    "chef_hat",
    "pirate_hat",
    "top_hat",
];
pub const TOPS: [&str; 16] = [
    "none",
    "tshirt",
    "longsleeve",
    "tank",
    "hoodie",
    "jacket",
    "coat",
    "sweater",
    "suit",
    "dress",
    "robe",
    "armor",
    "uniform",
    "vest",
    "kimono",
    "spacesuit",
];
pub const PATTERNS: [&str; 10] = [
    "plain", "stripes", "vstripes", "checks", "plaid", "camo", "dots", "emblem", "belt", "flowers",
];
pub const BOTTOMS: [&str; 9] = [
    "none", "pants", "jeans", "shorts", "skirt", "cargo", "leggings", "armor", "overalls",
];
pub const SHOES: [&str; 6] = [
    "none",
    "sneakers",
    "boots",
    "high_boots",
    "sandals",
    "metal",
];
pub const GLOVES: [&str; 4] = ["none", "gloves", "gauntlets", "wristbands"];
pub const EXTRAS: [&str; 10] = [
    "none",
    "scarf",
    "backpack",
    "necklace",
    "belt_bag",
    "cape_collar",
    "satchel",
    "tool_belt",
    "sash",
    "holster",
];
/// Ears over the head's sides or top (more.rs).
pub const EARS: [&str; 5] = ["none", "elf", "fox", "bunny", "bear"];
/// Wings drawn on the back and the backs of the arms: a skin has no
/// geometry of its own for them, so they lie flat on the back.
pub const WINGS: [&str; 4] = ["none", "angel", "bat", "fairy"];
/// A tail drawn on the back and the backs of the legs.
pub const TAILS: [&str; 5] = ["none", "fox", "cat", "devil", "dragon"];
/// One thing on one side only: real skins are seldom quite mirrored.
pub const ODDS: [&str; 7] = [
    "none",
    "one_glove",
    "arm_band",
    "shoulder_pad",
    "bandage",
    "knee_pad",
    "watch",
];

/// The colours of a recipe, each `#rrggbb`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    pub skin: String,
    pub hair: String,
    pub eyes: String,
    pub top: String,
    /// The second colour of the top: an undershirt, a collar, a pattern.
    pub top2: String,
    pub bottom: String,
    pub shoes: String,
    /// Small things: a belt, a tie, buttons, gloves, glasses, a hat's band.
    pub accent: String,
}

/// A recipe as the model writes it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub body: String,
    pub arms: String,
    pub style: String,
    pub eyes: String,
    pub mouth: String,
    pub brows: String,
    pub face: String,
    pub hair: String,
    pub headwear: String,
    pub top: String,
    pub pattern: String,
    pub bottom: String,
    pub shoes: String,
    pub gloves: String,
    pub extra: String,
    pub colors: Colors,
    pub seed: u32,
    /// The parts that came later: left out, none (as older recipes have).
    #[serde(default = "none", skip_serializing_if = "is_none")]
    pub ears: String,
    #[serde(default = "none", skip_serializing_if = "is_none")]
    pub wings: String,
    #[serde(default = "none", skip_serializing_if = "is_none")]
    pub tail: String,
    #[serde(default = "none", skip_serializing_if = "is_none")]
    pub odd: String,
    /// A chest print the model drew (emblem.rs): eight rows of eight inks,
    /// drawn when the pattern is `emblem`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emblem: Option<Vec<String>>,
    /// How it is drawn: 0 (left out) as the first parts were, so a kept
    /// recipe keeps its picture; `LOOK` adds the variants the seed picks
    /// (vary.rs). The service and the constructor write it, a model never.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub v: u8,
}

fn none() -> String {
    "none".to_owned()
}

fn is_none(name: &str) -> bool {
    name == "none"
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// Why a recipe is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A name not in our lists, a colour not `#rrggbb`, a number out of range,
    /// or a person without clothes.
    Field,
    /// Eyes, hair or clothes that would be lost against what is next to them.
    Contrast,
}

#[derive(Debug, Clone, Copy)]
struct Palette {
    skin: Rgb,
    hair: Rgb,
    eyes: Rgb,
    top: Rgb,
    top2: Rgb,
    bottom: Rgb,
    shoes: Rgb,
    accent: Rgb,
}

/// A recipe checked: its names known, its colours read.
#[derive(Debug, Clone)]
pub struct Checked {
    recipe: Recipe,
    palette: Palette,
}

/// Two colours a person tells apart at a glance (sum of channels).
const DISTINCT: i32 = 48;
/// Eyes against what is around them (WCAG's ratio).
const EYE_CONTRAST: f64 = 1.6;

fn known(list: &[&'static str], name: &str) -> bool {
    list.contains(&name)
}

impl Recipe {
    pub fn check(&self) -> std::result::Result<Checked, Refused> {
        let r = self;
        let names_known = known(&BODIES, &r.body)
            && known(&ARMS, &r.arms)
            && known(&STYLES, &r.style)
            && known(&EYES, &r.eyes)
            && known(&MOUTHS, &r.mouth)
            && known(&BROWS, &r.brows)
            && known(&FACES, &r.face)
            && known(&HAIRS, &r.hair)
            && known(&HEADWEAR, &r.headwear)
            && known(&TOPS, &r.top)
            && known(&PATTERNS, &r.pattern)
            && known(&BOTTOMS, &r.bottom)
            && known(&SHOES, &r.shoes)
            && known(&GLOVES, &r.gloves)
            && known(&EXTRAS, &r.extra)
            && known(&EARS, &r.ears)
            && known(&WINGS, &r.wings)
            && known(&TAILS, &r.tail)
            && known(&ODDS, &r.odd);
        if !names_known
            || r.seed > 99_999
            || r.v > LOOK
            || r.emblem.as_ref().is_some_and(|rows| !emblem_ok(rows))
        {
            return Err(Refused::Field);
        }
        // Only a robot goes without clothes.
        if r.body != "robot" && (r.top == "none" || r.bottom == "none") {
            return Err(Refused::Field);
        }
        let c = &r.colors;
        let (
            Some(skin),
            Some(hair),
            Some(eyes),
            Some(top),
            Some(top2),
            Some(bottom),
            Some(shoes),
            Some(accent),
        ) = (
            color(&c.skin),
            color(&c.hair),
            color(&c.eyes),
            color(&c.top),
            color(&c.top2),
            color(&c.bottom),
            color(&c.shoes),
            color(&c.accent),
        )
        else {
            return Err(Refused::Field);
        };
        let palette = Palette {
            skin,
            hair,
            eyes,
            top,
            top2,
            bottom,
            shoes,
            accent,
        };
        // The eyes stand out from what they lie on.
        let eyes_on = match r.eyes.as_str() {
            "normal" | "big" | "cat" | "wink" | "angry" => WHITE,
            _ => skin,
        };
        // A bright cyan on white is plain to see though its lightness is
        // close: a far hue counts as much as a far lightness.
        let eyes_seen =
            contrast(eyes, eyes_on) >= EYE_CONTRAST || eyes.distance(eyes_on) >= 3 * DISTINCT;
        if !matches!(r.eyes.as_str(), "closed") && !eyes_seen {
            return Err(Refused::Contrast);
        }
        // Hair, a top and a two-coloured pattern are seen apart.
        if r.hair != "none" && hair.distance(skin) < DISTINCT {
            return Err(Refused::Contrast);
        }
        if r.top != "none" && top.distance(skin) < DISTINCT {
            return Err(Refused::Contrast);
        }
        if two_coloured(&r.pattern) && top2.distance(top) < DISTINCT {
            return Err(Refused::Contrast);
        }
        Ok(Checked {
            recipe: self.clone(),
            palette,
        })
    }
}

fn two_coloured(pattern: &str) -> bool {
    matches!(
        pattern,
        "stripes" | "vstripes" | "checks" | "plaid" | "camo" | "dots"
    )
}

const WHITE: Rgb = Rgb(242, 240, 234);
const DARK: Rgb = Rgb(30, 26, 34);

/// What a pixel is painted with: a colour of the recipe (or a fixed one)
/// and a tone, lighter above 0 and darker below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Skin,
    Hair,
    Eyes,
    Top,
    Top2,
    Bottom,
    Shoes,
    Accent,
    White,
    Dark,
    Mouth,
    Blush,
}

impl Slot {
    /// What lies over what, for the shadow under an edge.
    fn rank(self) -> u8 {
        match self {
            Self::Skin | Self::Mouth | Self::Blush => 0,
            Self::Bottom => 1,
            Self::Top => 2,
            Self::Top2 | Self::Shoes => 3,
            Self::Accent => 4,
            Self::Hair => 5,
            Self::Eyes | Self::White | Self::Dark => 6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Px {
    slot: Slot,
    tone: i8,
}

const fn px(slot: Slot, tone: i8) -> Px {
    Px { slot, tone }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Head,
    Body,
    RArm,
    LArm,
    RLeg,
    LLeg,
}

const PARTS: [Part; 6] = [
    Part::Head,
    Part::Body,
    Part::RArm,
    Part::LArm,
    Part::RLeg,
    Part::LLeg,
];
const LIMBS: [Part; 4] = [Part::RArm, Part::LArm, Part::RLeg, Part::LLeg];
const ARM_PARTS: [Part; 2] = [Part::RArm, Part::LArm];
const LEG_PARTS: [Part; 2] = [Part::RLeg, Part::LLeg];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Right,
    Front,
    Left,
    Back,
}

const SIDES: [Side; 6] = [
    Side::Top,
    Side::Bottom,
    Side::Right,
    Side::Front,
    Side::Left,
    Side::Back,
];

/// Where a box starts in the file, on the base layer or the outer one.
fn origin(part: Part, over: bool) -> (usize, usize) {
    match (part, over) {
        (Part::Head, false) => (0, 0),
        (Part::Head, true) => (32, 0),
        (Part::Body, false) => (16, 16),
        (Part::Body, true) => (16, 32),
        (Part::RArm, false) => (40, 16),
        (Part::RArm, true) => (40, 32),
        (Part::LArm, false) => (32, 48),
        (Part::LArm, true) => (48, 48),
        (Part::RLeg, false) => (0, 16),
        (Part::RLeg, true) => (0, 32),
        (Part::LLeg, false) => (16, 48),
        (Part::LLeg, true) => (0, 48),
    }
}

/// Width, height and depth of a box.
fn size(part: Part, slim: bool) -> (usize, usize, usize) {
    match part {
        Part::Head => (8, 8, 8),
        Part::Body => (8, 12, 4),
        Part::RArm | Part::LArm => (if slim { 3 } else { 4 }, 12, 4),
        Part::RLeg | Part::LLeg => (4, 12, 4),
    }
}

/// A face of a box in the file: x, y, width, height.
pub fn rect(part: Part, side: Side, over: bool, slim: bool) -> (usize, usize, usize, usize) {
    let (x, y) = origin(part, over);
    let (w, h, d) = size(part, slim);
    match side {
        Side::Top => (x + d, y, w, d),
        Side::Bottom => (x + d + w, y, w, d),
        Side::Right => (x, y + d, d, h),
        Side::Front => (x + d, y + d, w, h),
        Side::Left => (x + d + w, y + d, d, h),
        Side::Back => (x + d + w + d, y + d, w, h),
    }
}

/// The two layers being painted.
struct Canvas {
    slim: bool,
    base: Vec<Option<Px>>,
    over: Vec<Option<Px>>,
}

impl Canvas {
    fn new(slim: bool) -> Self {
        Self {
            slim,
            base: vec![None; S * S],
            over: vec![None; S * S],
        }
    }

    fn dims(&self, part: Part, side: Side) -> (usize, usize) {
        let (_, _, w, h) = rect(part, side, false, self.slim);
        (w, h)
    }

    fn index(&self, over: bool, part: Part, side: Side, u: usize, v: usize) -> Option<usize> {
        let (x, y, w, h) = rect(part, side, over, self.slim);
        (u < w && v < h).then_some((y + v) * S + x + u)
    }

    fn put(&mut self, over: bool, part: Part, side: Side, u: usize, v: usize, p: Px) {
        if let Some(i) = self.index(over, part, side, u, v) {
            if over {
                self.over[i] = Some(p);
            } else {
                self.base[i] = Some(p);
            }
        }
    }

    fn get(&self, over: bool, part: Part, side: Side, u: usize, v: usize) -> Option<Px> {
        let i = self.index(over, part, side, u, v)?;
        if over { self.over[i] } else { self.base[i] }
    }

    /// The columns all round a box, from the front: front, left, back,
    /// right. A pattern drawn along them runs on without a seam.
    fn ring(&self, part: Part) -> Vec<(Side, usize)> {
        let (w, _, d) = size(part, self.slim);
        let mut cols = Vec::with_capacity(2 * (w + d));
        for (side, n) in [
            (Side::Front, w),
            (Side::Left, d),
            (Side::Back, w),
            (Side::Right, d),
        ] {
            for u in 0..n {
                cols.push((side, u));
            }
        }
        cols
    }

    /// Paints rows `rows` of a box all round with what `f` gives for the
    /// column (counted round from the front), the side and the row.
    fn around(
        &mut self,
        over: bool,
        part: Part,
        rows: std::ops::Range<usize>,
        f: impl Fn(usize, Side, usize, usize) -> Option<Px>,
    ) {
        let ring = self.ring(part);
        let (_, h, _) = size(part, self.slim);
        for v in rows.start..rows.end.min(h) {
            for (k, &(side, u)) in ring.iter().enumerate() {
                if let Some(p) = f(k, side, u, v) {
                    self.put(over, part, side, u, v, p);
                }
            }
        }
    }

    /// Takes a pixel off (on a canvas of one part's own, vary.rs).
    fn clear(&mut self, over: bool, part: Part, side: Side, u: usize, v: usize) {
        if let Some(i) = self.index(over, part, side, u, v) {
            if over {
                self.over[i] = None;
            } else {
                self.base[i] = None;
            }
        }
    }

    /// Paints with `f` on a clean canvas, then over this one, turned left
    /// for right when `flip`: what `f` draws on one side falls on the other.
    /// Unturned, it is the same as painting here.
    fn layer(&mut self, flip: bool, f: impl FnOnce(&mut Self)) {
        let mut own = Self::new(self.slim);
        f(&mut own);
        for over in [false, true] {
            for part in PARTS {
                for side in SIDES {
                    let (w, h) = self.dims(part, side);
                    for v in 0..h {
                        for u in 0..w {
                            let Some(p) = own.get(over, part, side, u, v) else {
                                continue;
                            };
                            if flip {
                                self.put(
                                    over,
                                    mirror_part(part),
                                    mirror_side(side),
                                    w - 1 - u,
                                    v,
                                    p,
                                );
                            } else {
                                self.put(over, part, side, u, v, p);
                            }
                        }
                    }
                }
            }
        }
    }

    /// The whole top (or bottom) of a box.
    fn cap(&mut self, over: bool, part: Part, side: Side, p: Px) {
        let (w, h) = self.dims(part, side);
        for v in 0..h {
            for u in 0..w {
                self.put(over, part, side, u, v, p);
            }
        }
    }
}

/// The same box seen in a mirror: the right arm is the left one.
fn mirror_part(part: Part) -> Part {
    match part {
        Part::RArm => Part::LArm,
        Part::LArm => Part::RArm,
        Part::RLeg => Part::LLeg,
        Part::LLeg => Part::RLeg,
        other => other,
    }
}

fn mirror_side(side: Side) -> Side {
    match side {
        Side::Right => Side::Left,
        Side::Left => Side::Right,
        other => other,
    }
}

/// The outer side of a limb: the right arm's is its right face.
fn outer(part: Part) -> Side {
    match part {
        Part::RArm | Part::RLeg => Side::Right,
        _ => Side::Left,
    }
}

/// A column of a front or back face counted from the outer edge of a limb.
fn from_outer(part: Part, side: Side, u: usize, w: usize) -> usize {
    let right = matches!(part, Part::RArm | Part::RLeg);
    match (side, right) {
        (Side::Front, true) | (Side::Back, false) => u,
        (Side::Front, false) | (Side::Back, true) => w - 1 - u,
        _ => u,
    }
}

impl Checked {
    fn r(&self) -> &Recipe {
        &self.recipe
    }

    fn shaded(&self) -> bool {
        self.r().style == "shaded"
    }

    /// Paints the whole recipe.
    fn paint(&self) -> Canvas {
        let mut c = Canvas::new(self.r().arms == "slim");
        self.skin(&mut c);
        let face = self.flips(vary::FACE);
        c.layer(face, |c| self.face(c));
        self.bottom(&mut c);
        self.bottom_detail(&mut c);
        self.shoes(&mut c);
        self.shoes_detail(&mut c);
        c.layer(self.flips(vary::TOP), |c| self.top(c));
        self.pattern(&mut c);
        if self.r().bottom == "overalls" {
            self.bib(&mut c);
        }
        self.top_detail(&mut c);
        self.emblem(&mut c);
        self.gloves(&mut c);
        self.odd(&mut c);
        c.layer(self.flips(vary::HAIR), |c| {
            self.hair(c);
            self.hair_detail(c);
        });
        c.layer(self.flips(vary::HAT), |c| {
            self.headwear(c);
            self.hat_detail(c);
        });
        c.layer(face, |c| self.face_over(c));
        self.ears(&mut c);
        c.layer(self.flips(vary::EXTRA), |c| self.extra(c));
        self.tail(&mut c);
        self.wings(&mut c);
        c
    }

    /// The bare body: skin everywhere, with a robot's plates or a zombie's
    /// patches.
    fn skin(&self, c: &mut Canvas) {
        let seed = self.r().seed;
        let body = self.r().body.as_str();
        for part in PARTS {
            for side in SIDES {
                let (w, h) = c.dims(part, side);
                for v in 0..h {
                    for u in 0..w {
                        let mut tone = 0;
                        match body {
                            "robot" if part != Part::Head || side != Side::Front => {
                                if v % 4 == 3 {
                                    tone = -1;
                                } else if u % 4 == 1 && v % 4 == 1 {
                                    tone = 1;
                                }
                            }
                            "robot" => {
                                if u == 0 || u == w - 1 || v == h - 1 {
                                    tone = -1;
                                }
                            }
                            "zombie" => {
                                let n = hash01(
                                    seed,
                                    (u / 2) as i64,
                                    (v / 2) as i64,
                                    part as i64 * 8 + side as i64,
                                );
                                if n < 0.16 {
                                    tone = -1;
                                }
                            }
                            _ => {}
                        }
                        c.put(false, part, side, u, v, px(Slot::Skin, tone));
                    }
                }
            }
        }
    }

    /// Eyes, brows, mouth and what is drawn on the face itself.
    fn face(&self, c: &mut Canvas) {
        let r = self.r();
        let h = Part::Head;
        let f = Side::Front;
        let mut set = |u: usize, v: usize, p: Px| c.put(false, h, f, u, v, p);
        let eye = px(Slot::Eyes, 0);
        let white = px(Slot::White, 0);
        let dark = px(Slot::Dark, 0);
        match r.eyes.as_str() {
            "normal" | "angry" => {
                for (white_at, iris_at) in [(1, 2), (6, 5)] {
                    set(white_at, 4, white);
                    set(white_at, 5, white);
                    set(iris_at, 4, px(Slot::Eyes, 1));
                    set(iris_at, 5, px(Slot::Eyes, -1));
                }
            }
            "wink" => {
                set(1, 4, white);
                set(1, 5, white);
                set(2, 4, px(Slot::Eyes, 1));
                set(2, 5, px(Slot::Eyes, -1));
                set(5, 5, dark);
                set(6, 5, dark);
                set(6, 4, dark);
            }
            "big" => {
                // Two pixels wide and three high with a glint toward the
                // nose, as anime faces are drawn.
                for (outer_at, inner_at) in [(1, 2), (6, 5)] {
                    set(outer_at, 3, dark);
                    set(inner_at, 3, dark);
                    set(outer_at, 4, px(Slot::Eyes, 1));
                    set(inner_at, 4, white);
                    set(outer_at, 5, px(Slot::Eyes, -1));
                    set(inner_at, 5, px(Slot::Eyes, 0));
                }
            }
            "small" => {
                set(2, 4, eye);
                set(5, 4, eye);
            }
            "sleepy" => {
                for u in [1, 2, 5, 6] {
                    set(u, 4, px(Slot::Skin, -2));
                }
                set(2, 5, eye);
                set(5, 5, eye);
            }
            "closed" => {
                for u in [1, 2, 5, 6] {
                    set(u, 4, dark);
                }
            }
            "glow" => {
                for u in [1, 2, 5, 6] {
                    set(u, 4, px(Slot::Eyes, 2));
                    set(u, 5, px(Slot::Eyes, 0));
                }
            }
            "visor" => {
                for u in 0..8 {
                    set(u, 3, px(Slot::Eyes, 1));
                    set(u, 4, eye);
                }
            }
            "cat" => {
                for v in [4, 5] {
                    set(1, v, eye);
                    set(2, v, dark);
                    set(5, v, dark);
                    set(6, v, eye);
                }
            }
            _ => {}
        }
        let brow = px(Slot::Hair, -1);
        match (r.brows.as_str(), r.eyes.as_str()) {
            (_, "angry") | ("angry", _) => {
                set(1, 2, brow);
                set(2, 3, brow);
                set(5, 3, brow);
                set(6, 2, brow);
            }
            (_, "visor" | "big" | "cat" | "glow") => {}
            ("thin", _) => {
                for u in [1, 2, 5, 6] {
                    set(u, 3, brow);
                }
            }
            ("thick", _) => {
                for u in [1, 2, 5, 6] {
                    set(u, 3, px(Slot::Hair, -2));
                }
                set(0, 3, px(Slot::Hair, -2));
                set(7, 3, px(Slot::Hair, -2));
            }
            _ => {}
        }
        let mouth = px(Slot::Mouth, 0);
        match r.mouth.as_str() {
            "smile" => {
                set(3, 7, mouth);
                set(4, 7, mouth);
                set(2, 6, px(Slot::Mouth, -1));
                set(5, 6, px(Slot::Mouth, -1));
            }
            "neutral" => {
                set(3, 6, px(Slot::Skin, -2));
                set(4, 6, px(Slot::Skin, -2));
            }
            "open" => {
                set(3, 6, dark);
                set(4, 6, dark);
                set(3, 7, mouth);
                set(4, 7, mouth);
            }
            "grin" => {
                for u in 2..6 {
                    set(u, 6, white);
                }
                set(3, 7, mouth);
                set(4, 7, mouth);
            }
            "fangs" => {
                for u in 2..6 {
                    set(u, 6, dark);
                }
                set(2, 7, white);
                set(5, 7, white);
            }
            _ => {}
        }
        match r.face.as_str() {
            "blush" => {
                for u in [0, 1, 6, 7] {
                    set(u, 6, px(Slot::Blush, 0));
                }
            }
            "freckles" => {
                for (u, v) in [(0, 5), (7, 5), (1, 6), (6, 6)] {
                    set(u, v, px(Slot::Skin, -2));
                }
            }
            "mask" => {
                for v in 6..8 {
                    for u in 0..8 {
                        set(u, v, px(Slot::Accent, if v == 6 { 1 } else { 0 }));
                    }
                }
                for side in [Side::Right, Side::Left] {
                    for u in 0..8 {
                        c.put(false, h, side, u, 6, px(Slot::Accent, -1));
                    }
                }
            }
            "eyepatch" => {
                set(5, 4, dark);
                set(6, 4, dark);
                set(5, 3, dark);
                set(6, 3, dark);
                set(5, 5, dark);
                set(6, 5, dark);
                for u in [0, 1, 2, 3, 4, 7] {
                    set(u, if u < 5 { 2 } else { 3 }, px(Slot::Dark, 1));
                }
            }
            "mustache" => {
                for u in 2..6 {
                    set(u, 6, px(Slot::Hair, 0));
                }
            }
            "beard" => {
                for u in 0..8 {
                    if !(3..5).contains(&u) {
                        set(u, 6, px(Slot::Hair, 0));
                    }
                    set(u, 7, px(Slot::Hair, if u % 2 == 0 { 0 } else { -1 }));
                }
                for u in [0, 7] {
                    set(u, 5, px(Slot::Hair, 0));
                }
                for side in [Side::Right, Side::Left] {
                    let (w, _) = c.dims(h, side);
                    for v in 5..8 {
                        for u in 0..w {
                            let near_front = match side {
                                Side::Right => u >= 4,
                                _ => u < 4,
                            };
                            if near_front {
                                c.put(false, h, side, u, v, px(Slot::Hair, 0));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Glasses, goggles and sunglasses sit on the outer layer of the face.
    fn face_over(&self, c: &mut Canvas) {
        let h = Part::Head;
        let frame = px(Slot::Accent, -1);
        match self.r().face.as_str() {
            "glasses" => {
                for u in [0, 3, 4, 7] {
                    c.put(true, h, Side::Front, u, 4, frame);
                }
                for u in 0..8 {
                    c.put(true, h, Side::Front, u, 3, frame);
                }
                for side in [Side::Right, Side::Left] {
                    for u in 0..8 {
                        c.put(true, h, side, u, 4, frame);
                    }
                }
            }
            "sunglasses" => {
                for u in 1..7 {
                    c.put(true, h, Side::Front, u, 4, px(Slot::Accent, -2));
                }
                c.put(true, h, Side::Front, 1, 4, px(Slot::Accent, 0));
                c.put(true, h, Side::Front, 5, 4, px(Slot::Accent, 0));
                for side in [Side::Right, Side::Left] {
                    for u in 0..8 {
                        c.put(true, h, side, u, 4, frame);
                    }
                }
            }
            "goggles" => {
                for side in [Side::Right, Side::Left, Side::Back] {
                    let (w, _) = c.dims(h, side);
                    for u in 0..w {
                        c.put(true, h, side, u, 3, frame);
                    }
                }
                for u in 0..8 {
                    c.put(true, h, Side::Front, u, 2, frame);
                    c.put(true, h, Side::Front, u, 5, frame);
                }
                for u in [0, 3, 4, 7] {
                    c.put(true, h, Side::Front, u, 3, frame);
                    c.put(true, h, Side::Front, u, 4, frame);
                }
                for u in [1, 2, 5, 6] {
                    c.put(true, h, Side::Front, u, 3, px(Slot::White, -1));
                    c.put(true, h, Side::Front, u, 4, px(Slot::Eyes, 1));
                }
            }
            _ => {}
        }
    }

    fn bottom(&self, c: &mut Canvas) {
        let kind = self.r().bottom.as_str();
        let b = |t: i8| Some(px(Slot::Bottom, t));
        for leg in LEG_PARTS {
            let out = outer(leg);
            match kind {
                "pants" | "cargo" | "overalls" | "leggings" => {
                    c.around(false, leg, 0..12, |_, side, u, v| {
                        if kind != "leggings" && side == out && u == 1 && v < 11 {
                            b(-1)
                        } else if kind == "cargo" && side == out && (4..7).contains(&v) {
                            b(if v == 4 { 1 } else { -1 })
                        } else if v == 11 && kind != "leggings" {
                            b(-1)
                        } else {
                            b(0)
                        }
                    });
                    c.cap(false, leg, Side::Top, px(Slot::Bottom, 0));
                }
                "jeans" => {
                    c.around(false, leg, 0..12, |_, side, u, v| {
                        let edge = from_outer(leg, side, u, 4);
                        if v == 11 || (side == out && u == 1) {
                            b(-1)
                        } else if (5..7).contains(&v)
                            && side == Side::Front
                            && (1..3).contains(&edge)
                        {
                            b(1)
                        } else if (u + v) % 3 == 0 && self.shaded() {
                            b(-1)
                        } else {
                            b(0)
                        }
                    });
                    c.cap(false, leg, Side::Top, px(Slot::Bottom, 0));
                }
                "shorts" => {
                    c.around(false, leg, 0..5, |_, _, _, v| {
                        b(if v == 4 { -1 } else { 0 })
                    });
                    c.cap(false, leg, Side::Top, px(Slot::Bottom, 0));
                }
                "skirt" => {
                    c.around(true, leg, 0..6, |_, _, u, v| {
                        if v == 5 && u % 2 == 0 {
                            None
                        } else {
                            b(if (u % 2 == 1) && v > 1 { -1 } else { 0 })
                        }
                    });
                    c.around(false, leg, 0..4, |_, _, _, _| b(-1));
                }
                "armor" => {
                    c.around(false, leg, 0..12, |_, _, u, v| {
                        if v == 5 || v == 6 {
                            b(1)
                        } else if v == 4 || v == 7 || v == 11 {
                            b(-1)
                        } else if u == 0 {
                            b(1)
                        } else {
                            b(0)
                        }
                    });
                    c.cap(false, leg, Side::Top, px(Slot::Bottom, 0));
                }
                _ => {}
            }
        }
    }

    fn shoes(&self, c: &mut Canvas) {
        let kind = self.r().shoes.as_str();
        let s = |t: i8| Some(px(Slot::Shoes, t));
        for leg in LEG_PARTS {
            match kind {
                "sneakers" => {
                    c.around(false, leg, 10..12, |_, side, u, v| {
                        if v == 11 {
                            Some(px(Slot::White, -1))
                        } else if side == Side::Front && (1..3).contains(&u) {
                            Some(px(Slot::White, 0))
                        } else {
                            s(0)
                        }
                    });
                }
                "boots" => {
                    c.around(false, leg, 9..12, |_, _, _, v| {
                        s(match v {
                            9 => 1,
                            11 => -1,
                            _ => 0,
                        })
                    });
                }
                "high_boots" => {
                    c.around(false, leg, 6..12, |_, _, _, v| {
                        s(match v {
                            6 => 1,
                            11 => -1,
                            _ => 0,
                        })
                    });
                }
                "sandals" => {
                    c.around(false, leg, 10..12, |_, side, u, v| {
                        if v == 11 {
                            s(-1)
                        } else if side == Side::Front && u == 1 {
                            s(0)
                        } else {
                            None
                        }
                    });
                }
                "metal" => {
                    c.around(false, leg, 9..12, |k, _, _, v| {
                        s(match v {
                            9 => 2,
                            11 => -1,
                            _ if k % 4 == 0 => 1,
                            _ => 0,
                        })
                    });
                }
                _ => {}
            }
            if kind != "none" {
                c.cap(false, leg, Side::Bottom, px(Slot::Shoes, -2));
            }
        }
    }

    /// Sleeves: how many rows of the arms a top covers.
    fn sleeves(&self) -> usize {
        match self.r().top.as_str() {
            "tshirt" | "dress" => 4,
            "tank" | "none" | "vest" => 0,
            _ => 12,
        }
    }

    fn top(&self, c: &mut Canvas) {
        let kind = self.r().top.as_str();
        if kind == "none" {
            return;
        }
        let t = |tone: i8| Some(px(Slot::Top, tone));
        let t2 = |tone: i8| Some(px(Slot::Top2, tone));
        let acc = |tone: i8| Some(px(Slot::Accent, tone));
        let b = Part::Body;
        // The body.
        c.around(false, b, 0..12, |_, side, u, v| match kind {
            "tank" if side == Side::Front && v == 0 && (2..6).contains(&u) => None,
            "tshirt" | "longsleeve" | "sweater" | "dress"
                if side == Side::Front && v == 0 && (3..5).contains(&u) =>
            {
                None
            }
            "jacket" | "suit" | "vest" if side == Side::Front && (3..5).contains(&u) => {
                if kind == "suit" && (1..9).contains(&v) {
                    acc(if v == 1 { 1 } else { 0 })
                } else {
                    t2(if v == 0 { -1 } else { 0 })
                }
            }
            "jacket" | "suit" if side == Side::Front && (u == 2 || u == 5) && v < 4 => t(1),
            "coat" | "uniform" if side == Side::Front && u == 4 && v % 3 == 1 => acc(0),
            "uniform" if side == Side::Front && (2..4).contains(&v) && (u == 1 || u == 6) => t(-1),
            "hoodie" if side == Side::Front && (8..11).contains(&v) && (2..6).contains(&u) => {
                t(if v == 8 { -1 } else { 0 })
            }
            "hoodie" if side == Side::Front && (1..4).contains(&v) && (u == 3 || u == 4) => t2(0),
            "hoodie" if side == Side::Back && v < 3 => t(if v == 2 { -1 } else { 1 }),
            "sweater" if v == 0 => t2(0),
            "sweater" if v % 2 == 1 => t(-1),
            "dress" | "robe" if v == 7 => acc(0),
            "kimono" if v == 7 || v == 8 => acc(if v == 7 { 0 } else { -1 }),
            "kimono" if side == Side::Front && u + v / 2 == 5 => t2(0),
            "armor" if v == 3 || v == 7 || v == 11 => t(-1),
            "armor"
                if side == Side::Front && (u == 1 || u == 6) && (v == 1 || v == 5 || v == 9) =>
            {
                acc(1)
            }
            "armor" if v < 3 => t(1),
            "spacesuit" if side == Side::Front && (3..6).contains(&v) && (2..6).contains(&u) => {
                if v == 4 && u % 2 == 0 {
                    acc(2)
                } else {
                    acc(-1)
                }
            }
            "spacesuit" if v == 8 => t2(0),
            "vest" if side == Side::Back || (side == Side::Front) => t(0),
            "vest" => t2(0),
            _ if v == 11 && !matches!(kind, "dress" | "robe" | "coat") => t(-1),
            _ => t(0),
        });
        c.cap(false, b, Side::Top, px(Slot::Top, 1));
        c.cap(false, b, Side::Bottom, px(Slot::Top, -2));
        // A chest pocket on one side, on one skin in three: real skins are
        // seldom quite mirrored.
        let seed = self.r().seed;
        if matches!(
            kind,
            "tshirt" | "longsleeve" | "jacket" | "coat" | "vest" | "suit" | "sweater"
        ) && seed.is_multiple_of(3)
            && self.r().pattern != "emblem"
        {
            let at = if seed.is_multiple_of(2) { 5 } else { 1 };
            for u in at..at + 2 {
                let edge = if kind == "suit" {
                    px(Slot::Accent, 0)
                } else {
                    px(Slot::Top, -2)
                };
                c.put(false, b, Side::Front, u, 3, edge);
                c.put(false, b, Side::Front, u, 4, px(Slot::Top, -1));
            }
        }
        // The arms.
        let rows = self.sleeves();
        for arm in ARM_PARTS {
            let out = outer(arm);
            let undershirt = kind == "vest";
            if undershirt {
                c.around(false, arm, 0..12, |_, _, _, v| {
                    t2(if v == 11 { -1 } else { 0 })
                });
                c.cap(false, arm, Side::Top, px(Slot::Top2, 1));
                continue;
            }
            if rows == 0 {
                continue;
            }
            c.around(false, arm, 0..rows, |_, side, _, v| match kind {
                "armor" if v < 3 => t(if v == 0 { 2 } else { 1 }),
                "armor" => t2(if v % 2 == 0 { 0 } else { -1 }),
                "uniform" if v == 0 && side == out => acc(0),
                "sweater" if v % 2 == 1 => t(-1),
                "robe" | "kimono" if v >= 10 => t2(0),
                "spacesuit" if v == 5 || v == 6 => t2(0),
                "hoodie" | "sweater" | "longsleeve" | "uniform" | "coat" if v == 11 => t(-1),
                _ if v + 1 == rows && rows < 12 => t(-1),
                _ => t(0),
            });
            c.cap(false, arm, Side::Top, px(Slot::Top, 1));
            if rows == 12 {
                c.cap(false, arm, Side::Bottom, px(Slot::Skin, -1));
            }
        }
        // Long clothes go on over the legs.
        let skirt_rows = match kind {
            "dress" => 7,
            "coat" => 6,
            "robe" => 11,
            "kimono" => 10,
            _ => 0,
        };
        for leg in LEG_PARTS {
            c.around(true, leg, 0..skirt_rows, |_, side, u, v| match kind {
                "coat" if side == Side::Front && from_outer(leg, side, u, 4) == 3 => None,
                "dress" if v + 1 == skirt_rows && u % 2 == 0 => t(-1),
                _ if v + 1 == skirt_rows => t2(0),
                _ => t(if u % 3 == 2 && self.shaded() { -1 } else { 0 }),
            });
        }
    }

    /// A pattern on the top's own colour, on the body and the sleeves.
    fn pattern(&self, c: &mut Canvas) {
        let r = self.r();
        let seed = r.seed;
        let kind = r.pattern.as_str();
        if kind == "plain" || r.top == "none" {
            return;
        }
        let mut parts = vec![(false, Part::Body)];
        for arm in ARM_PARTS {
            parts.push((false, arm));
        }
        if matches!(r.top.as_str(), "dress" | "robe" | "kimono" | "coat") {
            for leg in LEG_PARTS {
                parts.push((true, leg));
            }
        }
        for (over, part) in parts {
            let ring = c.ring(part);
            let (_, h, _) = size(part, c.slim);
            for v in 0..h {
                for (k, &(side, u)) in ring.iter().enumerate() {
                    let Some(p) = c.get(over, part, side, u, v) else {
                        continue;
                    };
                    if p.slot != Slot::Top {
                        continue;
                    }
                    let second = |tone: i8| px(Slot::Top2, tone);
                    let n = match kind {
                        "stripes" => (v / 2 % 2 == 1).then_some(second(0)),
                        "vstripes" => (k / 2 % 2 == 1).then_some(second(0)),
                        "checks" => ((k / 2 + v / 2) % 2 == 1).then_some(second(0)),
                        "plaid" => {
                            let a = k % 4 == 1;
                            let b = v % 4 == 1;
                            match (a, b) {
                                (true, true) => Some(second(-1)),
                                (true, false) | (false, true) => Some(second(0)),
                                _ => None,
                            }
                        }
                        "camo" => {
                            let n = hash01(seed, (k / 2) as i64, (v / 2) as i64, part as i64);
                            if n < 0.3 {
                                Some(second(0))
                            } else if n > 0.78 {
                                Some(px(Slot::Top, -2))
                            } else {
                                None
                            }
                        }
                        "dots" => {
                            let off = if v / 2 % 2 == 0 { 0 } else { 2 };
                            (v % 2 == 1 && (k + off) % 4 == 1).then_some(second(0))
                        }
                        "flowers" => {
                            let n = hash01(seed, k as i64, v as i64, part as i64 + 20);
                            (n < 0.07).then_some(px(Slot::Accent, 1))
                        }
                        _ => None,
                    };
                    if let Some(n) = n {
                        c.put(over, part, side, u, v, n);
                    }
                }
            }
        }
        let b = Part::Body;
        match kind {
            // The model's own print is drawn over the chest (emblem.rs).
            "emblem" if r.emblem.is_none() => {
                let shapes: [[&str; 3]; 4] = [
                    [".##.", "####", ".##."],
                    ["#..#", ".##.", "#..#"],
                    ["#.#.", "####", ".#.."],
                    [".#..", "###.", ".#.."],
                ];
                let shape = shapes[(seed % 4) as usize];
                for (dv, row) in shape.iter().enumerate() {
                    for (du, ch) in row.bytes().enumerate() {
                        if ch == b'#' {
                            c.put(false, b, Side::Front, 2 + du, 3 + dv, px(Slot::Accent, 0));
                        }
                    }
                }
            }
            "belt" => {
                c.around(false, b, 9..10, |_, side, u, _| {
                    Some(if side == Side::Front && (3..5).contains(&u) {
                        px(Slot::Accent, 2)
                    } else {
                        px(Slot::Accent, -1)
                    })
                });
            }
            _ => {}
        }
    }

    /// The bib and straps of overalls, over the top.
    fn bib(&self, c: &mut Canvas) {
        let b = Part::Body;
        let o = |t: i8| Some(px(Slot::Bottom, t));
        c.around(false, b, 0..12, |_, side, u, v| match side {
            Side::Front if v >= 5 && (1..7).contains(&u) => o(if v == 5 { 1 } else { 0 }),
            Side::Front if v < 5 && (u == 1 || u == 6) => o(0),
            Side::Front if v == 5 => o(-1),
            Side::Back if (u == 2 || u == 5) && v < 8 => o(0),
            _ if v >= 9 => o(0),
            _ => None,
        });
        c.put(false, b, Side::Front, 1, 4, px(Slot::Accent, 1));
        c.put(false, b, Side::Front, 6, 4, px(Slot::Accent, 1));
    }

    fn gloves(&self, c: &mut Canvas) {
        let kind = self.r().gloves.as_str();
        let a = |t: i8| Some(px(Slot::Accent, t));
        for arm in ARM_PARTS {
            match kind {
                "gloves" => {
                    c.around(false, arm, 10..12, |_, _, _, v| {
                        a(if v == 10 { 1 } else { 0 })
                    });
                    c.cap(false, arm, Side::Bottom, px(Slot::Accent, -1));
                }
                "gauntlets" => {
                    c.around(false, arm, 8..12, |k, _, _, v| {
                        a(match v {
                            8 => 2,
                            _ if k % 3 == 0 => 1,
                            11 => -1,
                            _ => 0,
                        })
                    });
                    c.cap(false, arm, Side::Bottom, px(Slot::Accent, -1));
                }
                "wristbands" => {
                    c.around(false, arm, 9..10, |_, _, _, _| a(0));
                }
                _ => {}
            }
        }
    }

    /// How far hair comes down: on the front column by column, on the
    /// sides and at the back, and whether it also has the outer layer.
    fn hair_shape(&self) -> Option<([usize; 8], usize, usize)> {
        Some(match self.r().hair.as_str() {
            "buzz" => ([1; 8], 2, 3),
            "short" | "spiky" | "mohawk" | "bun" | "ponytail" => ([4, 2, 2, 2, 2, 2, 2, 4], 5, 5),
            "side_part" => ([4, 3, 3, 3, 2, 1, 2, 4], 5, 5),
            "curly" => ([3, 2, 3, 2, 2, 3, 2, 3], 5, 6),
            "bob" | "pigtails" | "braid" => ([7, 2, 2, 2, 2, 2, 2, 7], 8, 8),
            "long" => ([8, 3, 2, 2, 2, 2, 3, 8], 8, 8),
            "afro" => ([3, 3, 3, 3, 3, 3, 3, 3], 6, 8),
            "bangs" => ([8, 3, 4, 3, 3, 4, 3, 8], 8, 8),
            "swept" => ([4, 3, 3, 2, 2, 1, 1, 3], 5, 6),
            _ => return None,
        })
    }

    fn hair(&self, c: &mut Canvas) {
        let Some((fringe, sides, back)) = self.hair_shape() else {
            return;
        };
        let kind = self.r().hair.as_str();
        let shaded = self.shaded();
        let h = Part::Head;
        let curly = matches!(kind, "curly" | "afro");
        let tone = move |u: usize, v: usize| -> i8 {
            if curly {
                if (u / 2 + v / 2).is_multiple_of(2) {
                    0
                } else {
                    -1
                }
            } else if v == 0 && shaded {
                1
            } else if shaded && (u + 2 * v).is_multiple_of(5) {
                -1
            } else {
                0
            }
        };
        let hp = |u: usize, v: usize| px(Slot::Hair, tone(u, v));
        // The top of the head.
        if kind == "mohawk" {
            for v in 0..8 {
                for u in 3..5 {
                    c.put(false, h, Side::Top, u, v, hp(u, v));
                }
            }
            for v in 0..2 {
                for u in 3..5 {
                    c.put(false, h, Side::Front, u, v, hp(u, v));
                }
            }
            for v in 0..5 {
                for u in 3..5 {
                    c.put(false, h, Side::Back, u, v, hp(u, v));
                }
            }
            return;
        }
        for v in 0..8 {
            for u in 0..8 {
                c.put(false, h, Side::Top, u, v, hp(u, v));
            }
        }
        for (u, &n) in fringe.iter().enumerate() {
            for v in 0..n {
                let edge = v + 1 == n && n < 8;
                let p = if edge { px(Slot::Hair, -1) } else { hp(u, v) };
                c.put(false, h, Side::Front, u, v, p);
            }
        }
        for side in [Side::Right, Side::Left] {
            for v in 0..sides {
                for u in 0..8 {
                    // Sideburns stop short of the face.
                    let near_face = match side {
                        Side::Right => u == 7,
                        _ => u == 0,
                    };
                    if v + 1 >= sides && near_face && sides < 8 {
                        continue;
                    }
                    c.put(false, h, side, u, v, hp(u, v));
                }
            }
        }
        for v in 0..back {
            for u in 0..8 {
                c.put(false, h, Side::Back, u, v, hp(u, v));
            }
        }
        // The outer layer gives the hair its volume.
        let o = |t: i8| px(Slot::Hair, t);
        match kind {
            "spiky" => {
                for u in 0..8 {
                    if u % 2 == 0 {
                        c.put(true, h, Side::Front, u, 0, o(1));
                        c.put(true, h, Side::Back, u, 0, o(0));
                    }
                }
                for v in 0..8 {
                    for u in 0..8 {
                        if (u + v) % 2 == 0 {
                            c.put(true, h, Side::Top, u, v, o(1));
                        }
                    }
                }
            }
            "afro" | "curly" => {
                let rows = if kind == "afro" { 8 } else { 6 };
                for side in [Side::Right, Side::Left, Side::Back] {
                    for v in 0..rows {
                        for u in 0..8 {
                            if (u + v) % 3 != 1 {
                                c.put(true, h, side, u, v, o(tone(u, v)));
                            }
                        }
                    }
                }
                c.cap(true, h, Side::Top, o(0));
                for u in 0..8 {
                    c.put(true, h, Side::Front, u, 0, o(0));
                    if kind == "afro" && u % 2 == 0 {
                        c.put(true, h, Side::Front, u, 1, o(-1));
                    }
                }
            }
            "long" | "bangs" | "braid" => {
                let b = Part::Body;
                if kind == "braid" {
                    for v in 0..11 {
                        for u in 3..5 {
                            c.put(
                                true,
                                b,
                                Side::Back,
                                u,
                                v,
                                o(if (u + v) % 2 == 0 { 0 } else { -1 }),
                            );
                        }
                    }
                    c.put(true, b, Side::Back, 3, 11, px(Slot::Accent, 0));
                    c.put(true, b, Side::Back, 4, 11, px(Slot::Accent, 0));
                } else {
                    let rows = if kind == "long" { 7 } else { 5 };
                    for v in 0..rows {
                        for u in 0..8 {
                            let ragged = v + 1 == rows && u % 2 == 1;
                            if !ragged {
                                c.put(
                                    true,
                                    b,
                                    Side::Back,
                                    u,
                                    v,
                                    o(if u % 3 == 0 { -1 } else { 0 }),
                                );
                            }
                        }
                    }
                    for side in [Side::Right, Side::Left] {
                        for v in 0..8 {
                            for u in 0..8 {
                                c.put(
                                    true,
                                    h,
                                    side,
                                    u,
                                    v,
                                    o(if v == 7 && u % 2 == 0 { -1 } else { 0 }),
                                );
                            }
                        }
                    }
                }
            }
            "ponytail" => {
                for v in 2..8 {
                    for u in 3..5 {
                        c.put(true, h, Side::Back, u, v, o(if v == 2 { -1 } else { 0 }));
                    }
                }
                c.put(true, h, Side::Back, 3, 2, px(Slot::Accent, 0));
                c.put(true, h, Side::Back, 4, 2, px(Slot::Accent, 0));
                for v in 0..5 {
                    for u in 3..5 {
                        c.put(
                            true,
                            Part::Body,
                            Side::Back,
                            u,
                            v,
                            o(if v == 4 { -1 } else { 0 }),
                        );
                    }
                }
            }
            "pigtails" => {
                for side in [Side::Right, Side::Left] {
                    for v in 4..8 {
                        for u in 2..6 {
                            c.put(true, h, side, u, v, o(if v == 4 { 1 } else { 0 }));
                        }
                    }
                    c.put(true, h, side, 3, 4, px(Slot::Accent, 0));
                    c.put(true, h, side, 4, 4, px(Slot::Accent, 0));
                }
            }
            "bun" => {
                for v in 2..6 {
                    for u in 2..6 {
                        c.put(true, h, Side::Top, u, v, o(1));
                    }
                }
                for v in 0..3 {
                    for u in 2..6 {
                        c.put(true, h, Side::Back, u, v, o(if v == 2 { -1 } else { 0 }));
                    }
                }
            }
            _ => {}
        }
    }

    fn headwear(&self, c: &mut Canvas) {
        let kind = self.r().headwear.as_str();
        let h = Part::Head;
        let a = |t: i8| px(Slot::Accent, t);
        // Hats take the hair's colour slot of their own: the accent.
        let hat = |t: i8| px(Slot::Accent, t);
        let all = [Side::Front, Side::Right, Side::Back, Side::Left];
        match kind {
            "cap" => {
                c.cap(true, h, Side::Top, hat(1));
                for side in all {
                    for u in 0..8 {
                        c.put(true, h, side, u, 0, hat(0));
                        c.put(true, h, side, u, 1, hat(-1));
                    }
                }
                for u in 0..8 {
                    c.put(true, h, Side::Front, u, 2, px(Slot::Top2, -1));
                }
                c.put(true, h, Side::Front, 3, 0, px(Slot::Top2, 1));
                c.put(true, h, Side::Front, 4, 0, px(Slot::Top2, 1));
            }
            "beanie" => {
                c.cap(true, h, Side::Top, hat(0));
                for side in all {
                    for u in 0..8 {
                        for v in 0..3 {
                            let t = if v == 2 {
                                -1
                            } else if u % 2 == 0 {
                                0
                            } else {
                                -1
                            };
                            c.put(true, h, side, u, v, hat(t));
                        }
                    }
                }
            }
            "hood" => {
                c.cap(true, h, Side::Top, px(Slot::Top, 0));
                for side in [Side::Right, Side::Left, Side::Back] {
                    for v in 0..8 {
                        for u in 0..8 {
                            c.put(
                                true,
                                h,
                                side,
                                u,
                                v,
                                px(Slot::Top, if v == 7 { -1 } else { 0 }),
                            );
                        }
                    }
                }
                for u in 0..8 {
                    c.put(true, h, Side::Front, u, 0, px(Slot::Top, 0));
                    c.put(true, h, Side::Front, u, 1, px(Slot::Top, -1));
                }
                for v in 0..8 {
                    c.put(true, h, Side::Front, 0, v, px(Slot::Top, -1));
                    c.put(true, h, Side::Front, 7, v, px(Slot::Top, -1));
                }
            }
            "helmet" | "open_helmet" => {
                let open = kind == "open_helmet";
                c.cap(true, h, Side::Top, hat(1));
                for side in all {
                    for v in 0..8 {
                        for u in 0..8 {
                            let face = side == Side::Front;
                            if face && open && v >= 2 && !((3..5).contains(&u) && v < 5) {
                                continue;
                            }
                            if open && side != Side::Front && side != Side::Back && v > 6 {
                                continue;
                            }
                            let t = if v == 0 {
                                2
                            } else if u % 4 == 0 {
                                1
                            } else if v == 7 {
                                -1
                            } else {
                                0
                            };
                            let p = if face && !open && (3..5).contains(&v) && (1..7).contains(&u) {
                                px(Slot::Dark, 0)
                            } else {
                                hat(t)
                            };
                            c.put(true, h, side, u, v, p);
                        }
                    }
                }
            }
            "crown" => {
                for side in all {
                    for u in 0..8 {
                        if u % 2 == 0 {
                            c.put(true, h, side, u, 0, a(1));
                        }
                        c.put(true, h, side, u, 1, a(0));
                    }
                }
                c.put(true, h, Side::Front, 3, 1, px(Slot::Top2, 1));
                c.put(true, h, Side::Front, 4, 1, px(Slot::Top2, 1));
            }
            "headphones" => {
                for v in 2..8 {
                    for u in 2..6 {
                        c.put(true, h, Side::Top, u, v, a(0));
                    }
                }
                for u in 0..8 {
                    c.put(true, h, Side::Top, u, 4, a(0));
                }
                for side in [Side::Right, Side::Left] {
                    for v in 0..6 {
                        for u in 2..6 {
                            let cup = v >= 2;
                            if cup || (3..5).contains(&u) {
                                c.put(
                                    true,
                                    h,
                                    side,
                                    u,
                                    v,
                                    a(if v == 2 {
                                        1
                                    } else if cup {
                                        0
                                    } else {
                                        -1
                                    }),
                                );
                            }
                        }
                    }
                }
            }
            "cat_ears" => {
                for (u0, u1) in [(0, 2), (6, 8)] {
                    for u in u0..u1 {
                        c.put(true, h, Side::Front, u, 0, px(Slot::Hair, 0));
                        c.put(true, h, Side::Top, u, 7, px(Slot::Hair, 0));
                        c.put(true, h, Side::Top, u, 6, px(Slot::Hair, -1));
                    }
                }
                c.put(true, h, Side::Front, 1, 0, px(Slot::Blush, 0));
                c.put(true, h, Side::Front, 6, 0, px(Slot::Blush, 0));
            }
            "bandana" | "headband" => {
                let rows = if kind == "bandana" { 0..3 } else { 2..3 };
                for side in all {
                    for v in rows.clone() {
                        for u in 0..8 {
                            c.put(true, h, side, u, v, a(if v == 2 { -1 } else { 0 }));
                        }
                    }
                }
                if kind == "bandana" {
                    c.cap(true, h, Side::Top, a(0));
                    for v in 3..5 {
                        c.put(true, h, Side::Back, 3, v, a(-1));
                        c.put(true, h, Side::Back, 4, v, a(0));
                    }
                }
            }
            "wizard_hat" => {
                c.cap(true, h, Side::Top, hat(1));
                for side in all {
                    for v in 0..3 {
                        for u in 0..8 {
                            c.put(
                                true,
                                h,
                                side,
                                u,
                                v,
                                if v == 1 {
                                    px(Slot::Top2, 0)
                                } else {
                                    hat(if v == 2 { -1 } else { 0 })
                                },
                            );
                        }
                    }
                }
                for v in 2..6 {
                    for u in 2..6 {
                        c.put(true, h, Side::Top, u, v, hat(2));
                    }
                }
                c.put(true, h, Side::Front, 3, 0, px(Slot::Top2, 2));
            }
            "straw_hat" => {
                c.cap(true, h, Side::Top, hat(1));
                for side in all {
                    for v in 0..3 {
                        for u in 0..8 {
                            let p = if v == 1 {
                                px(Slot::Top2, 0)
                            } else {
                                hat(if (u + v) % 2 == 0 { 0 } else { -1 })
                            };
                            c.put(true, h, side, u, v, p);
                        }
                    }
                }
            }
            "horns" => {
                for u in [1, 6] {
                    c.put(true, h, Side::Front, u, 0, a(1));
                    c.put(true, h, Side::Front, u, 1, a(0));
                    c.put(true, h, Side::Top, u, 6, a(1));
                    c.put(true, h, Side::Top, u, 7, a(0));
                }
            }
            "santa_hat" => {
                c.cap(true, h, Side::Top, hat(0));
                for side in all {
                    for u in 0..8 {
                        c.put(true, h, side, u, 0, hat(1));
                        c.put(true, h, side, u, 1, hat(0));
                        c.put(true, h, side, u, 2, px(Slot::White, 0));
                    }
                }
                for v in 0..2 {
                    for u in 3..5 {
                        c.put(true, h, Side::Back, u, v + 2, px(Slot::White, 0));
                    }
                }
            }
            _ => self.more_headwear(c),
        }
    }

    fn extra(&self, c: &mut Canvas) {
        let b = Part::Body;
        let a = |t: i8| px(Slot::Accent, t);
        match self.r().extra.as_str() {
            "scarf" => {
                c.around(true, b, 0..2, |k, _, _, v| {
                    Some(a(if v == 1 || k % 3 == 0 { -1 } else { 0 }))
                });
                for v in 2..6 {
                    c.put(true, b, Side::Front, 5, v, a(if v == 5 { -1 } else { 0 }));
                    c.put(true, b, Side::Front, 6, v, a(-1));
                }
            }
            "backpack" => {
                for v in 1..10 {
                    for u in 1..7 {
                        let t = if v <= 2 {
                            1
                        } else if v == 9 || u == 1 {
                            -1
                        } else {
                            0
                        };
                        c.put(true, b, Side::Back, u, v, a(t));
                    }
                }
                for v in 0..7 {
                    c.put(true, b, Side::Front, 1, v, a(-1));
                    c.put(true, b, Side::Front, 6, v, a(-1));
                }
            }
            "necklace" => {
                c.put(true, b, Side::Front, 2, 0, a(0));
                c.put(true, b, Side::Front, 5, 0, a(0));
                c.put(true, b, Side::Front, 3, 1, a(0));
                c.put(true, b, Side::Front, 4, 1, a(1));
            }
            "belt_bag" => {
                for v in 8..11 {
                    for u in 4..7 {
                        c.put(true, b, Side::Front, u, v, a(if v == 8 { 1 } else { 0 }));
                    }
                }
                c.around(true, b, 9..10, |_, side, u, _| {
                    (side != Side::Front || !(4..7).contains(&u)).then_some(a(-1))
                });
            }
            "cape_collar" => {
                c.around(true, b, 0..2, |_, _, _, v| {
                    Some(a(if v == 0 { 1 } else { 0 }))
                });
                for v in 2..12 {
                    for u in 0..8 {
                        c.put(
                            true,
                            b,
                            Side::Back,
                            u,
                            v,
                            a(if u % 3 == 0 { -1 } else { 0 }),
                        );
                    }
                }
            }
            _ => self.more_extra(c),
        }
    }

    fn rgb(&self, slot: Slot) -> Rgb {
        let p = &self.palette;
        match slot {
            Slot::Skin => p.skin,
            Slot::Hair => p.hair,
            Slot::Eyes => p.eyes,
            Slot::Top => p.top,
            Slot::Top2 => p.top2,
            Slot::Bottom => p.bottom,
            Slot::Shoes => p.shoes,
            Slot::Accent => p.accent,
            Slot::White => WHITE,
            Slot::Dark => DARK,
            Slot::Mouth => p.skin.mix(Rgb(122, 40, 52), 0.55),
            Slot::Blush => p.skin.mix(Rgb(236, 112, 124), 0.45),
        }
    }

    /// The light: from above and in front. Tops are lighter, sides and
    /// bottoms darker; in the shaded style each face also darkens toward
    /// its lower end and its outer edges, and what lies over something
    /// casts a pixel of shadow below it.
    fn light(
        &self,
        c: &Canvas,
        over: bool,
        part: Part,
        side: Side,
        (u, v): (usize, usize),
        p: Px,
    ) -> i8 {
        let (w, h) = c.dims(part, side);
        let mut t = p.tone;
        t += match side {
            Side::Top => 1,
            Side::Bottom => -2,
            Side::Right | Side::Left | Side::Back => -1,
            Side::Front => 0,
        };
        if self.shaded() && matches!(side, Side::Front | Side::Back | Side::Right | Side::Left) {
            if matches!(p.slot, Slot::Top | Slot::Top2 | Slot::Bottom) {
                t += self.fold(part, side, (u, v), w);
                t += self.weave(part, side, (u, v), p.slot);
            }
            if part != Part::Head && v + 2 >= h {
                t -= 1;
            }
            if LIMBS.contains(&part)
                && matches!(side, Side::Front | Side::Back)
                && from_outer(part, side, u, w) == 0
            {
                t -= 1;
            }
            if v > 0
                && !over
                && let Some(above) = c.get(false, part, side, u, v - 1)
                && above.slot.rank() > p.slot.rank()
                && !matches!(above.slot, Slot::Eyes | Slot::White | Slot::Dark)
            {
                t -= 1;
            }
        }
        t.clamp(-4, 3)
    }

    /// Cloth in the shaded style: light on the chest and the upper limbs,
    /// creases at the waist, the elbows and the knees. Where the creases fall
    /// moves with the seed, so two skins of one recipe kind do not fold alike.
    fn fold(&self, part: Part, side: Side, (u, v): (usize, usize), w: usize) -> i8 {
        let seed = self.r().seed as usize;
        let shift = seed % 3;
        let flat = matches!(side, Side::Front | Side::Back);
        if part == Part::Body {
            if !flat {
                return i8::from(v == 6 + shift && u == 1).wrapping_neg();
            }
            // The light comes from the upper left of the front.
            let lit = side == Side::Front && (1..4).contains(&v) && (1..3).contains(&u);
            let crease = (v == 7 + shift && (u == 2 || u == 5))
                || (v == 8 + shift && (u == 1 || u == 6))
                || (v == 4 && u == 3 + seed % 2 && side == Side::Front);
            return i8::from(lit) - i8::from(crease);
        }
        if !LIMBS.contains(&part) {
            return 0;
        }
        let k = 4 + shift.min(2);
        let edge = if flat {
            from_outer(part, side, u, w)
        } else {
            u
        };
        // A crease is a short diagonal over two rows.
        let crease =
            (v == k && edge % 2 == seed % 2) || (v == k + 1 && edge % 2 != seed % 2 && edge > 0);
        let lit = flat && edge == 1 && (1..k - 1).contains(&v);
        i8::from(lit) - i8::from(crease)
    }

    /// The skin file, 64×64 RGBA.
    pub fn draw(&self) -> Vec<u8> {
        let c = self.paint();
        let step = if self.shaded() { 0.12 } else { 0.09 };
        let mut out = vec![0u8; S * S * 4];
        for over in [false, true] {
            for part in PARTS {
                for side in SIDES {
                    let (w, h) = c.dims(part, side);
                    for v in 0..h {
                        for u in 0..w {
                            let Some(p) = c.get(over, part, side, u, v) else {
                                continue;
                            };
                            let Some(i) = c.index(over, part, side, u, v) else {
                                continue;
                            };
                            let t = self.light(&c, over, part, side, (u, v), p);
                            let rgb = self.rgb(p.slot).shade(f64::from(t) * step);
                            out[i * 4..i * 4 + 4].copy_from_slice(&[rgb.0, rgb.1, rgb.2, 255]);
                        }
                    }
                }
            }
        }
        out
    }

    pub fn slim(&self) -> bool {
        self.r().arms == "slim"
    }

    /// The skin's look, for telling two apart: every name and the colours a
    /// little rounded; the seed does not count.
    pub fn look(&self) -> String {
        let r = self.r();
        let q = |c: Rgb| format!("{}{}{}", c.0 / 40, c.1 / 40, c.2 / 40);
        let p = &self.palette;
        // The later parts count only when there, so older looks keep their key.
        let later: String = [&r.ears, &r.wings, &r.tail, &r.odd]
            .iter()
            .zip(["ears", "wings", "tail", "odd"])
            .filter(|(name, _)| name.as_str() != "none")
            .map(|(name, field)| format!("|{field}={name}"))
            .chain(
                r.emblem
                    .iter()
                    .map(|rows| format!("|emblem={}", rows.join("/"))),
            )
            .collect();
        let key = format!(
            "skin|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}{later}",
            r.body,
            r.arms,
            r.style,
            r.eyes,
            r.mouth,
            r.brows,
            r.face,
            r.hair,
            r.headwear,
            r.top,
            r.pattern,
            r.bottom,
            r.shoes,
            r.gloves,
            r.extra,
            [
                p.skin, p.hair, p.eyes, p.top, p.top2, p.bottom, p.shoes, p.accent
            ]
            .map(q)
            .join(","),
        );
        let digest = Sha256::digest(key.as_bytes());
        digest[..8].iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    pub fn recipe() -> Recipe {
        Recipe {
            body: "human".into(),
            arms: "classic".into(),
            style: "shaded".into(),
            eyes: "normal".into(),
            mouth: "smile".into(),
            brows: "thin".into(),
            face: "none".into(),
            hair: "short".into(),
            headwear: "none".into(),
            top: "hoodie".into(),
            pattern: "plain".into(),
            bottom: "jeans".into(),
            shoes: "sneakers".into(),
            gloves: "none".into(),
            extra: "none".into(),
            colors: Colors {
                skin: "#c99673".into(),
                hair: "#4a3020".into(),
                eyes: "#3060c0".into(),
                top: "#3f6e9e".into(),
                top2: "#e0e0e0".into(),
                bottom: "#303850".into(),
                shoes: "#2c2622".into(),
                accent: "#d0a020".into(),
            },
            seed: 12345,
            ears: "none".into(),
            wings: "none".into(),
            tail: "none".into(),
            odd: "none".into(),
            emblem: None,
            v: 0,
        }
    }

    fn opaque_where_the_game_needs(rgba: &[u8], slim: bool) -> bool {
        PARTS.iter().all(|&part| {
            SIDES.iter().all(|&side| {
                let (x, y, w, h) = rect(part, side, false, slim);
                (0..h).all(|v| (0..w).all(|u| rgba[((y + v) * S + x + u) * 4 + 3] == 255))
            })
        })
    }

    #[test]
    fn a_recipe_is_checked_field_by_field() {
        assert!(recipe().check().is_ok());
        for change in [
            |r: &mut Recipe| r.hair = "dreadlocks; drop table".into(),
            |r: &mut Recipe| r.eyes = "".into(),
            |r: &mut Recipe| r.arms = "Slim".into(),
            |r: &mut Recipe| r.colors.top = "blue".into(),
            |r: &mut Recipe| r.colors.skin = "#12345g".into(),
            |r: &mut Recipe| r.seed = 100_000,
            // Only a robot goes without clothes.
            |r: &mut Recipe| r.top = "none".into(),
            |r: &mut Recipe| r.bottom = "none".into(),
        ] {
            let mut r = recipe();
            change(&mut r);
            assert_eq!(r.check().err(), Some(Refused::Field), "{r:?}");
        }
        let mut robot = recipe();
        robot.body = "robot".into();
        robot.top = "none".into();
        robot.bottom = "none".into();
        assert!(robot.check().is_ok());
        let unknown = serde_json::to_value(recipe()).unwrap();
        let mut extra = unknown.clone();
        extra["script"] = json!("x");
        assert!(serde_json::from_value::<Recipe>(extra).is_err());
        let mut colors = unknown;
        colors["colors"]["glow"] = json!("#ffffff");
        assert!(serde_json::from_value::<Recipe>(colors).is_err());
    }

    #[test]
    fn what_would_be_lost_is_refused() {
        let mut r = recipe();
        r.colors.eyes = "#efedea".into();
        assert_eq!(r.check().err(), Some(Refused::Contrast));
        let mut r = recipe();
        r.colors.hair = "#c49270".into();
        assert_eq!(r.check().err(), Some(Refused::Contrast));
        let mut r = recipe();
        r.colors.top = "#c59a70".into();
        assert_eq!(r.check().err(), Some(Refused::Contrast));
        let mut r = recipe();
        r.pattern = "stripes".into();
        r.colors.top2 = "#4070a0".into();
        assert_eq!(r.check().err(), Some(Refused::Contrast));
        // Bald and plain need no second colour.
        let mut r = recipe();
        r.hair = "none".into();
        r.colors.hair = r.colors.skin.clone();
        assert!(r.check().is_ok());
    }

    #[test]
    fn the_same_recipe_draws_the_same_picture() {
        let a = recipe().check().unwrap().draw();
        let b = recipe().check().unwrap().draw();
        assert_eq!(a, b);
        assert_eq!(a.len(), S * S * 4);
        let mut other = recipe();
        other.seed = 7;
        assert_eq!(
            other.check().unwrap().look(),
            recipe().check().unwrap().look()
        );
        let mut other = recipe();
        other.hair = "long".into();
        assert_ne!(
            other.check().unwrap().look(),
            recipe().check().unwrap().look()
        );
    }

    #[test]
    fn every_part_draws_a_whole_skin() {
        let lists: [(&str, &[&str]); 19] = [
            ("body", &BODIES),
            ("arms", &ARMS),
            ("style", &STYLES),
            ("eyes", &EYES),
            ("mouth", &MOUTHS),
            ("brows", &BROWS),
            ("face", &FACES),
            ("hair", &HAIRS),
            ("headwear", &HEADWEAR),
            ("top", &TOPS),
            ("pattern", &PATTERNS),
            ("bottom", &BOTTOMS),
            ("shoes", &SHOES),
            ("gloves", &GLOVES),
            ("extra", &EXTRAS),
            ("ears", &EARS),
            ("wings", &WINGS),
            ("tail", &TAILS),
            ("odd", &ODDS),
        ];
        // Look 0 once, and the newest with seeds that pick each variant.
        let looks = [
            (0, 12345),
            (LOOK, 1),
            (LOOK, 2),
            (LOOK, 3),
            (LOOK, 40_000),
            (LOOK, 99_999),
        ];
        for (field, names) in lists {
            for name in names {
                for (slim, (look, seed)) in [false, true]
                    .into_iter()
                    .flat_map(|slim| looks.iter().map(move |l| (slim, *l)))
                {
                    let mut value = serde_json::to_value(recipe()).unwrap();
                    value[field] = json!(name);
                    value["arms"] = json!(if slim { "slim" } else { "classic" });
                    value["v"] = json!(look);
                    value["seed"] = json!(seed);
                    if field == "body" || ((field == "top" || field == "bottom") && *name == "none")
                    {
                        value["body"] = json!("robot");
                    }
                    let r: Recipe = serde_json::from_value(value).unwrap();
                    let checked = r
                        .check()
                        .unwrap_or_else(|e| panic!("{field} {name}: {e:?}"));
                    let rgba = checked.draw();
                    assert!(
                        opaque_where_the_game_needs(&rgba, checked.slim()),
                        "{field} {name}"
                    );
                    assert_eq!(checked.slim(), slim);
                }
            }
        }
    }

    fn digest(bytes: &[u8]) -> String {
        Sha256::digest(bytes)[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// A kept recipe of look 0 keeps its picture pixel for pixel: these are
    /// the pictures drawn before the variants came (vary.rs).
    #[test]
    fn look_zero_draws_as_it_always_did() {
        let mut all = Vec::new();
        for top in TOPS.iter().skip(1) {
            for hair in ["side_part", "long", "ponytail"] {
                let mut r = recipe();
                r.top = (*top).into();
                r.hair = hair.into();
                r.extra = "scarf".into();
                r.headwear = "cap".into();
                r.eyes = "wink".into();
                all.extend(r.check().unwrap().draw());
            }
        }
        assert_eq!(digest(&all), "dac492cc13b659c4");
        // Left out of the JSON, as it was.
        let json = serde_json::to_value(recipe()).unwrap();
        assert!(json.get("v").is_none());
    }

    #[test]
    fn the_newest_look_is_kept_and_nothing_beyond_it() {
        let mut r = recipe();
        r.v = LOOK;
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["v"], json!(LOOK));
        assert_eq!(serde_json::from_value::<Recipe>(json).unwrap(), r);
        r.v = LOOK + 1;
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut junk = serde_json::to_value(recipe()).unwrap();
        for v in [json!(-1), json!(256), json!("1"), json!(1.5), json!(null)] {
            junk["v"] = v.clone();
            assert!(
                serde_json::from_value::<Recipe>(junk.clone()).is_err(),
                "{v}"
            );
        }
    }

    /// One recipe, its seed changed: up to three in look 0 (a pocket, on one side or the other), a new one
    /// almost every time in the newest (in the flat style, without folds).
    #[test]
    fn the_seed_picks_a_new_drawing_of_the_same_parts() {
        let mut r = recipe();
        r.style = "flat".into();
        r.top = "tshirt".into();
        r.hair = "short".into();
        r.headwear = "cap".into();
        let distinct = |look: u8| {
            let mut seen = std::collections::HashSet::new();
            for seed in 0..40 {
                let mut r = r.clone();
                r.v = look;
                r.seed = seed * 2477;
                seen.insert(r.check().unwrap().draw());
            }
            seen.len()
        };
        assert!(distinct(0) <= 3, "{}", distinct(0));
        assert!(distinct(LOOK) >= 20, "{}", distinct(LOOK));
    }

    /// The model's chest print is drawn over the chest when the pattern is
    /// `emblem`, kept out of the JSON when there is none, and checked.
    #[test]
    fn a_chest_print_is_drawn_where_asked() {
        let heart: Vec<String> = [
            "........", ".ww..ww.", "wwwwwwww", "wwwwwwww", ".wwwwww.", "..wwww..", "...ww...",
            "........",
        ]
        .iter()
        .map(|r| (*r).to_owned())
        .collect();
        let mut r = recipe();
        r.pattern = "emblem".into();
        let small = r.check().unwrap().draw();
        r.emblem = Some(heart.clone());
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["emblem"], json!(heart));
        assert_eq!(serde_json::from_value::<Recipe>(json).unwrap(), r);
        let printed = r.check().unwrap().draw();
        assert_ne!(small, printed);
        let (x, y, _, _) = rect(Part::Body, Side::Front, false, false);
        let white = |rgba: &[u8], u: usize, v: usize| {
            let i = ((y + 2 + v) * S + x + u) * 4;
            rgba[i..i + 3] == [WHITE.0, WHITE.1, WHITE.2]
        };
        assert!(white(&printed, 0, 2) && white(&printed, 3, 6) && !white(&printed, 0, 0));
        // Another pattern: the print waits, unseen.
        r.pattern = "plain".into();
        let plain = r.check().unwrap().draw();
        let mut without = r.clone();
        without.emblem = None;
        assert_eq!(plain, without.check().unwrap().draw());
        // A grid that is not ours is refused.
        for bad in [
            vec!["wwwwwwww".to_owned(); 7],
            vec!["wwwwwwwx".to_owned(); 8],
            vec!["........".to_owned(); 8],
        ] {
            r.emblem = Some(bad);
            assert_eq!(r.check().err(), Some(Refused::Field));
        }
        assert!(
            serde_json::to_value(recipe())
                .unwrap()
                .get("emblem")
                .is_none()
        );
    }

    /// Turned left for right twice, a part is where it was.
    #[test]
    fn a_part_turned_twice_is_where_it_was() {
        let mut r = recipe();
        r.hair = "side_part".into();
        r.extra = "scarf".into();
        let checked = r.check().unwrap();
        for slim in [false, true] {
            let paint = |c: &mut Canvas| {
                checked.hair(c);
                checked.extra(c);
                checked.gloves(c);
            };
            let mut once = Canvas::new(slim);
            once.layer(false, paint);
            let mut turned = Canvas::new(slim);
            turned.layer(true, paint);
            assert!(turned.base != once.base);
            let mut back = Canvas::new(slim);
            back.layer(true, |c| {
                c.base.clone_from(&turned.base);
                c.over.clone_from(&turned.over);
            });
            assert!(back.base == once.base && back.over == once.over);
        }
    }

    /// Hair, hats and glasses show on the outer layer; the base is never
    /// see-through.
    #[test]
    fn the_outer_layer_carries_volume() {
        let mut r = recipe();
        r.hair = "afro".into();
        let rgba = r.check().unwrap().draw();
        let (x, y, w, h) = rect(Part::Head, Side::Back, true, false);
        let seen = (0..h)
            .flat_map(|v| (0..w).map(move |u| (u, v)))
            .filter(|&(u, v)| rgba[((y + v) * S + x + u) * 4 + 3] == 255)
            .count();
        assert!(seen > 20, "{seen}");
        let mut r = recipe();
        r.hair = "buzz".into();
        let rgba = r.check().unwrap().draw();
        let seen = (0..h)
            .flat_map(|v| (0..w).map(move |u| (u, v)))
            .filter(|&(u, v)| rgba[((y + v) * S + x + u) * 4 + 3] == 255)
            .count();
        assert_eq!(seen, 0);
    }
}
