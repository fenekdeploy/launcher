//! Recipes made without a model (stage 3): "Random", "Similar" and
//! the constructor's changes. They run in the launcher, cost nothing and need
//! no account; every recipe they give has passed `Recipe::check`.

use crate::skin::{
    ARMS, BODIES, BOTTOMS, BROWS, EARS, EXTRAS, EYES, FACES, GLOVES, HAIRS, HEADWEAR, LOOK, MOUTHS,
    ODDS, PATTERNS, Recipe, SHOES, STYLES, TAILS, TOPS, WINGS,
};

/// Every part of a recipe by its field's name, in the constructor's order.
pub const PARTS: [(&str, &[&str]); 19] = [
    ("hair", &HAIRS),
    ("headwear", &HEADWEAR),
    ("ears", &EARS),
    ("eyes", &EYES),
    ("face", &FACES),
    ("mouth", &MOUTHS),
    ("brows", &BROWS),
    ("top", &TOPS),
    ("pattern", &PATTERNS),
    ("bottom", &BOTTOMS),
    ("shoes", &SHOES),
    ("gloves", &GLOVES),
    ("odd", &ODDS),
    ("extra", &EXTRAS),
    ("wings", &WINGS),
    ("tail", &TAILS),
    ("body", &BODIES),
    ("arms", &ARMS),
    ("style", &STYLES),
];

/// Every colour of a recipe by its name.
pub const COLORS: [&str; 8] = [
    "skin", "hair", "eyes", "top", "top2", "bottom", "shoes", "accent",
];

/// Skin tones, light to dark, and a few for robots and zombies.
const SKIN_TONES: [&str; 7] = [
    "#f6d7c3", "#f1c8a8", "#e0ac85", "#c68863", "#a0663f", "#7a4a2c", "#5a3622",
];
const HAIR: [&str; 12] = [
    "#1b1515", "#3a2418", "#6b4226", "#a8642c", "#e8c35a", "#f5f5f5", "#8a8f99", "#e53935",
    "#ff39a7", "#00d8ef", "#7b3fc4", "#58f52e",
];
/// Players' favourite base: black or a deep colour …
const DEEP: [&str; 7] = [
    "#151515", "#222222", "#1f2a44", "#2d2d2d", "#3a2a1e", "#1e3d2b", "#4a1420",
];
/// … with one vivid accent.
const VIVID: [&str; 10] = [
    "#e51d2a", "#f28c1e", "#f2c12e", "#3fbf3a", "#1f7fd6", "#00d8ef", "#ff39a7", "#9b4dff",
    "#f4f4f4", "#58f52e",
];
const EYE_COLORS: [&str; 7] = [
    "#1464d2", "#167b46", "#5a3622", "#00d8ef", "#e51d2a", "#9b4dff", "#2b2b2b",
];
const LIGHT: [&str; 4] = ["#f4f4f4", "#eeeeee", "#d8d8d8", "#c9b79c"];

/// The seed's largest value, as `Recipe::check` takes it.
const MAX_SEED: u64 = 99_999;
/// Tries before giving up on a recipe that passes the check.
const TRIES: usize = 64;

/// A small, fast, seeded random source (SplitMix64): the same seed gives the
/// same recipes, here and in the tests.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    pub fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `n` (`n` > 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.roll() % n.max(1) as u64) as usize
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: u64) -> bool {
        self.roll() % 100 < percent
    }

    pub fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }

    fn seed(&mut self) -> u32 {
        (self.roll() % (MAX_SEED + 1)) as u32
    }
}

impl Recipe {
    /// Puts `value` in the part `field`; false when either is not ours.
    pub fn set_part(&mut self, field: &str, value: &str) -> bool {
        let Some((_, list)) = PARTS.iter().find(|(name, _)| *name == field) else {
            return false;
        };
        let Some(value) = list.iter().find(|name| **name == value) else {
            return false;
        };
        let slot = match field {
            "hair" => &mut self.hair,
            "headwear" => &mut self.headwear,
            "eyes" => &mut self.eyes,
            "face" => &mut self.face,
            "mouth" => &mut self.mouth,
            "brows" => &mut self.brows,
            "top" => &mut self.top,
            "pattern" => &mut self.pattern,
            "bottom" => &mut self.bottom,
            "shoes" => &mut self.shoes,
            "gloves" => &mut self.gloves,
            "extra" => &mut self.extra,
            "ears" => &mut self.ears,
            "wings" => &mut self.wings,
            "tail" => &mut self.tail,
            "odd" => &mut self.odd,
            "body" => &mut self.body,
            "arms" => &mut self.arms,
            "style" => &mut self.style,
            _ => return false,
        };
        (*value).clone_into(slot);
        true
    }

