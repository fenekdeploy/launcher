//! Capes from recipes: a recipe names a
//! background pattern, a border, an emblem from our own library, four
//! colours, how much light, an animation and a seed, and this code draws the
//! cape from it. The same recipe always gives the same picture. A recipe is
//! data: every field is checked against our lists and nothing in it is ever
//! run; one whose colours would make a poor cape (an emblem that does not
//! stand out) is refused before anything is drawn.
//!
//! The picture is the game's 64×32 cape layout: the outside (the part seen
//! behind the player) at (1, 1), 10×16; the lining, the edges, and the
//! elytra at (22, 0), which the game draws from the same file. An animated
//! cape is a vertical strip of 64×32 frames, as players upload them.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The picture's width and the height of one frame.
pub const W: usize = 64;
pub const H: usize = 32;
/// The outside of the cape and the front of an elytra wing.
pub const FACE_W: usize = 10;
pub const FACE_H: usize = 16;
pub const WING_H: usize = 20;
/// Cape widths drawn by `draw_at` (64 standard, 128 and 256 HD).
pub const SIZES: [usize; 3] = [64, 128, 256];

pub const BACKGROUNDS: [&str; 15] = [
    "solid", "stripes", "bands", "diagonal", "chevrons", "checks", "scales", "dots", "stars",
    "steps", "halves", "feathers", "bricks", "drape", "rough",
];
/// Figures laid over the cloth, as on a banner: up to three, in order.
pub const SHAPES: [&str; 25] = [
    "half_top",
    "half_bottom",
    "half_left",
    "half_right",
    "stripe_top",
    "stripe_bottom",
    "stripe_left",
    "stripe_right",
    "stripe_center",
    "stripe_middle",
    "cross",
    "saltire",
    "diagonal_left",
    "diagonal_right",
    "triangle_bottom",
    "triangle_top",
    "rhombus",
    "circle",
    "corners",
    "gradient_top",
    "gradient_bottom",
    "hills",
    "waves",
    "pinstripes",
    "rays",
];
pub const BORDERS: [&str; 6] = ["none", "thin", "double", "corners", "teeth", "hem"];
pub const PLACES: [&str; 3] = ["top", "middle", "bottom"];
pub const ANIMATIONS: [&str; 6] = ["none", "twinkle", "shine", "flame", "wave", "pulse"];
/// Figures at most.
pub const MAX_LAYERS: usize = 3;

/// The small emblems, 6 px wide (the outside is 10: an even width sits in
/// the middle). `#` the emblem's colour, `+` lighter, `-` darker, `.` nothing.
const GLYPHS: [(&str, &[&str]); 34] = [
    (
        "sun",
        &["..##..", ".#++#.", "##+###", "######", ".####.", "..##.."],
    ),
    (
        "moon",
        &[
            "..###.", ".##...", "##....", "#+....", "##....", ".##...", "..###.",
        ],
    ),
    (
        "star",
        &["..##..", "..++..", "######", ".####.", ".#..#.", "#....#"],
    ),
    (
        "leaf",
        &[
            "....##", "..####", ".###+#", ".##+##", "##+##.", "#+##..", "#.....",
        ],
    ),
    (
        "flame",
        &[
            "..#...", "..##..", ".###.#", ".#+###", "##++##", "#++++#", ".####.",
        ],
    ),
    (
        "drop",
        &[
            "..##..", "..##..", ".####.", ".#+##.", "##+###", "######", ".####.",
        ],
    ),
    ("wave", &[".##..#", "#..##.", "......", ".##..#", "#..##."]),
    (
        "snowflake",
        &["..##..", "#.##.#", ".#..#.", ".#..#.", "#.##.#", "..##.."],
    ),
    (
        "lightning",
        &[
            "...##.", "..##..", ".##...", "#####.", "...##.", "..##..", ".##...",
        ],
    ),
    ("heart", &["##..##", "#+####", "######", ".####.", "..##.."]),
    ("paw", &[".#..#.", "#....#", "..##..", ".####.", ".####."]),
    ("crown", &["#.##.#", "######", "#+##+#", "######"]),
    (
        "sword",
        &[
            "..+#..", "..+#..", "..+#..", "..+#..", "######", "..--..", "..--..",
        ],
    ),
    (
        "shield",
        &[
            "######", "#+##+#", "######", "######", ".####.", ".####.", "..##..",
        ],
    ),
    (
        "anchor",
        &["..##..", "..##..", "######", "..##..", "#.##.#", ".####."],
    ),
    (
        "tree",
        &[
            ".####.", "##+###", "######", ".####.", "..--..", "..--..", ".----.",
        ],
    ),
    (
        "pine",
        &[
            "..##..", ".####.", "..##..", ".####.", "######", "..--..", "..--..",
        ],
    ),
    (
        "mountain",
        &["..+...", ".+##..", ".####.", "#####.", "######"],
    ),
    (
        "flower",
        &[
            "#.##.#", "######", "#+####", ".####.", "..--..", ".---..", "..--..",
        ],
    ),
    (
        "mushroom",
        &[".####.", "##+###", "######", "..++..", "..++.."],
    ),
    (
        "feather",
        &["....##", "...###", "..###.", ".###..", "###...", "#....."],
    ),
    ("eye", &[".####.", "##--##", "##--##", ".####."]),
    ("gem", &[".####.", "#+##+#", "######", ".####.", "..##.."]),
    (
        "key",
        &[
            ".##...", "#..#..", ".##...", ".#....", ".##...", ".#....", ".##...",
        ],
    ),
    (
        "skull",
        &[".####.", "######", "#.##.#", "######", ".#..#.", ".####."],
    ),
    ("bird", &["#....#", ".#..#.", "..##.."]),
    ("fish", &[".###.#", "#+####", ".###.#"]),
    (
        "cat",
        &["#....#", "##..##", "######", "#.##.#", "######", ".####."],
    ),
    (
        "note",
        &["..####", "..#..#", "..#..#", "..#..#", "###.##", "###.##"],
    ),
    (
        "gear",
        &[".#..#.", "######", "##..##", "##..##", "######", ".#..#."],
    ),
    ("bat", &["#....#", "##..##", "######", ".#..#."]),
    (
        "ghost",
        &[".####.", "######", "#.##.#", "######", "######", "#.#.#."],
    ),
    (
        "pumpkin",
        &["..-...", ".####.", "######", "#.##.#", "##..##", ".####."],
    ),
    (
        "gift",
        &[".#..#.", "..##..", "######", "##++##", "######", "######"],
    ),
];

