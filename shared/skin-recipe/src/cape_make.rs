//! Cape recipes made without a model: "Random", "Similar", matching a
//! cape to a skin recipe, and the constructor's per-part edits. Every recipe
//! returned has passed `cape::Recipe::check`.

use crate::cape::{
    self, ANIMATIONS, BACKGROUNDS, BORDERS, Figure, MAX_LAYERS, PLACES, Recipe, Rgb, SHAPES,
    animation_fits, color, contrast, hex,
};
use crate::make::Dice;
use crate::skin;

/// Colour slots a cape constructor can change.
pub const COLORS: [&str; 4] = ["main", "second", "trim", "mark"];

/// Editable part fields offered by the constructor, in order.
pub const FIELDS: [&str; 10] = [
    "background",
    "layer0",
    "layer1",
    "layer2",
    "border",
    "emblem",
    "place",
    "light",
    "outline",
    "animation",
];

const LIGHTS: [&str; 4] = ["0", "1", "2", "3"];
const BOOLS: [&str; 2] = ["false", "true"];

const MAX_SEED: u64 = 99_999;
const TRIES: usize = 64;

/// Curated cape palettes: (main, second, trim, mark).
/// Every palette keeps clean hues, clear contrast for trim and emblem, and a
/// quiet second tone so patterns never drown out emblems.
const PALETTES: [(&str, &str, &str, &str); 14] = [
    ("#1b2640", "#2a3b61", "#d9b04c", "#f5d77a"), // midnight & gold
    ("#6e1423", "#922234", "#e3c066", "#f7e7b4"), // crimson & gold
    ("#183a2c", "#265742", "#c8a951", "#f1e8c4"), // forest & brass
    ("#22242a", "#383c47", "#4ad0e8", "#e8fbff"), // obsidian & cyan
    ("#331b4d", "#4b2c6e", "#d49bff", "#f7e6ff"), // royal violet & silver
    ("#16395c", "#245482", "#7cd4ff", "#f2faff"), // ocean & ice
    ("#3d2215", "#5a3522", "#e8942c", "#ffe08a"), // hearth & ember
    ("#242424", "#3d3d3d", "#e53935", "#ffd6d6"), // dark & scarlet
    ("#e8e2d3", "#cfc5b0", "#b88a2e", "#2b2520"), // ivory & royal dark
    ("#1e2b22", "#2f4436", "#58c964", "#e2ffe6"), // moss & emerald
    ("#4a1834", "#6b264d", "#ff6bb5", "#ffe4f2"), // berry & rose
    ("#1b3540", "#29505e", "#e8b339", "#fff1c2"), // teal & amber
    ("#2d2a38", "#433f52", "#c2c9d6", "#ffffff"), // slate & frost
    ("#5c1f14", "#823120", "#f2a93b", "#fff0c4"), // ember & sun
];

/// Large emblems that read cleanly on a 10×16 cape face.
const FEATURE_EMBLEMS: [&str; 24] = [
    "sun_big",
    "moon_big",
    "star_big",
    "tree_big",
    "flame_big",
    "sword_big",
    "heart_big",
    "skull_big",
    "crown_big",
    "shield_big",
    "leaf_big",
    "snowflake_big",
    "eye_big",
    "cat_big",
    "ghost_big",
    "pumpkin_big",
    "mushroom_big",
    "gem_big",
    "lightning_big",
    "anchor_big",
    "pine_big",
    "mountain_big",
    "paw_big",
    "bat_big",
];

const CALM_BG: [&str; 6] = ["solid", "drape", "rough", "stars", "dots", "feathers"];
const BOLD_BG: [&str; 9] = [
    "stripes", "bands", "diagonal", "chevrons", "checks", "scales", "steps", "halves", "bricks",
];
const CLEAN_SHAPES: [&str; 14] = [
    "half_top",
    "half_bottom",
    "stripe_top",
    "stripe_bottom",
    "stripe_center",
    "stripe_middle",
    "cross",
    "saltire",
    "diagonal_left",
    "diagonal_right",
    "triangle_bottom",
    "rhombus",
    "gradient_bottom",
    "rays",
];

/// Every valid value for a constructor field.
pub fn choices(field: &str) -> Option<Vec<&'static str>> {
    match field {
        "background" => Some(BACKGROUNDS.to_vec()),
        "border" => Some(BORDERS.to_vec()),
        "emblem" => Some(cape::emblems().collect()),
        "place" => Some(PLACES.to_vec()),
        "layer0" | "layer1" | "layer2" => {
            let mut list = Vec::with_capacity(SHAPES.len() + 1);
            list.push("none");
            list.extend_from_slice(&SHAPES);
            Some(list)
        }
        "light" => Some(LIGHTS.to_vec()),
        "outline" => Some(BOOLS.to_vec()),
        "animation" => Some(ANIMATIONS.to_vec()),
        _ => None,
    }
}