    /// The part `field` holds, if it is one.
    pub fn part(&self, field: &str) -> Option<&str> {
        Some(match field {
            "hair" => &self.hair,
            "headwear" => &self.headwear,
            "eyes" => &self.eyes,
            "face" => &self.face,
            "mouth" => &self.mouth,
            "brows" => &self.brows,
            "top" => &self.top,
            "pattern" => &self.pattern,
            "bottom" => &self.bottom,
            "shoes" => &self.shoes,
            "gloves" => &self.gloves,
            "extra" => &self.extra,
            "ears" => &self.ears,
            "wings" => &self.wings,
            "tail" => &self.tail,
            "odd" => &self.odd,
            "body" => &self.body,
            "arms" => &self.arms,
            "style" => &self.style,
            _ => return None,
        })
    }

    /// Puts a `#rrggbb` colour in the slot `name`; false when either is not
    /// one (the colour is written in lower case).
    pub fn set_color(&mut self, name: &str, hex: &str) -> bool {
        if crate::cape::color(hex).is_none() {
            return false;
        }
        let c = &mut self.colors;
        let slot = match name {
            "skin" => &mut c.skin,
            "hair" => &mut c.hair,
            "eyes" => &mut c.eyes,
            "top" => &mut c.top,
            "top2" => &mut c.top2,
            "bottom" => &mut c.bottom,
            "shoes" => &mut c.shoes,
            "accent" => &mut c.accent,
            _ => return false,
        };
        *slot = hex.to_ascii_lowercase();
        true
    }
}

/// A new recipe from nothing (`Random`): a body, clothes a player would
/// wear and a black or deep base with one vivid accent, as players draw.
pub fn random(seed: u64) -> Recipe {
    let mut d = Dice::new(seed);
    // A character with an idea more often than not: a knight, a cook, a fox.
    let theme = d.chance(THEMED).then(|| d.below(THEMES.len()));
    for _ in 0..TRIES {
        let mut r = one(&mut d);
        if let Some(theme) = theme {
            themed(&mut r, THEMES[theme], &mut d);
        }
        if r.check().is_ok() {
            return r;
        }
    }
    fallback(seed)
}

fn one(d: &mut Dice) -> Recipe {
    let body = if d.chance(92) {
        "human"
    } else {
        d.pick(&["robot", "zombie"])
    };
    let skin = match body {
        "robot" => d.pick(&["#9aa3ad", "#c7ccd2", "#5d6670"]),
        "zombie" => d.pick(&["#5f9a4a", "#6fae5c"]),
        _ => d.pick(&SKIN_TONES),
    };
    let vivid = d.pick(&VIVID);
    let deep_top = d.chance(60);
    let top = if deep_top { d.pick(&DEEP) } else { vivid };
    let top2 = if deep_top { vivid } else { d.pick(&DEEP) };
    let headwear = if d.chance(25) {
        d.pick(&HEADWEAR[1..])
    } else {
        "none"
    };
    Recipe {
        body: body.to_owned(),
        arms: d.pick(&ARMS).to_owned(),
        style: d.pick(&STYLES).to_owned(),
        eyes: d.pick(&EYES).to_owned(),
        mouth: d.pick(&MOUTHS).to_owned(),
        brows: d.pick(&BROWS).to_owned(),
        face: if d.chance(40) {
            d.pick(&FACES[1..])
        } else {
            "none"
        }
        .to_owned(),
        hair: d.pick(&HAIRS[1..]).to_owned(),
        headwear: headwear.to_owned(),
        top: d.pick(&TOPS[1..]).to_owned(),
        pattern: if d.chance(50) {
            d.pick(&PATTERNS[1..])
        } else {
            "plain"
        }
        .to_owned(),
        bottom: d.pick(&BOTTOMS[1..]).to_owned(),
        shoes: d.pick(&SHOES[1..]).to_owned(),
        gloves: if d.chance(25) {
            d.pick(&GLOVES[1..])
        } else {
            "none"
        }
        .to_owned(),
        extra: if d.chance(30) {
            d.pick(&EXTRAS[1..])
        } else {
            "none"
        }
        .to_owned(),
        colors: crate::skin::Colors {
            skin: skin.to_owned(),
            hair: d.pick(&HAIR).to_owned(),
            eyes: d.pick(&EYE_COLORS).to_owned(),
            top: top.to_owned(),
            top2: top2.to_owned(),
            bottom: d.pick(&DEEP).to_owned(),
            shoes: if d.chance(50) {
                d.pick(&LIGHT)
            } else {
                d.pick(&DEEP)
            }
            .to_owned(),
            accent: vivid.to_owned(),
        },
        seed: d.seed(),
        ears: rare(d, 6, &EARS),
        wings: rare(d, 4, &WINGS),
        tail: rare(d, 4, &TAILS),
        odd: rare(d, 20, &ODDS),
        emblem: None,
        v: LOOK,
    }
}