/// The large emblems, 8 px wide, that fill the cape as the official ones do.
const BIG: [(&str, &[&str]); 24] = [
    (
        "sun_big",
        &[
            "#..##..#", ".#....#.", "..####..", ".#++###.", ".#+####.", "..####..", ".#....#.",
            "#..##..#",
        ],
    ),
    (
        "moon_big",
        &[
            "..####..", ".###....", "###.....", "##+.....", "##+.....", "##+.....", "##+.....",
            "###.....", ".###....", "..####..",
        ],
    ),
    (
        "star_big",
        &[
            "...##...", "...++...", "..####..", "########", ".######.", "..####..", ".##..##.",
            "##....##",
        ],
    ),
    (
        "tree_big",
        &[
            "...##...", "..####..", ".##+###.", ".#+####.", "########", ".######.", "..####..",
            "...--...", "...--...", ".------.",
        ],
    ),
    (
        "flame_big",
        &[
            "...#....", "...##...", "..###...", "..###.#.", ".####.##", ".##+####", "##++###.",
            "#+++++##", "#++++++#", ".######.",
        ],
    ),
    (
        "sword_big",
        &[
            "...++...", "...+#...", "...+#...", "...+#...", "...+#...", "...+#...", "...+#...",
            ".######.", "...--...", "...--...", "...##...",
        ],
    ),
    (
        "heart_big",
        &[
            ".##..##.", "#++#####", "#+######", "########", ".######.", "..####..", "...##...",
        ],
    ),
    (
        "skull_big",
        &[
            ".######.", "########", "#+######", "#..##..#", "#..##..#", "###..###", ".######.",
            ".#.##.#.",
        ],
    ),
    (
        "crown_big",
        &[
            "#..##..#", "##.##.##", "########", "#+#++#+#", "########", "########",
        ],
    ),
    (
        "shield_big",
        &[
            "########", "#++#--##", "#+##--##", "###.--##", "######--", "######--", ".#####-.",
            ".######.", "..####..", "...##...",
        ],
    ),
    (
        "leaf_big",
        &[
            ".....###", "...#####", "..###+##", ".###+###", ".##+####", "##+####.", "#+####..",
            "#+###...", "#.......",
        ],
    ),
    (
        "snowflake_big",
        &[
            "#..##..#", ".#.++.#.", "..####..", "##+##+##", "##+##+##", "..####..", ".#.++.#.",
            "#..##..#",
        ],
    ),
    (
        "eye_big",
        &[
            "..####..", ".#++++#.", "#++--++#", "#++--++#", ".#++++#.", "..####..",
        ],
    ),
    (
        "cat_big",
        &[
            "#......#", "##....##", "########", "#+#..#+#", "########", "##-##-##", ".######.",
            "..####..",
        ],
    ),
    (
        "ghost_big",
        &[
            "..####..", ".######.", "########", "#..##..#", "#..##..#", "########", "########",
            "########", "#.##.##.",
        ],
    ),
    (
        "pumpkin_big",
        &[
            "...--...", ".######.", "########", "#.####.#", "##.##.##", "########", "#.#.#.##",
            ".######.",
        ],
    ),
    (
        "mushroom_big",
        &[
            "..####..", ".##+###.", "##+##+##", "#+######", "########", "...++...", "..++++..",
            "..++++..", "..++++..",
        ],
    ),
    (
        "gem_big",
        &[
            ".######.", "#++#####", "#+######", "########", ".######.", "..####..", "...##...",
        ],
    ),
    (
        "lightning_big",
        &[
            ".....##.", "....##..", "...##...", "..##....", ".######.", "....##..", "...##...",
            "..##....", ".##.....", "##......",
        ],
    ),
    (
        "anchor_big",
        &[
            "...##...", "..#..#..", "...##...", "...##...", ".######.", "...##...", "#..##..#",
            "##.##.##", ".######.", "..####..",
        ],
    ),
    (
        "pine_big",
        &[
            "...##...", "..####..", "...##...", "..####..", ".######.", "..####..", ".######.",
            "########", "...--...", "...--...",
        ],
    ),
    (
        "mountain_big",
        &[
            "...+....", "..+##...", "..####.+", ".#####+#", ".#######", "########", "########",
        ],
    ),
    (
        "paw_big",
        &[
            ".##..##.", ".##..##.", "........", "..####..", ".######.", ".######.", "..#..#..",
        ],
    ),
    (
        "bat_big",
        &["#......#", "##.##.##", "########", "##.##.##", ".#....#."],
    ),
];

fn glyph(name: &str) -> Option<&'static [&'static str]> {
    GLYPHS
        .iter()
        .chain(BIG.iter())
        .find(|(n, _)| *n == name)
        .map(|(_, rows)| *rows)
}

/// Every emblem name, small then large, and none.
/// Every emblem name, small and large.
pub fn emblems() -> impl Iterator<Item = &'static str> {
    std::iter::once("none").chain(GLYPHS.iter().chain(BIG.iter()).map(|(n, _)| *n))
}

/// A figure over the cloth.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Figure {
    pub shape: String,
    pub color: String,
}

/// A recipe as the model writes it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub background: String,
    /// Up to three figures, drawn in order over the cloth.
    pub layers: Vec<Figure>,
    pub border: String,
    pub emblem: String,
    /// Where the emblem sits.
    pub place: String,
    /// The cloth, the pattern's second colour, the border, the emblem.
    pub main: String,
    pub second: String,
    pub trim: String,
    pub mark: String,
    /// A dark ring around the emblem.
    pub outline: bool,
    /// 0 flat … 3 strong light, bevels and folds.
    pub light: u8,
    pub animation: String,
    pub seed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub fn color(text: &str) -> Option<Rgb> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

impl Rgb {
    pub fn luminance(self) -> f64 {
        let lin = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }

    /// Lighter toward white (`t` > 0) or darker toward black (`t` < 0); the
    /// darker tones lean a little toward blue and the lighter toward yellow,
    /// as pixel artists shade.
    pub fn shade(self, t: f64) -> Self {
        let f = |c: u8, warm: f64| {
            let c = f64::from(c);
            let v = if t >= 0.0 {
                c + (255.0 - c) * t * warm
            } else {
                c * (1.0 + t * (2.0 - warm))
            };
            v.round().clamp(0.0, 255.0) as u8
        };
        Self(f(self.0, 1.05), f(self.1, 1.0), f(self.2, 0.92))
    }