/// Current string value of a constructor field on `recipe`.
pub fn part(recipe: &Recipe, field: &str) -> Option<String> {
    Some(match field {
        "background" => recipe.background.clone(),
        "border" => recipe.border.clone(),
        "emblem" => recipe.emblem.clone(),
        "place" => recipe.place.clone(),
        "layer0" => recipe
            .layers
            .first()
            .map_or_else(|| "none".to_owned(), |l| l.shape.clone()),
        "layer1" => recipe
            .layers
            .get(1)
            .map_or_else(|| "none".to_owned(), |l| l.shape.clone()),
        "layer2" => recipe
            .layers
            .get(2)
            .map_or_else(|| "none".to_owned(), |l| l.shape.clone()),
        "light" => recipe.light.to_string(),
        "outline" => recipe.outline.to_string(),
        "animation" => recipe.animation.clone(),
        _ => return None,
    })
}

/// Applies one part change to a cape recipe. Returns false when `field` or
/// `value` is unknown. Resets `animation` to `"none"` if removing an emblem or
/// border makes the previous animation impossible.
pub fn set_part(recipe: &mut Recipe, field: &str, value: &str) -> bool {
    match field {
        "background" => {
            if !BACKGROUNDS.contains(&value) {
                return false;
            }
            value.clone_into(&mut recipe.background);
        }
        "border" => {
            if !BORDERS.contains(&value) {
                return false;
            }
            value.clone_into(&mut recipe.border);
            if !animation_fits(recipe, &recipe.animation) {
                "none".clone_into(&mut recipe.animation);
            }
        }
        "emblem" => {
            if !cape::emblems().any(|e| e == value) {
                return false;
            }
            value.clone_into(&mut recipe.emblem);
            if !animation_fits(recipe, &recipe.animation) {
                "none".clone_into(&mut recipe.animation);
            }
        }
        "place" => {
            if !PLACES.contains(&value) {
                return false;
            }
            value.clone_into(&mut recipe.place);
        }
        "light" => {
            let Some(n) = LIGHTS.iter().position(|x| *x == value) else {
                return false;
            };
            recipe.light = n as u8;
        }
        "outline" => match value {
            "true" => recipe.outline = true,
            "false" => recipe.outline = false,
            _ => return false,
        },
        "animation" => {
            if !ANIMATIONS.contains(&value) {
                return false;
            }
            value.clone_into(&mut recipe.animation);
        }
        "layer0" | "layer1" | "layer2" => {
            let idx = match field {
                "layer0" => 0,
                "layer1" => 1,
                _ => 2,
            };
            if value == "none" {
                if idx < recipe.layers.len() {
                    recipe.layers.remove(idx);
                }
                return true;
            }
            if !SHAPES.contains(&value) {
                return false;
            }
            let fallback_color = layer_color_for(recipe, idx);
            if let Some(existing) = recipe.layers.get_mut(idx) {
                value.clone_into(&mut existing.shape);
            } else if idx <= recipe.layers.len() && recipe.layers.len() < MAX_LAYERS {
                recipe.layers.push(Figure {
                    shape: value.to_owned(),
                    color: fallback_color,
                });
            } else {
                return false;
            }
        }
        _ => return false,
    }
    true
}

/// Applies a colour change (`main`, `second`, `trim`, `mark`, `layer0..2`).
pub fn set_color(recipe: &mut Recipe, name: &str, value: &str) -> bool {
    if color(value).is_none() {
        return false;
    }
    match name {
        "main" => value.clone_into(&mut recipe.main),
        "second" => value.clone_into(&mut recipe.second),
        "trim" => value.clone_into(&mut recipe.trim),
        "mark" => value.clone_into(&mut recipe.mark),
        "layer0" => {
            let Some(l) = recipe.layers.first_mut() else {
                return false;
            };
            value.clone_into(&mut l.color);
        }
        "layer1" => {
            let Some(l) = recipe.layers.get_mut(1) else {
                return false;
            };
            value.clone_into(&mut l.color);
        }
        "layer2" => {
            let Some(l) = recipe.layers.get_mut(2) else {
                return false;
            };
            value.clone_into(&mut l.color);
        }
        _ => return false,
    }
    true
}