/// A part other than none `percent` times in a hundred.
fn rare(d: &mut Dice, percent: u64, list: &[&str]) -> String {
    if d.chance(percent) {
        d.pick(&list[1..])
    } else {
        "none"
    }
    .to_owned()
}

/// Recipes given a theme by "Random", in a hundred.
const THEMED: u64 = 45;

/// A character with an idea: the parts and colours that tell it, each a
/// choice among a few; the rest stays as the dice made it.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    parts: &'static [(&'static str, &'static [&'static str])],
    colors: &'static [(&'static str, &'static [&'static str])],
}

const METAL: &[&str] = &["#9aa3ad", "#c7ccd2", "#7d858f"];
const GOLD: &[&str] = &["#f2c12e", "#d4a017", "#e8b923"];
const WHITES: &[&str] = &["#f4f4f4", "#eeeeee", "#e8e8e8"];
const BLACKS: &[&str] = &["#151515", "#222222", "#2d2d2d"];
const REDS: &[&str] = &["#e51d2a", "#b0141e", "#c62828"];

/// The themes "Random" picks from.
pub const THEMES: [Theme; 14] = [
    Theme {
        name: "knight",
        parts: &[
            ("top", &["armor"]),
            ("bottom", &["armor"]),
            ("shoes", &["metal"]),
            ("gloves", &["gauntlets"]),
            ("headwear", &["open_helmet", "helmet", "none"]),
            ("pattern", &["plain", "emblem"]),
            ("odd", &["shoulder_pad", "none"]),
            ("extra", &["cape_collar", "none", "sash"]),
            ("wings", &["none"]),
            ("tail", &["none"]),
            ("ears", &["none"]),
        ],
        colors: &[
            ("top", METAL),
            ("bottom", METAL),
            ("shoes", &["#5d6670", "#3a3f45"]),
            ("accent", GOLD),
            ("top2", REDS),
        ],
    },
    Theme {
        name: "astronaut",
        parts: &[
            ("top", &["spacesuit"]),
            ("bottom", &["leggings", "armor"]),
            ("shoes", &["boots", "high_boots"]),
            ("gloves", &["gloves"]),
            ("headwear", &["helmet", "none"]),
            ("pattern", &["plain"]),
            ("odd", &["arm_band", "none", "watch"]),
            ("extra", &["backpack", "none"]),
        ],
        colors: &[
            ("top", WHITES),
            ("bottom", WHITES),
            ("shoes", &["#9aa3ad", "#5d6670"]),
            ("top2", &["#f28c1e", "#1f7fd6", "#e51d2a"]),
            ("accent", &["#f28c1e", "#1f7fd6", "#e51d2a", "#00d8ef"]),
        ],
    },
    Theme {
        name: "cook",
        parts: &[
            ("top", &["uniform", "longsleeve", "tshirt"]),
            ("pattern", &["plain"]),
            ("bottom", &["pants", "jeans"]),
            ("headwear", &["chef_hat"]),
            ("extra", &["scarf", "none", "necklace"]),
            ("face", &["none", "mustache"]),
            ("odd", &["none", "bandage", "watch"]),
        ],
        colors: &[
            ("top", WHITES),
            ("top2", BLACKS),
            ("accent", REDS),
            ("bottom", &["#151515", "#2d2d2d", "#1f2a44"]),
        ],
    },
    Theme {
        name: "wizard",
        parts: &[
            ("top", &["robe"]),
            ("headwear", &["wizard_hat"]),
            ("face", &["beard", "none", "glasses"]),
            ("pattern", &["plain", "flowers", "belt"]),
            ("extra", &["necklace", "cape_collar", "none"]),
            ("shoes", &["boots", "sandals"]),
        ],
        colors: &[
            ("top", &["#1f2a44", "#3b1f6b", "#2a1650", "#0f3d3a"]),
            ("accent", GOLD),
            ("top2", &["#9b4dff", "#00d8ef", "#f4f4f4"]),
        ],
    },
    Theme {
        name: "pirate",
        parts: &[
            ("headwear", &["pirate_hat", "bandana"]),
            ("face", &["eyepatch", "mustache", "beard"]),
            ("top", &["coat", "vest", "longsleeve"]),
            ("pattern", &["plain", "stripes"]),
            ("bottom", &["pants", "shorts"]),
            ("shoes", &["high_boots", "boots"]),
            ("extra", &["sash", "holster", "belt_bag"]),
            ("odd", &["none", "bandage", "arm_band"]),
        ],
        colors: &[
            ("top", &["#7a1420", "#151515", "#1f2a44", "#4a1420"]),
            ("top2", WHITES),
            ("accent", GOLD),
            ("bottom", &["#3a2a1e", "#151515", "#c9b79c"]),
            ("shoes", &["#3a2418", "#151515"]),
        ],
    },
    Theme {
        name: "ninja",
        parts: &[
            ("top", &["kimono", "hoodie"]),
            ("pattern", &["plain", "belt"]),
            ("bottom", &["pants"]),
            ("face", &["mask"]),
            ("headwear", &["headband", "hood", "none"]),
            ("gloves", &["wristbands", "gloves"]),
            ("shoes", &["sandals", "boots"]),
            ("extra", &["sash", "none"]),
            ("eyes", &["angry", "normal", "sleepy"]),
        ],
        colors: &[
            ("top", BLACKS),
            ("bottom", BLACKS),
            ("top2", REDS),
            ("accent", &["#e51d2a", "#9b4dff", "#00d8ef", "#f2c12e"]),
            ("shoes", BLACKS),
        ],
    },
    Theme {
        name: "angel",
        parts: &[
            ("wings", &["angel"]),
            ("top", &["dress", "robe", "tshirt"]),
            ("pattern", &["plain", "belt"]),
            ("headwear", &["none", "crown"]),
            ("shoes", &["sandals", "sneakers"]),
            ("tail", &["none"]),
            ("ears", &["none"]),
        ],
        colors: &[
            ("top", &["#cfe8ff", "#ffe8a3", "#1f2a44", "#7fc4e8"]),
            ("accent", GOLD),
            ("hair", &["#e8c35a", "#f5f5f5", "#a8642c"]),
            ("top2", &["#1f7fd6", "#9b4dff", "#f2c12e"]),
        ],
    },
    Theme {
        name: "demon",
        parts: &[
            ("wings", &["bat", "none"]),
            ("tail", &["devil", "dragon"]),
            ("headwear", &["horns"]),
            ("eyes", &["glow", "angry", "cat"]),
            ("top", &["hoodie", "jacket", "tank", "coat"]),
            ("ears", &["none", "elf"]),
        ],
        colors: &[
            ("top", BLACKS),
            ("accent", REDS),
            ("eyes", &["#e51d2a", "#f2c12e", "#9b4dff"]),
            ("top2", REDS),
        ],
    },
    Theme {
        name: "fox",
        parts: &[
            ("ears", &["fox"]),
            ("tail", &["fox"]),
            ("top", &["kimono", "hoodie", "sweater"]),
            ("eyes", &["cat", "normal", "big"]),
            ("headwear", &["none"]),
            ("wings", &["none"]),
        ],
        colors: &[
            ("hair", &["#e8762c", "#f28c1e", "#f5f5f5", "#a8642c"]),
            ("accent", &["#e51d2a", "#f2c12e", "#9b4dff"]),
        ],
    },
    Theme {
        name: "doctor",
        parts: &[
            ("top", &["coat"]),
            ("pattern", &["plain"]),
            ("face", &["glasses", "none", "mask"]),
            ("bottom", &["pants", "jeans"]),
            ("headwear", &["none"]),
            ("odd", &["watch", "none"]),
            ("extra", &["necklace", "none"]),
        ],
        colors: &[
            ("top", WHITES),
            ("top2", &["#7fc4e8", "#3fbf3a", "#1f7fd6"]),
            ("accent", &["#1f7fd6", "#3fbf3a", "#e51d2a"]),
        ],
    },
    Theme {
        name: "firefighter",
        parts: &[
            ("top", &["jacket", "coat"]),
            ("pattern", &["stripes", "belt"]),
            ("bottom", &["cargo", "pants"]),
            ("headwear", &["helmet", "cap"]),
            ("shoes", &["high_boots"]),
            ("gloves", &["gloves"]),
            ("extra", &["tool_belt", "none"]),
        ],
        colors: &[
            ("top", &["#b0141e", "#2d2d2d", "#c9a227"]),
            ("top2", &["#f2c12e", "#d8d8d8"]),
            ("accent", &["#f2c12e", "#e51d2a"]),
            ("shoes", BLACKS),
        ],
    },
    Theme {
        name: "elf",
        parts: &[
            ("ears", &["elf"]),
            ("top", &["vest", "longsleeve", "coat"]),
            ("hair", &["long", "swept", "braid", "ponytail"]),
            ("bottom", &["leggings", "pants"]),
            ("shoes", &["high_boots", "boots"]),
            ("extra", &["satchel", "cape_collar", "none"]),
            ("headwear", &["none", "headband"]),
        ],
        colors: &[
            ("top", &["#1e3d2b", "#3a6b2a", "#2f5d3a", "#5a3622"]),
            ("top2", &["#c9b79c", "#e8c35a"]),
            ("accent", &["#e8c35a", "#c9b79c", "#3fbf3a"]),
            ("bottom", &["#3a2a1e", "#1e3d2b"]),
        ],
    },
    Theme {
        name: "bunny",
        parts: &[
            ("ears", &["bunny"]),
            ("top", &["hoodie", "sweater", "dress"]),
            ("headwear", &["none"]),
            ("face", &["blush", "none"]),
            ("mouth", &["smile", "open"]),
        ],
        colors: &[
            ("top", &["#ffb3d1", "#f4f4f4", "#cfe8ff", "#ff39a7"]),
            ("hair", &["#f5f5f5", "#e8c35a", "#8a8f99", "#3a2418"]),
        ],
    },
    Theme {
        name: "mechanic",
        parts: &[
            ("bottom", &["overalls"]),
            ("top", &["tshirt", "longsleeve"]),
            ("pattern", &["plain"]),
            ("extra", &["tool_belt", "none"]),
            ("gloves", &["gloves", "none"]),
            ("odd", &["watch", "bandage", "none"]),
            ("headwear", &["cap", "bandana", "none"]),
            ("shoes", &["boots"]),
        ],
        colors: &[
            ("bottom", &["#1f4e8a", "#3a3f45", "#c9a227", "#b0141e"]),
            ("top", &["#f4f4f4", "#d8d8d8", "#222222"]),
            ("accent", &["#f2c12e", "#e51d2a"]),
        ],
    },
];