    pub fn mix(self, other: Self, t: f64) -> Self {
        let f = |a: u8, b: u8| {
            (f64::from(a) + (f64::from(b) - f64::from(a)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self(f(self.0, other.0), f(self.1, other.1), f(self.2, other.2))
    }

    pub fn distance(self, other: Self) -> i32 {
        (i32::from(self.0) - i32::from(other.0)).abs()
            + (i32::from(self.1) - i32::from(other.1)).abs()
            + (i32::from(self.2) - i32::from(other.2)).abs()
    }
}

pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Formats an RGB colour as lowercase `#rrggbb`.
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// Whether `animation` is known and works on this cape's emblem/border.
pub fn animation_fits(recipe: &Recipe, animation: &str) -> bool {
    if !ANIMATIONS.contains(&animation) {
        return false;
    }
    if animation == "pulse" && recipe.emblem == "none" {
        return false;
    }
    if animation == "shine" && recipe.emblem == "none" && recipe.border == "none" {
        return false;
    }
    true
}

/// Why a recipe is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A name not in our lists, a colour not `#rrggbb`, a number out of range.
    Field,
    /// The emblem or the border would not stand out from what is under it.
    Contrast,
    /// A pattern or a figure in a colour too close to the cloth to see.
    FlatPattern,
    /// A loud pattern behind an emblem: the emblem would be lost in it.
    Busy,
    /// An animation of an emblem or a border the cape does not have.
    Animation,
}

/// A recipe checked: its names known, its colours read.
#[derive(Debug, Clone)]
pub struct Checked {
    recipe: Recipe,
    main: Rgb,
    second: Rgb,
    trim: Rgb,
    mark: Rgb,
    layers: Vec<(&'static str, Rgb)>,
}

/// Contrast an emblem needs against what is under it (WCAG's ratio).
const MARK_CONTRAST: f64 = 2.0;
/// Of the emblem's pixels, how many must stand out (in hundredths).
const MARK_SEEN: usize = 75;
/// A border, which is larger and needs less.
const TRIM_CONTRAST: f64 = 1.4;
/// Two colours of a pattern, or a figure and the cloth, at least this far
/// apart (sum of channels).
const PATTERN_DISTANCE: i32 = 40;
/// The loudest pattern an emblem may stand on.
const QUIET_PATTERN: f64 = 2.6;

fn known(list: &[&'static str], name: &str) -> Option<&'static str> {
    list.iter().copied().find(|n| *n == name)
}

impl Recipe {
    pub fn check(&self) -> std::result::Result<Checked, Refused> {
        if known(&BACKGROUNDS, &self.background).is_none()
            || known(&BORDERS, &self.border).is_none()
            || known(&ANIMATIONS, &self.animation).is_none()
            || known(&PLACES, &self.place).is_none()
            || (self.emblem != "none" && glyph(&self.emblem).is_none())
            || self.layers.len() > MAX_LAYERS
            || self.light > 3
            || self.seed > 99_999
        {
            return Err(Refused::Field);
        }
        let (Some(main), Some(second), Some(trim), Some(mark)) = (
            color(&self.main),
            color(&self.second),
            color(&self.trim),
            color(&self.mark),
        ) else {
            return Err(Refused::Field);
        };
        let mut layers = Vec::with_capacity(self.layers.len());
        for figure in &self.layers {
            let (Some(shape), Some(c)) = (known(&SHAPES, &figure.shape), color(&figure.color))
            else {
                return Err(Refused::Field);
            };
            if c.distance(main) < PATTERN_DISTANCE {
                return Err(Refused::FlatPattern);
            }
            layers.push((shape, c));
        }
        let patterned = !matches!(self.background.as_str(), "solid" | "drape" | "rough");
        if patterned && main.distance(second) < PATTERN_DISTANCE {
            return Err(Refused::FlatPattern);
        }
        // Stars and dots are sparse: an emblem stays clear on them.
        let sparse = matches!(self.background.as_str(), "stars" | "dots");
        if patterned && !sparse && self.emblem != "none" && contrast(main, second) > QUIET_PATTERN {
            return Err(Refused::Busy);
        }
        if self.border != "none" && contrast(trim, main) < TRIM_CONTRAST {
            return Err(Refused::Contrast);
        }
        let needs_mark = self.animation == "pulse";
        let needs_mark_or_trim = self.animation == "shine";
        if (needs_mark && self.emblem == "none")
            || (needs_mark_or_trim && self.emblem == "none" && self.border == "none")
        {
            return Err(Refused::Animation);
        }
        let checked = Checked {
            recipe: self.clone(),
            main,
            second,
            trim,
            mark,
            layers,
        };
        if self.emblem != "none" && !checked.emblem_stands_out() {
            return Err(Refused::Contrast);
        }
        Ok(checked)
    }
}

/// A small, fixed random source: the seed decides everything.
struct Dice(u64);

impl Dice {
    fn new(seed: u32, salt: u64) -> Self {
        Self(u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt ^ 0xD1B5_4A32_D192_ED03)
    }

    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// A value from 0 to 1 that depends only on the seed and a place.
pub fn hash01(seed: u32, a: i64, b: i64, c: i64) -> f64 {
    let mut d = Dice::new(
        seed,
        (a as u64).wrapping_mul(73_856_093)
            ^ (b as u64).wrapping_mul(19_349_663)
            ^ (c as u64).wrapping_mul(83_492_791),
    );
    (d.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// Ordered dithering: a 4×4 Bayer threshold from 0 to 1.
fn bayer(x: usize, y: usize) -> f64 {
    const M: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (f64::from(M[y % 4][x % 4]) + 0.5) / 16.0
}

/// What a pixel of a face belongs to: the cloth, a figure, the border, the
/// emblem or its ring. Higher lies over lower, for the bevels.
const CLOTH: u8 = 0;
const TRIM: u8 = 10;
const MARK: u8 = 20;
const RING: u8 = 21;

struct Face {
    w: usize,
    h: usize,
    px: Vec<(Rgb, u8)>,
    /// How much each pixel glows in the dark, 0–15.
    glow: Vec<u8>,
}

impl Face {
    fn get(&self, x: usize, y: usize) -> (Rgb, u8) {
        self.px[y * self.w + x]
    }

    fn set(&mut self, x: usize, y: usize, value: (Rgb, u8)) {
        let w = self.w;
        self.px[y * w + x] = value;
    }

    /// Makes a pixel glow at least this much.
    fn lit(&mut self, x: usize, y: usize, level: u8) {
        let w = self.w;
        let g = &mut self.glow[y * w + x];
        *g = (*g).max(level);
    }
}

/// A face made `k` (1, 2 or 4) times larger by Scale2x: a corner of a
/// staircase takes the colour of the two neighbours that agree. Colours are
/// compared whole, so a checkered dither is left as it is.
fn grow(face: &Face, k: usize) -> Vec<(Rgb, u8)> {
    let (mut w, mut h) = (face.w, face.h);
    let mut px = face.px.clone();
    while w < face.w * k {
        let at = |x: usize, y: usize| px[y * w + x];
        let mut out = vec![(Rgb(0, 0, 0), CLOTH); 4 * w * h];
        for y in 0..h {
            for x in 0..w {
                let p = at(x, y);
                let a = if y > 0 { at(x, y - 1) } else { p };
                let b = if x + 1 < w { at(x + 1, y) } else { p };
                let c = if x > 0 { at(x - 1, y) } else { p };
                let d = if y + 1 < h { at(x, y + 1) } else { p };
                let same = |m: (Rgb, u8), n: (Rgb, u8)| m.0 == n.0;
                let e0 = if same(c, a) && !same(c, d) && !same(a, b) {
                    a
                } else {
                    p
                };
                let e1 = if same(a, b) && !same(a, c) && !same(b, d) {
                    b
                } else {
                    p
                };
                let e2 = if same(d, c) && !same(d, b) && !same(c, a) {
                    c
                } else {
                    p
                };
                let e3 = if same(b, d) && !same(b, a) && !same(d, c) {
                    d
                } else {
                    p
                };
                let w2 = 2 * w;
                out[2 * y * w2 + 2 * x] = e0;
                out[2 * y * w2 + 2 * x + 1] = e1;
                out[(2 * y + 1) * w2 + 2 * x] = e2;
                out[(2 * y + 1) * w2 + 2 * x + 1] = e3;
            }
        }
        px = out;
        w *= 2;
        h *= 2;
    }
    px
}

/// How an animation is timed: frames and milliseconds each.
pub fn timing(animation: &str) -> (u32, u32) {
    match animation {
        "twinkle" => (8, 150),
        "shine" => (12, 80),
        "flame" => (8, 100),
        "wave" => (8, 120),
        "pulse" => (12, 100),
        _ => (1, 0),
    }
}

/// Whether a figure covers a place of a face `w`×`h`.
fn covers(shape: &str, x: usize, y: usize, w: usize, h: usize, seed: u32) -> bool {
    let (wf, hf) = (w as f64, h as f64);
    let u = (x as f64 + 0.5) / wf;
    let v = (y as f64 + 0.5) / hf;
    let band = (hf * 0.22).round() as usize;
    match shape {
        "half_top" => v < 0.5,
        "half_bottom" => v >= 0.5,
        "half_left" => u < 0.5,
        "half_right" => u >= 0.5,
        "stripe_top" => y < band,
        "stripe_bottom" => y >= h - band,
        "stripe_left" => x < 3,
        "stripe_right" => x >= w - 3,
        "stripe_center" => (w / 2 - 1..=w / 2).contains(&x),
        "stripe_middle" => (v - 0.5).abs() < 0.1,
        "cross" => (w / 2 - 1..=w / 2).contains(&x) || (v - 0.42).abs() < 0.08,
        "saltire" => (u - v).abs() < 0.11 || (u - (1.0 - v)).abs() < 0.11,
        "diagonal_left" => u + v < 1.0,
        "diagonal_right" => u > v,
        "triangle_bottom" => v > 1.0 - (1.0 - (2.0 * u - 1.0).abs()) * 0.5,
        "triangle_top" => v < (1.0 - (2.0 * u - 1.0).abs()) * 0.5,
        "rhombus" => (u - 0.5).abs() / 0.5 + (v - 0.45).abs() / 0.3 <= 1.0,
        "circle" => {
            let (dx, dy) = ((u - 0.5) * wf, (v - 0.42) * hf);
            dx * dx + dy * dy <= (wf * 0.38) * (wf * 0.38)
        }
        "corners" => (x < 3 || x >= w - 3) && (y < 3 || y >= h - 3),
        "gradient_top" => bayer(x, y) < 1.0 - v / 0.65,
        "gradient_bottom" => bayer(x, y) < (v - 0.35) / 0.65,
        "hills" => {
            let phase = f64::from(seed % 7);
            v > 0.6 + 0.08 * (u * std::f64::consts::TAU + phase).sin()
        }
        "waves" => {
            let phase = f64::from(seed % 5);
            let crest = 0.7 + 0.05 * (u * std::f64::consts::PI * 3.0 + phase).sin();
            v > crest
        }
        "pinstripes" => x % 3 == 1,
        "rays" => {
            let a = ((v - 0.35) * hf).atan2((u - 0.5) * wf);
            ((a / (std::f64::consts::PI / 6.0)).floor() as i64).rem_euclid(2) == 0
        }
        _ => false,
    }
}

impl Checked {
    fn r(&self) -> &Recipe {
        &self.recipe
    }

    /// The pattern's colour at a place (`shift` moves it, for «wave»).
    fn cloth(&self, x: usize, y: usize, h: usize, shift: usize) -> Rgb {
        let seed = self.r().seed;
        let (a, b) = (self.main, self.second);
        let xi = x as i64;
        let yi = (y + shift) as i64;
        let band = 1 + (seed % 2) as i64; // 1 or 2 px
        let pick = |second: bool| if second { b } else { a };
        match self.r().background.as_str() {
            "stripes" => pick((xi / band) % 2 == 1),
            "bands" => pick((yi / (band + 1)) % 2 == 1),
            "diagonal" => pick(((xi + yi) / (band + 1)) % 2 == 1),
            "chevrons" => {
                let from_middle = (2 * xi - 9).abs() / 2;
                pick(((yi + from_middle) / 2) % 2 == 1)
            }
            "checks" => pick(((xi / 2) + (yi / 2)) % 2 == 1),
            "scales" | "feathers" => {
                // Rows of arcs, every other row moved by half a scale;
                // feathers are longer and shaded down their length.
                let tall = if self.r().background == "feathers" {
                    4
                } else {
                    3
                };
                let row = yi / tall;
                let off = if row % 2 == 0 { 0 } else { 2 };
                let cx = (xi + off) % 4;
                let cy = yi % tall;
                if cy == tall - 1 || (cy == tall - 2 && (cx == 0 || cx == 3)) {
                    b
                } else if self.r().background == "feathers" {
                    a.mix(b, 0.15 * cy as f64)
                } else {
                    a
                }
            }
            "dots" => {
                let row = yi / 3;
                let off = if row % 2 == 0 { 0 } else { 2 };
                pick(yi % 3 == 1 && (xi + off) % 4 == 1)
            }
            "stars" => pick(hash01(seed, xi, yi, 7) < 0.09),
            "steps" => {
                let steps = 4;
                let step = ((y as i64) * steps / h as i64).min(steps - 1);
                a.mix(b, step as f64 / (steps - 1) as f64)
            }
            "halves" => pick(xi >= (FACE_W / 2) as i64),
            "bricks" => {
                let row = yi / 2;
                let off = if row % 2 == 0 { 0 } else { 2 };
                pick(yi % 2 == 1 || (xi + off) % 4 == 0)
            }
            "drape" => {
                // Deep folds: light ridges and dark valleys down the cloth.
                let fold = [0.0, 0.12, 0.06, -0.1, -0.18, -0.06, 0.1, 0.14, -0.04, -0.16];
                let t = fold[(x + (seed % 3) as usize) % fold.len()];
                a.shade(t)
            }
            "rough" => {
                // Cloth woven in two or three close tones, in clumps.
                let n = hash01(seed, xi / 2, yi / 2, 5) * 0.6 + hash01(seed, xi, yi, 6) * 0.4;
                if n < 0.33 {
                    a.mix(b, 0.5)
                } else if n > 0.8 {
                    a.shade(-0.08)
                } else {
                    a
                }
            }
            _ => a,
        }
    }

    /// The emblem's rows and its top-left corner on a face.
    fn emblem_at(&self, w: usize, h: usize) -> Option<(&'static [&'static str], usize, usize)> {
        let rows = glyph(&self.r().emblem)?;
        let gh = rows.len();
        let gw = rows[0].len();
        let middle = match self.r().place.as_str() {
            "top" => h * 5 / 16,
            "bottom" => h * 11 / 16,
            _ => h * 7 / 16,
        };
        let top = middle
            .saturating_sub(gh / 2)
            .clamp(1, h.saturating_sub(gh + 1).max(1));
        Some((rows, (w - gw) / 2, top))
    }

    /// The face before the emblem: the cloth, the figures and the border.
    fn ground(&self, w: usize, h: usize, shift: usize) -> Face {
        let mut face = Face {
            w,
            h,
            px: Vec::with_capacity(w * h),
            glow: vec![0; w * h],
        };
        for y in 0..h {
            for x in 0..w {
                let mut px = (self.cloth(x, y, h, shift), CLOTH);
                for (i, (shape, c)) in self.layers.iter().enumerate() {
                    if covers(shape, x, y, w, h, self.r().seed) {
                        px = (*c, 1 + i as u8);
                    }
                }
                face.px.push(px);
            }
        }
        self.border(&mut face);
        face
    }

    /// Whether most of the emblem stands out from what it lies on.
    fn emblem_stands_out(&self) -> bool {
        let Some((rows, left, top)) = self.emblem_at(FACE_W, FACE_H) else {
            return true;
        };
        let ground = self.ground(FACE_W, FACE_H, 0);
        let ring = self.r().outline;
        let (mut all, mut seen) = (0, 0);
        for (gy, row) in rows.iter().enumerate() {
            for (gx, c) in row.bytes().enumerate() {
                if c == b'.' {
                    continue;
                }
                all += 1;
                let under = ground.get(left + gx, top + gy).0;
                let good = contrast(self.mark, under) >= MARK_CONTRAST
                    || (ring && contrast(self.mark, under.shade(-0.6)) >= MARK_CONTRAST * 1.5);
                if good {
                    seen += 1;
                }
            }
        }
        seen * 100 >= all * MARK_SEEN
    }

    /// The outside of the cape (`h` = 16) or an elytra wing (`h` = 20), one frame.
    fn face(&self, h: usize, frame: u32, frames: u32) -> Face {
        let shift = if self.r().animation == "wave" {
            (frames - 1 - frame) as usize % 8
        } else {
            0
        };
        let mut face = self.ground(FACE_W, h, shift);
        self.emblem(&mut face);
        self.bevel(&mut face);
        self.animate(&mut face, frame, frames);
        self.light(&mut face);
        face
    }

    fn border(&self, face: &mut Face) {
        let (w, h) = (face.w, face.h);
        let t = (self.trim, TRIM);
        match self.r().border.as_str() {
            "thin" => {
                for x in 0..w {
                    face.set(x, 0, t);
                    face.set(x, h - 1, t);
                }
                for y in 0..h {
                    face.set(0, y, t);
                    face.set(w - 1, y, t);
                }
            }
            "double" => {
                for x in 0..w {
                    face.set(x, h - 1, t);
                    face.set(x, h - 3, t);
                }
                for y in 0..h {
                    face.set(0, y, t);
                    face.set(w - 1, y, t);
                }
            }
            "corners" => {
                for (cx, cy, dx, dy) in [
                    (0, 0, 1i64, 1i64),
                    (w - 1, 0, -1, 1),
                    (0, h - 1, 1, -1),
                    (w - 1, h - 1, -1, -1),
                ] {
                    for k in 0..3i64 {
                        face.set((cx as i64 + dx * k) as usize, cy, t);
                        face.set(cx, (cy as i64 + dy * k) as usize, t);
                    }
                }
            }
            "teeth" => {
                for x in 0..w {
                    face.set(x, h - 1, t);
                    if x % 2 == 0 {
                        face.set(x, h - 2, t);
                    }
                }
            }
            "hem" => {
                for x in 0..w {
                    face.set(x, 0, t);
                    face.set(x, h - 1, t);
                    face.set(x, h - 2, t);
                }
            }
            _ => {}
        }
    }

    fn emblem(&self, face: &mut Face) {
        let Some((rows, left, top)) = self.emblem_at(face.w, face.h) else {
            return;
        };
        let gh = rows.len();
        let gw = rows[0].len();
        let on = |gx: i64, gy: i64| {
            gy >= 0
                && (gy as usize) < gh
                && (0..gw as i64).contains(&gx)
                && rows[gy as usize].as_bytes()[gx as usize] != b'.'
        };
        if self.r().outline {
            for y in 0..face.h {
                for x in 0..face.w {
                    let (gx, gy) = (x as i64 - left as i64, y as i64 - top as i64);
                    if on(gx, gy) {
                        continue;
                    }
                    let near = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                        .iter()
                        .any(|(dx, dy)| on(gx + dx, gy + dy));
                    if near {
                        let under = face.get(x, y).0;
                        let ring = if self.mark.luminance() > under.luminance() {
                            under.shade(-0.6)
                        } else {
                            under.shade(0.5)
                        };
                        face.set(x, y, (ring, RING));
                    }
                }
            }
        }
        for (gy, row) in rows.iter().enumerate() {
            for (gx, c) in row.bytes().enumerate() {
                let tone = match c {
                    b'#' => self.mark,
                    b'+' => self.mark.shade(0.3),
                    b'-' => self.mark.shade(-0.35),
                    _ => continue,
                };
                let (x, y) = (left + gx, top + gy);
                if x < face.w && y < face.h {
                    face.set(x, y, (tone, MARK));
                }
            }
        }
    }

    /// Raised edges: what lies over something else is lit on its upper edge
    /// and shaded on its lower one, and casts a shadow below; the light
    /// decides how much.
    fn bevel(&self, face: &mut Face) {
        let l = f64::from(self.r().light);
        if l == 0.0 {
            return;
        }
        let (w, h) = (face.w, face.h);
        let before = face.px.clone();
        let at = |x: usize, y: usize| before[y * w + x].1;
        for y in 0..h {
            for x in 0..w {
                let (c, me) = before[y * w + x];
                if me == RING {
                    continue;
                }
                let mut t = 0.0;
                if y > 0 && at(x, y - 1) < me {
                    t += 0.07 * l;
                }
                if y + 1 < h && at(x, y + 1) < me {
                    t -= 0.07 * l;
                }
                if x > 0 && at(x - 1, y) < me {
                    t += 0.03 * l;
                }
                if x + 1 < w && at(x + 1, y) < me {
                    t -= 0.03 * l;
                }
                // A shadow under what lies above.
                if y > 0 && at(x, y - 1) > me && at(x, y - 1) != RING {
                    t -= 0.06 * l;
                }
                if t != 0.0 {
                    face.set(x, y, (c.shade(t), me));
                }
            }
        }
    }

    fn animate(&self, face: &mut Face, frame: u32, frames: u32) {
        let seed = self.r().seed;
        let (w, h) = (face.w, face.h);
        match self.r().animation.as_str() {
            "twinkle" => {
                // Six sparks over the cloth, each lit in its own frames.
                let mut dice = Dice::new(seed, 0x7e1);
                for i in 0..6u32 {
                    let x = dice.below(w as u64) as usize;
                    let y = dice.below(h as u64) as usize;
                    let phase = (i * 3 + frame) % 4;
                    let (c, layer) = face.get(x, y);
                    if layer >= TRIM {
                        continue;
                    }
                    match phase {
                        0 => {
                            face.set(x, y, (c.mix(Rgb(255, 255, 240), 0.85), layer));
                            face.lit(x, y, 15);
                        }
                        1 => {
                            face.set(x, y, (c.mix(Rgb(255, 255, 240), 0.4), layer));
                            face.lit(x, y, 8);
                        }
                        _ => {}
                    }
                }
                if matches!(self.r().background.as_str(), "stars" | "dots") {
                    for y in 0..h {
                        for x in 0..w {
                            let (c, layer) = face.get(x, y);
                            if layer == CLOTH
                                && c == self.second
                                && hash01(seed, x as i64, y as i64, i64::from(frame / 2)) < 0.35
                            {
                                face.set(x, y, (c.shade(-0.35), layer));
                            }
                        }
                    }
                }
            }
            "shine" => {
                // A light band down and across the emblem and the border.
                let pos = i64::from(frame) * 3 - 6;
                let mask_all = self.r().emblem == "none" && self.r().border == "none";
                for y in 0..h {
                    for x in 0..w {
                        let (c, layer) = face.get(x, y);
                        if layer < TRIM && !mask_all {
                            continue;
                        }
                        let d = x as i64 + (y as i64) / 2 - pos;
                        if (0..=1).contains(&d) {
                            face.set(x, y, (c.shade(0.55), layer));
                            face.lit(x, y, 12);
                        } else if d == 2 || d == -1 {
                            face.set(x, y, (c.shade(0.25), layer));
                            face.lit(x, y, 6);
                        }
                    }
                }
            }
            "flame" => {
                // Tongues of fire rising from the bottom in the trim and
                // emblem colours.
                let hot = self.mark.shade(0.35);
                for x in 0..w {
                    let base = 3.0 + 2.0 * hash01(seed, x as i64, 0, 1);
                    let flick = 2.0 * hash01(seed, x as i64, i64::from(frame), 2);
                    let tall = (base + flick).round() as usize;
                    for k in 0..tall.min(h) {
                        let y = h - 1 - k;
                        let tip = k + 2 >= tall;
                        let tone = if tip { self.trim } else { hot };
                        face.set(x, y, (tone, TRIM));
                        // Fire glows: brightest at its root.
                        face.lit(x, y, if tip { 11 } else { 15 });
                    }
                }
            }
            "wave" if self.r().background == "solid" => {
                // A lighter ripple running down the plain cloth.
                for y in 0..h {
                    if (y + (frames - frame) as usize).is_multiple_of(5) {
                        for x in 0..w {
                            let (c, layer) = face.get(x, y);
                            if layer == CLOTH {
                                face.set(x, y, (c.shade(0.18), layer));
                            }
                        }
                    }
                }
            }
            "pulse" => {
                let half = frames / 2;
                let t = f64::from(if frame <= half { frame } else { frames - frame })
                    / f64::from(half.max(1));
                for y in 0..h {
                    for x in 0..w {
                        let (c, layer) = face.get(x, y);
                        if layer == MARK {
                            face.set(x, y, (c.mix(c.shade(0.6), t), layer));
                            face.lit(x, y, (t * 15.0).round() as u8);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Light from above, the hang of the cloth: lighter at the shoulders,
    /// darker toward the hem, two soft folds. No random grain: the tones
    /// stay few, as in hand-drawn capes.
    fn light(&self, face: &mut Face) {
        let l = f64::from(self.r().light);
        if l == 0.0 {
            return;
        }
        let seed = self.r().seed;
        let fold_a = 2 + (seed % 2) as usize;
        let fold_b = 6 + ((seed / 2) % 2) as usize;
        let (w, h) = (face.w, face.h);
        for y in 0..h {
            for x in 0..w {
                let (c, layer) = face.get(x, y);
                let mut t = 0.0;
                if y == 0 {
                    t += 0.04 * l;
                }
                // Darker toward the bottom: the last quarter, in two steps.
                let low = y as f64 / h as f64;
                if low > 0.85 {
                    t -= 0.05 * l;
                } else if low > 0.7 {
                    t -= 0.025 * l;
                }
                if y > 2 && layer < TRIM {
                    if x == fold_a || x == fold_b {
                        t -= 0.025 * l;
                    } else if x == fold_a + 1 || x == fold_b + 1 {
                        t += 0.015 * l;
                    }
                }
                if t != 0.0 {
                    face.set(x, y, (c.shade(t), layer));
                }
            }
        }
    }

    /// The whole file: one 64×32 frame per animation step, stacked.
    pub fn draw(&self) -> (Vec<u8>, u32, u32) {
        let (frames, ms) = timing(&self.r().animation);
        let mut out = vec![0u8; W * H * 4 * frames as usize];
        let edge = if self.r().border == "none" {
            self.main.shade(-0.25)
        } else {
            self.trim.shade(-0.1)
        };
        let lining = self.main.shade(-0.35);
        for f in 0..frames {
            let base = f as usize * W * H * 4;
            let mut put = |x: usize, y: usize, c: Rgb| {
                let i = base + (y * W + x) * 4;
                out[i..i + 4].copy_from_slice(&[c.0, c.1, c.2, 255]);
            };
            let cape = self.face(FACE_H, f, frames);
            let wing = self.face(WING_H, f, frames);
            // The cape: outside, lining, sides, top and bottom.
            for y in 0..FACE_H {
                for x in 0..FACE_W {
                    put(1 + x, 1 + y, cape.get(x, y).0);
                    put(
                        12 + x,
                        1 + y,
                        if y % 4 == 3 {
                            lining.shade(-0.06)
                        } else {
                            lining
                        },
                    );
                }
                put(0, 1 + y, edge);
                put(11, 1 + y, edge);
            }
            for x in 0..FACE_W {
                put(1 + x, 0, edge);
                put(11 + x, 0, edge);
            }
            // The elytra: front, back, sides, top and bottom.
            for y in 0..WING_H {
                for x in 0..FACE_W {
                    put(24 + x, 2 + y, wing.get(x, y).0);
                    put(36 + x, 2 + y, lining);
                }
                for k in 0..2 {
                    put(22 + k, 2 + y, edge);
                    put(34 + k, 2 + y, edge);
                }
            }
            for y in 0..2 {
                for x in 0..FACE_W {
                    put(24 + x, y, edge);
                    put(34 + x, y, edge);
                }
            }
        }
        (out, frames, ms)
    }

    /// The cape `size` px wide (64, 128 or 256; anything else is 64), every
    /// frame one under another, with frames and milliseconds as `draw`. The
    /// cape and the elytra are made larger with their staircases rounded
    /// (Scale2x on whole colours, so a dither stays a dither), an edge where
    /// a figure or the emblem lies over the cloth, and a weave at 256; the
    /// lining and the sides are only made larger (stage 5).
    pub fn draw_at(&self, size: usize) -> (Vec<u8>, u32, u32) {
        let k = match size {
            128 => 2,
            256 => 4,
            _ => 1,
        };
        let (small, frames, ms) = self.draw();
        if k == 1 {
            return (small, frames, ms);
        }
        let (bw, bh) = (W * k, H * k);
        let mut out = vec![0u8; bw * bh * 4 * frames as usize];
        for f in 0..frames as usize {
            let from = &small[f * W * H * 4..(f + 1) * W * H * 4];
            let to = &mut out[f * bw * bh * 4..(f + 1) * bw * bh * 4];
            // Everything first only larger.
            for y in 0..bh {
                for x in 0..bw {
                    let i = ((y / k) * W + x / k) * 4;
                    let o = (y * bw + x) * 4;
                    to[o..o + 4].copy_from_slice(&from[i..i + 4]);
                }
            }
            // Then the two faces a player sees, rounded and detailed.
            let frame = f as u32;
            for (face, (x0, y0)) in [
                (self.face(FACE_H, frame, frames), (1, 1)),
                (self.face(WING_H, frame, frames), (24, 2)),
            ] {
                let fine = grow(&face, k);
                let (fw, fh) = (face.w * k, face.h * k);
                for y in 0..fh {
                    for x in 0..fw {
                        let (mut c, kind) = fine[y * fw + x];
                        let lies_over = [(0isize, -1isize), (1, 0), (0, 1), (-1, 0)]
                            .into_iter()
                            .any(|(dx, dy)| {
                                let (Some(nx), Some(ny)) =
                                    (x.checked_add_signed(dx), y.checked_add_signed(dy))
                                else {
                                    return false;
                                };
                                nx < fw && ny < fh && fine[ny * fw + nx].1 < kind
                            });
                        if lies_over {
                            c = c.shade(-0.18);
                        } else if k >= 4 && kind == CLOTH && (x + y) % 2 == 0 {
                            c = c.shade(0.035);
                        }
                        let o = ((y0 * k + y) * bw + x0 * k + x) * 4;
                        to[o..o + 4].copy_from_slice(&[c.0, c.1, c.2, 255]);
                    }
                }
            }
        }
        (out, frames, ms)
    }

    /// The glow mask of `draw_at(size)`'s strip, one level per
    /// pixel, or `None` when nothing glows: the fire, sparks, shine and
    /// pulse of the animations, on the cape and the elytra alike.
    pub fn glow_at(&self, size: usize) -> Option<Vec<u8>> {
        let k = match size {
            128 => 2,
            256 => 4,
            _ => 1,
        };
        let (frames, _) = timing(&self.r().animation);
        let (bw, bh) = (W * k, H * k);
        let mut out = vec![0u8; bw * bh * frames as usize];
        for f in 0..frames {
            let to = &mut out[f as usize * bw * bh..(f as usize + 1) * bw * bh];
            for (face, (x0, y0)) in [
                (self.face(FACE_H, f, frames), (1, 1)),
                (self.face(WING_H, f, frames), (24, 2)),
            ] {
                for y in 0..face.h * k {
                    for x in 0..face.w * k {
                        to[(y0 * k + y) * bw + x0 * k + x] = face.glow[(y / k) * face.w + x / k];
                    }
                }
            }
        }
        crate::glow::any(&out).then_some(out)
    }

    /// The cape's look, for telling apart two capes: the names and the
    /// colours a little rounded; the seed and the light do not count.
    pub fn look(&self) -> String {
        let r = self.r();
        let q = |c: Rgb| format!("{}{}{}", c.0 / 40, c.1 / 40, c.2 / 40);
        let patterned = !matches!(r.background.as_str(), "solid" | "drape" | "rough");
        let layers: Vec<String> = self
            .layers
            .iter()
            .map(|(s, c)| format!("{s}:{}", q(*c)))
            .collect();
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            r.background,
            layers.join(","),
            r.border,
            r.emblem,
            if r.emblem == "none" {
                ""
            } else {
                r.place.as_str()
            },
            r.animation,
            q(self.main),
            if patterned {
                q(self.second)
            } else {
                String::new()
            },
            if r.border == "none" && r.animation != "flame" {
                String::new()
            } else {
                q(self.trim)
            },
            if r.emblem == "none" && r.animation != "flame" {
                String::new()
            } else {
                q(self.mark)
            },
        );
        let digest = Sha256::digest(key.as_bytes());
        digest[..8].iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn recipe() -> Recipe {
        Recipe {
            background: "stars".into(),
            layers: vec![Figure {
                shape: "gradient_bottom".into(),
                color: "#2b3a6a".into(),
            }],
            border: "thin".into(),
            emblem: "moon".into(),
            place: "middle".into(),
            main: "#1b2140".into(),
            second: "#e8d27a".into(),
            trim: "#c9a646".into(),
            mark: "#f2ead0".into(),
            outline: true,
            light: 2,
            animation: "twinkle".into(),
            seed: 4242,
        }
    }

    #[test]
    fn every_large_emblem_fits_and_is_eight_wide() {
        for (name, rows) in BIG {
            assert!(name.ends_with("_big"), "{name}");
            assert!((5..=11).contains(&rows.len()), "{name}");
            for row in rows {
                assert_eq!(row.len(), 8, "{name}");
                assert!(row.bytes().all(|b| b"#+-.".contains(&b)), "{name}");
            }
        }
        let names: Vec<_> = emblems().collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
        assert_eq!(names.len(), 1 + GLYPHS.len() + BIG.len());
    }

    #[test]
    fn every_shape_covers_some_of_the_cloth_and_not_all() {
        for shape in SHAPES {
            for h in [FACE_H, WING_H] {
                let n = (0..h)
                    .flat_map(|y| (0..FACE_W).map(move |x| (x, y)))
                    .filter(|&(x, y)| covers(shape, x, y, FACE_W, h, 1234))
                    .count();
                assert!(n > 0 && n < FACE_W * h, "{shape} {h}: {n}");
            }
        }
    }

    #[test]
    fn the_emblem_sits_where_asked() {
        let mut r = recipe();
        r.emblem = "sword_big".into();
        let tops: Vec<usize> = PLACES
            .iter()
            .map(|p| {
                r.place = (*p).into();
                r.check().unwrap().emblem_at(FACE_W, FACE_H).unwrap().2
            })
            .collect();
        assert!(tops[0] < tops[1] && tops[1] < tops[2], "{tops:?}");
        // Inside the face at every place and on both faces.
        for p in PLACES {
            r.place = p.into();
            let c = r.check().unwrap();
            for h in [FACE_H, WING_H] {
                let (rows, left, top) = c.emblem_at(FACE_W, h).unwrap();
                assert!(left + rows[0].len() <= FACE_W && top + rows.len() < h);
            }
        }
        // The place counts for the look only with an emblem.
        let mut a = recipe();
        a.emblem = "none".into();
        let mut b = a.clone();
        b.place = "top".into();
        assert_eq!(a.check().unwrap().look(), b.check().unwrap().look());
    }

    #[test]
    fn every_emblem_fits_and_is_six_wide() {
        assert!(GLYPHS.len() >= 30);
        for (name, rows) in GLYPHS {
            assert!(rows.len() <= 7 && !rows.is_empty(), "{name}");
            for row in rows {
                assert_eq!(row.len(), 6, "{name}");
                assert!(row.bytes().all(|b| b"#+-.".contains(&b)), "{name}");
            }
            assert!(rows.iter().any(|r| r.contains('#')), "{name}");
        }
        let mut names: Vec<_> = GLYPHS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), GLYPHS.len());
    }

    #[test]
    fn a_recipe_is_checked_field_by_field() {
        assert!(recipe().check().is_ok());
        let mut r = recipe();
        r.background = "plaid; drop table".into();
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.emblem = "swastika".into();
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.main = "red".into();
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.main = "#12345g".into();
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.light = 4;
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.seed = 100_000;
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.place = "left".into();
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.layers[0].shape = "pentagram".into();
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.layers[0].color = "#2b3a6".into();
        assert_eq!(r.check().err(), Some(Refused::Field));
        let mut r = recipe();
        r.layers = vec![r.layers[0].clone(); MAX_LAYERS + 1];
        assert_eq!(r.check().err(), Some(Refused::Field));
        let unknown = r##"{"background":"solid","layers":[],"border":"none","emblem":"none",
            "place":"middle","main":"#000000",
            "second":"#ffffff","trim":"#ffffff","mark":"#ffffff","outline":false,"light":0,
            "animation":"none","seed":1,"script":"x"}"##;
        assert!(serde_json::from_str::<Recipe>(unknown).is_err());
        let extra = r##"{"shape":"cross","color":"#ffffff","opacity":1}"##;
        assert!(serde_json::from_str::<Figure>(extra).is_err());
    }

    #[test]
    fn a_poor_cape_is_refused_before_it_is_drawn() {
        // An emblem the colour of the cloth.
        let mut r = recipe();
        r.background = "solid".into();
        r.main = "#305080".into();
        r.mark = "#3a5a8a".into();
        r.outline = false;
        assert_eq!(r.check().err(), Some(Refused::Contrast));
        // A pattern in two colours no one can tell apart.
        let mut r = recipe();
        r.second = "#1c2242".into();
        assert_eq!(r.check().err(), Some(Refused::FlatPattern));
        // A border lost in the cloth.
        let mut r = recipe();
        r.trim = "#1d2343".into();
        assert_eq!(r.check().err(), Some(Refused::Contrast));
        // A figure the colour of the cloth.
        let mut r = recipe();
        r.layers[0].color = "#1d2342".into();
        assert_eq!(r.check().err(), Some(Refused::FlatPattern));
        // An emblem on loud stripes.
        let mut r = recipe();
        r.background = "stripes".into();
        assert_eq!(r.check().err(), Some(Refused::Busy));
        // The same stripes quiet, or with no emblem, are fine.
        r.second = "#2a3360".into();
        assert!(r.check().is_ok());
        let mut r = recipe();
        r.background = "stripes".into();
        r.emblem = "none".into();
        assert!(r.check().is_ok());
        // An emblem on a light figure in a light colour is lost there.
        let mut r = recipe();
        r.background = "solid".into();
        r.layers = vec![Figure {
            shape: "half_top".into(),
            color: "#efe6c8".into(),
        }];
        r.place = "top".into();
        r.outline = false;
        assert_eq!(r.check().err(), Some(Refused::Contrast));
        r.place = "bottom".into();
        assert!(r.check().is_ok());
        // A pulse with no emblem.
        let mut r = recipe();
        r.emblem = "none".into();
        r.animation = "pulse".into();
        assert_eq!(r.check().err(), Some(Refused::Animation));
    }

    #[test]
    fn the_same_recipe_draws_the_same_picture() {
        let a = recipe().check().unwrap().draw();
        let b = recipe().check().unwrap().draw();
        assert_eq!(a, b);
        assert_eq!((a.0.len(), a.1, a.2), (W * H * 8 * 4, 8, 150));
        let mut other = recipe();
        other.seed = 7;
        assert_ne!(other.check().unwrap().draw().0, a.0);
        // The seed does not make another cape.
        assert_eq!(
            other.check().unwrap().look(),
            recipe().check().unwrap().look()
        );
        let mut other = recipe();
        other.emblem = "sun".into();
        assert_ne!(
            other.check().unwrap().look(),
            recipe().check().unwrap().look()
        );
    }

    #[test]
    fn every_part_draws_a_whole_cape() {
        for background in BACKGROUNDS {
            for border in BORDERS {
                for animation in ANIMATIONS {
                    for emblem in ["none", "sun", "gift", "tree_big", "sword_big"] {
                        let mut r = recipe();
                        r.background = background.into();
                        r.border = border.into();
                        r.animation = animation.into();
                        r.emblem = emblem.into();
                        if background == "stripes" {
                            r.second = "#2a3360".into();
                        }
                        let Ok(checked) = r.check() else { continue };
                        let (frames, _) = timing(animation);
                        let (rgba, drawn, _) = checked.draw();
                        assert_eq!(drawn, frames);
                        assert_eq!(rgba.len(), W * H * 4 * frames as usize);
                        // The outside and the wing are opaque in every frame.
                        for f in 0..frames as usize {
                            for (x, y) in [(1, 1), (10, 16), (24, 2), (33, 21)] {
                                assert_eq!(rgba[f * W * H * 4 + (y * W + x) * 4 + 3], 255);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_cape_is_drawn_larger_from_the_same_recipe() {
        let checked = recipe().check().expect("checked");
        let (small, frames, ms) = checked.draw();
        assert_eq!(checked.draw_at(64), (small.clone(), frames, ms));
        for (size, k) in [(128, 2), (256, 4)] {
            let (big, f, m) = checked.draw_at(size);
            assert_eq!((f, m), (frames, ms));
            assert_eq!(big.len(), W * k * H * k * 4 * frames as usize);
            // What is filled and what is empty stays so, as the game reads it.
            for y in 0..H * k {
                for x in 0..W * k {
                    let a = small[((y / k) * W + x / k) * 4 + 3];
                    assert_eq!(big[(y * W * k + x) * 4 + 3], a, "{size} at {x},{y}");
                }
            }
            assert_eq!(checked.draw_at(size).0, big);
            // The lining is only made larger.
            let (x, y) = (14, 3);
            let o = ((y * k) * W * k + x * k) * 4;
            let i = (y * W + x) * 4;
            assert_eq!(big[o..o + 4], small[i..i + 4]);
        }
    }

    #[test]
    fn every_shape_and_large_emblem_draws() {
        for shape in SHAPES {
            for (emblem, _) in BIG {
                let mut r = recipe();
                r.layers = vec![Figure {
                    shape: shape.into(),
                    color: "#3d2a5c".into(),
                }];
                r.emblem = emblem.into();
                r.light = 3;
                let checked = r.check().expect(shape);
                let (rgba, _, _) = checked.draw();
                assert!(rgba.chunks(4).any(|p| p[3] == 255), "{shape} {emblem}");
            }
        }
    }

    #[test]
    fn fire_and_sparks_glow_a_wave_does_not() {
        let mut r = recipe();
        for (animation, glows) in [
            ("none", false),
            ("wave", false),
            ("flame", true),
            ("twinkle", true),
            ("shine", true),
            ("pulse", true),
        ] {
            r.animation = animation.into();
            let checked = r.check().expect(animation);
            let (frames, _) = timing(animation);
            for size in SIZES {
                let mask = checked.glow_at(size);
                assert_eq!(mask.is_some(), glows, "{animation} {size}");
                if let Some(mask) = mask {
                    let (rgba, f, _) = checked.draw_at(size);
                    assert_eq!((mask.len() * 4, f), (rgba.len(), frames), "{animation}");
                    assert!(mask.iter().all(|&l| l <= crate::glow::FULL));
                }
            }
        }
        // Fire glows brightest at its root, in the cape's bottom row.
        r.animation = "flame".into();
        let mask = r.check().expect("flame").glow_at(64).expect("a mask");
        assert_eq!(mask[16 * W + 5], 15);
        // The lining never glows.
        assert_eq!(mask[5 * W + 14], 0);
    }
}