fn layer_color_for(recipe: &Recipe, idx: usize) -> String {
    let main = color(&recipe.main).unwrap_or(Rgb(27, 38, 64));
    let candidates = [&recipe.second, &recipe.trim, &recipe.mark];
    for offset in 0..candidates.len() {
        let c = candidates[(idx + offset) % candidates.len()];
        if let Some(rgb) = color(c)
            && rgb.distance(main) >= 45
        {
            return c.clone();
        }
    }
    let shifted = if main.luminance() < 0.35 {
        main.shade(0.32)
    } else {
        main.shade(-0.32)
    };
    hex(shifted)
}

fn quiet_second(main: Rgb, desired: Rgb) -> Rgb {
    // Keep distance >= 45 so patterns are visible, and contrast <= 2.2 so an
    // emblem can sit cleanly over patterned cloth.
    let mut c = desired;
    if c.distance(main) < 48 {
        c = if main.luminance() < 0.35 {
            main.shade(0.28)
        } else {
            main.shade(-0.28)
        };
    }
    if contrast(main, c) > 2.2 {
        c = main.mix(c, 0.45);
        if c.distance(main) < 48 {
            c = if main.luminance() < 0.35 {
                main.shade(0.26)
            } else {
                main.shade(-0.26)
            };
        }
    }
    c
}

fn contrasting(base: Rgb, desired: Rgb, min_ratio: f64) -> Rgb {
    if contrast(base, desired) >= min_ratio {
        return desired;
    }
    let lighter = desired.shade(0.55);
    let darker = desired.shade(-0.55);
    let best = if contrast(base, lighter) >= contrast(base, darker) {
        lighter
    } else {
        darker
    };
    if contrast(base, best) >= min_ratio {
        return best;
    }
    if base.luminance() < 0.35 {
        Rgb(244, 236, 206)
    } else {
        Rgb(28, 28, 34)
    }
}

fn fallback_cape(seed: u32) -> Recipe {
    let (main, second, trim, mark) = PALETTES[(seed as usize) % PALETTES.len()];
    let emblem = FEATURE_EMBLEMS[(seed as usize / PALETTES.len()) % FEATURE_EMBLEMS.len()];
    Recipe {
        background: "drape".to_owned(),
        layers: Vec::new(),
        border: "thin".to_owned(),
        emblem: emblem.to_owned(),
        place: "middle".to_owned(),
        main: main.to_owned(),
        second: second.to_owned(),
        trim: trim.to_owned(),
        mark: mark.to_owned(),
        outline: true,
        light: 2,
        animation: "none".to_owned(),
        seed: seed % (MAX_SEED as u32 + 1),
    }
}