/// Gives `r` a theme's parts and colours, each picked by the dice; a
/// person, as every theme is.
fn themed(r: &mut Recipe, theme: Theme, d: &mut Dice) {
    if r.body != "human" {
        r.body = "human".to_owned();
        r.set_color("skin", d.pick(&SKIN_TONES));
    }
    for (field, names) in theme.parts {
        r.set_part(field, d.pick(names));
    }
    for (name, colors) in theme.colors {
        r.set_color(name, d.pick(colors));
    }
}

/// A recipe that always passes: a hoodie and jeans.
fn fallback(seed: u64) -> Recipe {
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
        colors: crate::skin::Colors {
            skin: "#e0ac85".into(),
            hair: "#3a2418".into(),
            eyes: "#1464d2".into(),
            top: "#151515".into(),
            top2: "#e51d2a".into(),
            bottom: "#1f2a44".into(),
            shoes: "#f4f4f4".into(),
            accent: "#e51d2a".into(),
        },
        seed: (seed % (MAX_SEED + 1)) as u32,
        ears: "none".into(),
        wings: "none".into(),
        tail: "none".into(),
        odd: "none".into(),
        emblem: None,
        v: LOOK,
    }
}

/// The parts "Similar" may change: small things, never the body or the
/// clothes' kind, so the four stay the same character.
const SMALL: [&str; 9] = [
    "hair", "headwear", "face", "eyes", "mouth", "pattern", "shoes", "extra", "odd",
];