fn candidate(dice: &mut Dice) -> Recipe {
    let (main_s, second_s, trim_s, mark_s) = PALETTES[dice.below(PALETTES.len())];
    let mut main = color(main_s).unwrap_or(Rgb(27, 38, 64));
    let mut second = color(second_s).unwrap_or(Rgb(42, 59, 97));
    let trim = color(trim_s).unwrap_or(Rgb(217, 176, 76));
    let mark = color(mark_s).unwrap_or(Rgb(245, 215, 122));

    // Slight tone variation so repeated palettes still feel distinct.
    let shift = match dice.below(3) {
        0 => -0.08,
        1 => 0.0,
        _ => 0.08,
    };
    if shift != 0.0 {
        main = main.shade(shift);
        second = quiet_second(main, second.shade(shift));
    }

    let archetype = dice.below(4);
    let (background, layers, border, emblem, place, outline) = match archetype {
        // 0: Classic emblem cape on calm cloth.
        0 => {
            let bg = dice.pick(&CALM_BG);
            let border = if dice.chance(65) {
                dice.pick(&BORDERS[1..])
            } else {
                "none"
            };
            let emblem = dice.pick(&FEATURE_EMBLEMS);
            let place = if dice.chance(70) {
                "middle"
            } else {
                dice.pick(&PLACES)
            };
            (bg, Vec::new(), border, emblem, place, dice.chance(60))
        }
        // 1: Banner composition (1-2 geometric layers + emblem).
        1 => {
            let bg = if dice.chance(75) { "drape" } else { "solid" };
            let count = if dice.chance(60) { 1 } else { 2 };
            let mut layers = Vec::with_capacity(count);
            for i in 0..count {
                let shape = dice.pick(&CLEAN_SHAPES);
                let col = if i == 0 {
                    hex(second)
                } else {
                    hex(contrasting(main, trim, 1.8))
                };
                layers.push(Figure {
                    shape: shape.to_owned(),
                    color: col,
                });
            }
            let border = if dice.chance(55) {
                dice.pick(&BORDERS[1..])
            } else {
                "none"
            };
            let emblem = dice.pick(&FEATURE_EMBLEMS);
            (bg, layers, border, emblem, "middle", true)
        }
        // 2: Patterned cloth + border + optional small/large emblem.
        2 => {
            let bg = dice.pick(&BOLD_BG);
            let border = if dice.chance(70) {
                dice.pick(&BORDERS[1..])
            } else {
                "none"
            };
            let emblem = if dice.chance(65) {
                dice.pick(&FEATURE_EMBLEMS)
            } else {
                "none"
            };
            (bg, Vec::new(), border, emblem, "middle", true)
        }
        // 3: Bold geometric banner without an emblem.
        _ => {
            let bg = if dice.chance(50) {
                dice.pick(&CALM_BG)
            } else {
                dice.pick(&BOLD_BG)
            };
            let count = 1 + dice.below(2);
            let mut layers = Vec::with_capacity(count);
            for i in 0..count {
                let shape = dice.pick(&SHAPES);
                let col = if i == 0 {
                    hex(contrasting(main, second, 1.5))
                } else {
                    hex(contrasting(main, mark, 2.2))
                };
                layers.push(Figure {
                    shape: shape.to_owned(),
                    color: col,
                });
            }
            let border = dice.pick(&BORDERS);
            (bg, layers, border, "none", "middle", false)
        }
    };

    let trim_final = contrasting(main, trim, 1.7);
    let mark_final = contrasting(main, mark, 2.5);
    Recipe {
        background: background.to_owned(),
        layers,
        border: border.to_owned(),
        emblem: emblem.to_owned(),
        place: place.to_owned(),
        main: hex(main),
        second: hex(quiet_second(main, second)),
        trim: hex(trim_final),
        mark: hex(mark_final),
        outline,
        light: (1 + dice.below(3)) as u8,
        animation: "none".to_owned(),
        seed: (dice.roll() % (MAX_SEED + 1)) as u32,
    }
}

/// A valid random cape from `seed`.
pub fn random(seed: u64) -> Recipe {
    let mut dice = Dice::new(seed ^ 0xC49E_51A7);
    for _ in 0..TRIES {
        let r = candidate(&mut dice);
        if r.check().is_ok() {
            return r;
        }
    }
    fallback_cape((seed % (MAX_SEED + 1)) as u32)
}

/// Four capes like `base`: `base` first, then three distinct valid variations.
pub fn similar(base: &Recipe, seed: u64) -> Vec<Recipe> {
    let mut dice = Dice::new(seed ^ 0x51A1_C49E);
    let mut out = vec![base.clone()];
    let mut seen: Vec<String> = base
        .check()
        .ok()
        .map(|c| vec![c.look()])
        .unwrap_or_default();

    let all_emblems: Vec<&'static str> = cape::emblems().collect();

    for _ in 0..TRIES * 2 {
        if out.len() >= 4 {
            break;
        }
        let mut next = base.clone();
        next.seed = (dice.roll() % (MAX_SEED + 1)) as u32;
        let tweaks = 1 + dice.below(2);
        for _ in 0..tweaks {
            match dice.below(6) {
                0 => {
                    let bg = if next.emblem != "none" && dice.chance(70) {
                        dice.pick(&CALM_BG)
                    } else {
                        dice.pick(&BACKGROUNDS)
                    };
                    bg.clone_into(&mut next.background);
                }
                1 => {
                    dice.pick(&BORDERS).clone_into(&mut next.border);
                    if !animation_fits(&next, &next.animation) {
                        "none".clone_into(&mut next.animation);
                    }
                }
                2 => {
                    let next_emblem = if dice.chance(75) {
                        dice.pick(&FEATURE_EMBLEMS)
                    } else {
                        all_emblems[dice.below(all_emblems.len())]
                    };
                    next_emblem.clone_into(&mut next.emblem);
                    if !animation_fits(&next, &next.animation) {
                        "none".clone_into(&mut next.animation);
                    }
                }
                3 => {
                    if next.layers.is_empty() || (next.layers.len() < 2 && dice.chance(50)) {
                        let shape = dice.pick(&CLEAN_SHAPES);
                        let col = layer_color_for(&next, next.layers.len());
                        next.layers.push(Figure {
                            shape: shape.to_owned(),
                            color: col,
                        });
                    } else if dice.chance(40) {
                        next.layers.pop();
                    } else {
                        let idx = dice.below(next.layers.len());
                        dice.pick(&CLEAN_SHAPES)
                            .clone_into(&mut next.layers[idx].shape);
                    }
                }
                4 => {
                    let (m, s, t, mk) = PALETTES[dice.below(PALETTES.len())];
                    if dice.chance(50) {
                        // Keep main hue, swap trim/mark accents.
                        let main = color(&next.main).unwrap_or(Rgb(27, 38, 64));
                        let trim = contrasting(main, color(t).unwrap_or(Rgb(217, 176, 76)), 1.6);
                        let mark = contrasting(main, color(mk).unwrap_or(Rgb(245, 215, 122)), 2.4);
                        next.trim = hex(trim);
                        next.mark = hex(mark);
                    } else {
                        m.clone_into(&mut next.main);
                        s.clone_into(&mut next.second);
                        t.clone_into(&mut next.trim);
                        mk.clone_into(&mut next.mark);
                        for (i, l) in next.layers.iter_mut().enumerate() {
                            l.color = if i == 0 { s.to_owned() } else { t.to_owned() };
                        }
                    }
                }
                _ => {
                    next.outline = !next.outline;
                    next.light = (1 + dice.below(3)) as u8;
                }
            }
        }
        if let Ok(checked) = next.check() {
            let look = checked.look();
            if !seen.contains(&look) {
                seen.push(look);
                out.push(next);
            }
        }
    }

    while out.len() < 4 {
        let extra = random(seed.wrapping_add((out.len() as u64).wrapping_mul(0x9E37_79B9)));
        out.push(extra);
    }
    out
}

/// Picks thematic emblems for a skin recipe based on its clothes and features.
fn skin_emblems(s: &skin::Recipe) -> &'static [&'static str] {
    if s.top == "armor" || matches!(s.headwear.as_str(), "helmet" | "crown") {
        &["shield_big", "sword_big", "crown_big", "shield", "sword"]
    } else if s.top == "robe" || s.headwear == "wizard" {
        &["moon_big", "star_big", "eye_big", "gem_big", "moon"]
    } else if matches!(s.ears.as_str(), "fox" | "cat") || matches!(s.tail.as_str(), "fox" | "cat") {
        &["paw_big", "cat_big", "leaf_big", "pine_big", "paw"]
    } else if s.body == "robot" || s.top == "spacesuit" {
        &["gear", "lightning_big", "star_big", "gem_big", "sun_big"]
    } else if matches!(s.wings.as_str(), "angel" | "fairy") {
        &["feather", "sun_big", "star_big", "heart_big", "flower"]
    } else if s.wings == "bat" || matches!(s.tail.as_str(), "devil" | "dragon") {
        &["bat_big", "flame_big", "skull_big", "moon_big", "eye_big"]
    } else if s.headwear == "pirate_hat" {
        &["anchor_big", "skull_big", "sword_big", "wave", "compass"]
    } else if s.headwear == "chef_hat" {
        &["crown", "flame", "star", "heart"]
    } else if s.body == "zombie" {
        &["skull_big", "ghost_big", "pumpkin_big", "mushroom_big"]
    } else {
        &[
            "star_big",
            "shield_big",
            "crown_big",
            "gem_big",
            "mountain_big",
            "pine_big",
            "flame_big",
            "leaf_big",
            "sun_big",
            "moon_big",
            "snowflake_big",
            "heart_big",
        ]
    }
}