/// Four recipes like `base` (`Similar`): another seed and one or two small
/// parts changed in each, the colours kept. Each passes the check and none
/// is `base` again.
pub fn similar(base: &Recipe, seed: u64) -> Vec<Recipe> {
    let mut d = Dice::new(seed);
    let mut out: Vec<Recipe> = Vec::new();
    for _ in 0..TRIES * 4 {
        if out.len() == 4 {
            break;
        }
        let mut r = base.clone();
        r.seed = d.seed();
        // A new seed draws a new picture anyway: in the newest look.
        r.v = LOOK;
        let changes = 1 + d.below(2);
        for _ in 0..changes {
            let field = d.pick(&SMALL);
            let Some((_, list)) = PARTS.iter().find(|(name, _)| *name == field) else {
                continue;
            };
            let value = d.pick(list);
            r.set_part(field, value);
        }
        let same_parts = PARTS
            .iter()
            .all(|(field, _)| r.part(field) == base.part(field));
        if same_parts || out.contains(&r) || r.check().is_err() {
            continue;
        }
        out.push(r);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_random_recipe_always_passes_and_repeats_by_its_seed() {
        for seed in 0..500 {
            let r = random(seed);
            assert!(r.check().is_ok(), "{seed}");
            assert_eq!(r, random(seed));
        }
        assert_ne!(random(1), random(2));
    }

    #[test]
    fn similar_ones_are_four_new_ones_of_the_same_character() {
        for seed in 0..100 {
            let base = random(seed);
            let four = similar(&base, seed + 7);
            assert_eq!(four.len(), 4, "{seed}");
            for r in &four {
                assert!(r.check().is_ok());
                assert_eq!(r.colors, base.colors);
                assert_eq!(
                    (&r.body, &r.top, &r.bottom),
                    (&base.body, &base.top, &base.bottom)
                );
                assert!(PARTS.iter().any(|(f, _)| r.part(f) != base.part(f)));
            }
        }
    }

    #[test]
    fn every_theme_names_our_parts_and_colours_and_draws() {
        for theme in THEMES {
            for (field, names) in theme.parts {
                for name in *names {
                    let mut r = random(1);
                    assert!(r.set_part(field, name), "{} {field} {name}", theme.name);
                }
            }
            for (name, colors) in theme.colors {
                for color in *colors {
                    let mut r = random(1);
                    assert!(r.set_color(name, color), "{} {name} {color}", theme.name);
                }
            }
        }
        // Each theme comes out of "Random" and passes.
        let mut seen = std::collections::HashSet::new();
        for seed in 0..4000 {
            let mut d = Dice::new(seed);
            if !d.chance(THEMED) {
                continue;
            }
            let theme = THEMES[d.below(THEMES.len())];
            let r = random(seed);
            assert!(r.check().is_ok());
            if r.body == "human"
                && theme
                    .parts
                    .iter()
                    .all(|(f, names)| names.contains(&r.part(f).unwrap()))
            {
                seen.insert(theme.name);
            }
        }
        assert_eq!(seen.len(), THEMES.len(), "{seen:?}");
    }

    #[test]
    fn only_our_parts_and_colours_are_set() {
        let mut r = random(3);
        assert!(r.set_part("hair", "long"));
        assert_eq!(r.hair, "long");
        assert!(!r.set_part("hair", "wig"));
        assert!(!r.set_part("script", "long"));
        assert!(!r.set_part("colors", "long"));
        assert!(r.set_color("hair", "#ABCDEF"));
        assert_eq!(r.colors.hair, "#abcdef");
        assert!(!r.set_color("hair", "red"));
        assert!(!r.set_color("hair", "#abcdef\u{202e}"));
        assert!(!r.set_color("glow", "#abcdef"));
        for (field, list) in PARTS {
            for value in list {
                let mut r = random(5);
                assert!(r.set_part(field, value));
                assert_eq!(r.part(field), Some(*value));
            }
        }
    }
}