/// Builds a matching cape for a skin recipe, inheriting its palette and motif.
pub fn for_skin(skin_recipe: &skin::Recipe, seed: u64) -> Recipe {
    let mut dice = Dice::new(seed ^ u64::from(skin_recipe.seed).wrapping_mul(0x517C_C1B7));
    let top = color(&skin_recipe.colors.top).unwrap_or(Rgb(30, 48, 80));
    let top2 = color(&skin_recipe.colors.top2).unwrap_or(top.shade(0.25));
    let accent = color(&skin_recipe.colors.accent).unwrap_or(Rgb(226, 185, 76));
    let bottom = color(&skin_recipe.colors.bottom).unwrap_or(top.shade(-0.2));

    // Anchor the cape's cloth in the skin's main outfit colour (slightly deeper
    // when very bright so the cape frames the character nicely).
    let base_main = if dice.chance(70) { top } else { bottom };
    let main = if base_main.luminance() > 0.65 {
        base_main.shade(-0.25)
    } else {
        base_main
    };
    let second = quiet_second(main, top2);
    let trim = contrasting(main, accent, 1.7);
    let mark = contrasting(main, accent, 2.5);

    let raw_emblems = skin_emblems(skin_recipe);
    let valid_emblems: Vec<&str> = raw_emblems
        .iter()
        .copied()
        .filter(|e| cape::emblems().any(|k| k == *e))
        .collect();

    for _ in 0..TRIES {
        let emblem = if valid_emblems.is_empty() || dice.chance(12) {
            "none"
        } else {
            valid_emblems[dice.below(valid_emblems.len())]
        };
        let background = if emblem != "none" {
            dice.pick(&CALM_BG)
        } else {
            dice.pick(&BACKGROUNDS)
        };
        let border = if dice.chance(75) {
            dice.pick(&BORDERS[1..])
        } else {
            "none"
        };
        let mut layers = Vec::new();
        if dice.chance(45) {
            let shape = dice.pick(&CLEAN_SHAPES);
            layers.push(Figure {
                shape: shape.to_owned(),
                color: hex(second),
            });
        }
        let recipe = Recipe {
            background: background.to_owned(),
            layers,
            border: border.to_owned(),
            emblem: emblem.to_owned(),
            place: "middle".to_owned(),
            main: hex(main),
            second: hex(second),
            trim: hex(trim),
            mark: hex(mark),
            outline: dice.chance(65),
            light: if skin_recipe.style == "flat" { 1 } else { 2 },
            animation: "none".to_owned(),
            seed: (dice.roll() % (MAX_SEED + 1)) as u32,
        };
        if recipe.check().is_ok() {
            return recipe;
        }
    }

    let safe = Recipe {
        background: "drape".to_owned(),
        layers: Vec::new(),
        border: "thin".to_owned(),
        emblem: valid_emblems
            .first()
            .copied()
            .unwrap_or("star_big")
            .to_owned(),
        place: "middle".to_owned(),
        main: hex(main),
        second: hex(second),
        trim: hex(trim),
        mark: hex(mark),
        outline: true,
        light: 2,
        animation: "none".to_owned(),
        seed: (seed % (MAX_SEED + 1)) as u32,
    };
    if safe.check().is_ok() {
        safe
    } else {
        fallback_cape((seed % (MAX_SEED + 1)) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::make;

    #[test]
    fn random_capes_always_pass_check_and_vary() {
        let mut looks = std::collections::HashSet::new();
        for seed in 1..=200 {
            let r = random(seed);
            let checked = r.check().unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
            looks.insert(checked.look());
        }
        assert!(
            looks.len() > 80,
            "expected diverse capes, got {}",
            looks.len()
        );
    }

    #[test]
    fn similar_capes_keep_base_first_and_pass_check() {
        let base = random(42);
        let list = similar(&base, 99);
        assert_eq!(list.len(), 4);
        assert_eq!(list[0], base);
        let mut looks = std::collections::HashSet::new();
        for r in &list {
            let checked = r.check().expect("similar cape must pass check");
            looks.insert(checked.look());
        }
        assert!(looks.len() >= 3);
    }

    #[test]
    fn matching_cape_for_random_skins_always_passes_check() {
        for seed in 1..=100 {
            let s = make::random(seed);
            let c = for_skin(&s, seed.wrapping_mul(31));
            assert!(
                c.check().is_ok(),
                "for_skin failed check on skin seed {seed}: {:?}",
                c.check().err()
            );
        }
    }

    #[test]
    fn set_part_and_color_validate_inputs_and_keep_animation_consistent() {
        let mut r = random(7);
        r.emblem = "star_big".to_owned();
        r.animation = "pulse".to_owned();
        assert!(set_part(&mut r, "emblem", "none"));
        assert_eq!(r.animation, "none");

        assert!(set_part(&mut r, "layer0", "stripe_bottom"));
        assert_eq!(r.layers.len(), 1);
        assert!(set_color(&mut r, "layer0", "#d9b04c"));
        assert_eq!(r.layers[0].color, "#d9b04c");
        assert!(set_part(&mut r, "layer0", "none"));
        assert!(r.layers.is_empty());

        assert!(!set_part(&mut r, "emblem", "not_an_emblem"));
        assert!(!set_part(&mut r, "unknown", "solid"));
        assert!(!set_color(&mut r, "main", "red"));
        assert!(choices("emblem").is_some_and(|list| list.len() == 59));
    }
}
