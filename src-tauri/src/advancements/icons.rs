//! Icons of items drawn from their models. Many mods name no flat
//! texture after an item: a machine is a block model, and a tool's texture
//! lies in a folder of its own. The game finds both through the item's model,
//! so the launcher follows it as well. Model files are the mod's text: ids in
//! them are checked like any other, and chains and sizes are bounded.

use std::collections::HashMap;

use serde_json::Value;

use super::sources::{self, resource_id};

/// Models followed up a chain of parents, at most.
const MAX_PARENTS: usize = 8;
/// `#name` texture references followed, at most.
const MAX_REFERENCES: usize = 8;
/// The largest face of a mod's own shape drawn as a cube.
const SHAPED_FACE: u32 = 16;
/// A drawn block's side in pixels.
pub const BLOCK_SIDE: u32 = 32;

/// What an item is drawn from: texture ids (`namespace:path`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Flat(String),
    Block {
        top: String,
        left: String,
        right: String,
        /// Its model has a shape of its own rather than the game's cube.
        shaped: bool,
    },
    /// A model the launcher cannot draw: made by code, or a shape with a
    /// sheet of parts for a texture. A texture named after the item is then
    /// such a sheet too, so none is drawn.
    Unknown,
}

/// Reads a file in a namespace's sources: `(namespace, name, most bytes)`.
pub type Read<'a> = dyn FnMut(&str, &str, u64) -> Option<Vec<u8>> + 'a;

fn json(read: &mut Read<'_>, id: &str, folder: &str) -> Option<Value> {
    let (namespace, path) = id.split_once(':')?;
    let name = format!("assets/{namespace}/{folder}/{path}.json");
    let bytes = read(namespace, &name, sources::MAX_DEFINITION)?;
    serde_json::from_slice(&bytes).ok()
}

/// Unwraps a 1.21.4+ `items/` model definition to a single resting/GUI model id.
fn item_model_from(model: &Value, depth: usize) -> Option<String> {
    if depth >= MAX_PARENTS {
        return None;
    }
    let kind = model.get("type").and_then(Value::as_str)?;
    let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
    match kind {
        "model" => model
            .get("model")
            .and_then(Value::as_str)
            .and_then(resource_id),
        "special" => model
            .get("base")
            .and_then(Value::as_str)
            .and_then(resource_id),
        "condition" => model
            .get("on_false")
            .and_then(|v| item_model_from(v, depth + 1))
            .or_else(|| {
                model
                    .get("on_true")
                    .and_then(|v| item_model_from(v, depth + 1))
            }),
        "select" => {
            let prop = model
                .get("property")
                .and_then(Value::as_str)
                .map(|p| p.strip_prefix("minecraft:").unwrap_or(p));
            let cases = model.get("cases").and_then(Value::as_array);
            if prop == Some("display_context")
                && let Some(cases) = cases
                && let Some(gui) = cases.iter().take(32).find_map(|c| {
                    let when = c.get("when")?;
                    let is_gui = when.as_str() == Some("gui")
                        || when
                            .as_array()
                            .is_some_and(|a| a.iter().any(|w| w.as_str() == Some("gui")));
                    is_gui
                        .then(|| c.get("model"))
                        .flatten()
                        .and_then(|v| item_model_from(v, depth + 1))
                })
            {
                return Some(gui);
            }
            model
                .get("fallback")
                .and_then(|v| item_model_from(v, depth + 1))
                .or_else(|| {
                    cases?
                        .iter()
                        .take(32)
                        .find_map(|c| c.get("model").and_then(|v| item_model_from(v, depth + 1)))
                })
        }
        "range_dispatch" => model
            .get("fallback")
            .and_then(|v| item_model_from(v, depth + 1))
            .or_else(|| {
                model
                    .get("entries")
                    .and_then(Value::as_array)?
                    .iter()
                    .take(64)
                    .find_map(|e| e.get("model").and_then(|v| item_model_from(v, depth + 1)))
            }),
        "composite" => model
            .get("models")
            .and_then(Value::as_array)?
            .iter()
            .take(16)
            .find_map(|m| item_model_from(m, depth + 1)),
        _ => None,
    }
}

/// The model an item is drawn with: its `items/` file since 1.21.4, its
/// `models/item/` file before.
fn item_model(item: &str, read: &mut Read<'_>) -> Option<String> {
    let (namespace, path) = item.split_once(':')?;
    let named = json(read, item, "items").and_then(|v| item_model_from(v.get("model")?, 0));
    named.or_else(|| resource_id(&format!("{namespace}:item/{path}")))
}

/// What `item` looks like, from its model and the models it builds on;
/// none when it has no model file.
pub fn look(item: &str, read: &mut Read<'_>) -> Option<Look> {
    let mut textures: HashMap<String, String> = HashMap::new();
    let mut block = false;
    // A mod's own shape (a pipe, a press) is drawn as a cube only from plain
    // 16 px faces: larger ones are usually sheets of parts.
    let mut shaped = false;
    let mut model = item_model(item, read)?;
    let mut first = true;
    for _ in 0..MAX_PARENTS {
        let Some(value) = json(read, &model, "models") else {
            if first {
                return None;
            }
            break;
        };
        first = false;
        shaped |= !model.starts_with("minecraft:")
            && (value.get("elements").is_some() || value.get("loader").is_some());
        if let Some(own) = value.get("textures").and_then(Value::as_object) {
            for (key, texture) in own.iter().take(64) {
                if let Some(texture) = texture.as_str().filter(|t| t.len() <= 256) {
                    textures
                        .entry(key.clone())
                        .or_insert_with(|| texture.to_owned());
                }
            }
        }
        let Some(parent) = value
            .get("parent")
            .and_then(Value::as_str)
            .and_then(resource_id)
        else {
            break;
        };
        let path = parent.split_once(':').map_or("", |(_, p)| p);
        // Drawn by code: nothing to read.
        if path.starts_with("builtin/") {
            break;
        }
        if path.starts_with("block/") {
            block = true;
        }
        model = parent;
    }
    let find = |keys: &[&str]| keys.iter().find_map(|k| texture(&textures, k));
    if let Some(flat) = find(&["layer0"]) {
        return Some(Look::Flat(flat));
    }
    if !block {
        return Some(Look::Unknown);
    }
    let any = ["all", "texture", "particle"];
    let face = |first: &[&str]| find(&[first, &any[..]].concat());
    let faces = (
        face(&["top", "up", "end"]),
        face(&["front", "north", "side"]),
        face(&["side", "east", "west"]),
    );
    Some(match faces {
        (Some(top), Some(left), Some(right)) => Look::Block {
            top,
            left,
            right,
            shaped,
        },
        _ => Look::Unknown,
    })
}

/// A texture key's id, through `#other` references.
fn texture(textures: &HashMap<String, String>, key: &str) -> Option<String> {
    let mut at = textures.get(key)?;
    for _ in 0..MAX_REFERENCES {
        match at.strip_prefix('#') {
            Some(other) => at = textures.get(other)?,
            None => return resource_id(at),
        }
    }
    None
}

/// The first square of a texture by id.
fn pixels(id: &str, read: &mut Read<'_>) -> Option<(u32, Vec<u8>)> {
    let (namespace, path) = id.split_once(':')?;
    let name = format!("assets/{namespace}/textures/{path}.png");
    let bytes = read(namespace, &name, sources::MAX_TEXTURE)?;
    let animated = read(
        namespace,
        &format!("{name}.mcmeta"),
        sources::MAX_DEFINITION,
    )
    .is_some();
    sources::square(&bytes, animated)
}

/// An item's icon, as a `data:image/png` URL: what its model draws, as the
/// game does. A texture named after the item stands in where there is no
/// model (some mods, old games), and, if it is a plain 16 px one, for a
/// shape of a mod's own (Farmer's Delight's cooking pot).
pub fn draw(item: &str, read: &mut Read<'_>) -> Option<String> {
    match look(item, read) {
        None => named(item, read, None),
        Some(Look::Unknown) => named(item, read, Some(SHAPED_FACE)),
        Some(Look::Flat(id)) => {
            let (side, rgba) = pixels(&id, read)?;
            sources::png_url(side, &rgba)
        }
        Some(Look::Block {
            top,
            left,
            right,
            shaped,
        }) => {
            if shaped && let Some(own) = named(item, read, Some(SHAPED_FACE)) {
                return Some(own);
            }
            let top = pixels(&top, read)?;
            let left = pixels(&left, read)?;
            let right = pixels(&right, read)?;
            if shaped
                && [&top, &left, &right]
                    .iter()
                    .any(|(side, _)| *side > SHAPED_FACE)
            {
                return None;
            }
            sources::png_url(BLOCK_SIDE, &cube(&top, &left, &right))
        }
    }
}

/// A plain block's side and top faces, as `data:image/png` URLs, for a small
/// cube of it (a trophy); none for anything else.
pub fn faces(item: &str, read: &mut Read<'_>) -> Option<[String; 2]> {
    let Some(Look::Block {
        top,
        left,
        shaped: false,
        ..
    }) = look(item, read)
    else {
        return None;
    };
    let (side, rgba) = pixels(&left, read)?;
    let (top_side, top_rgba) = pixels(&top, read)?;
    Some([
        sources::png_url(side, &rgba)?,
        sources::png_url(top_side, &top_rgba)?,
    ])
}

/// A texture named after the item, at most `most` px a side.
fn named(item: &str, read: &mut Read<'_>, most: Option<u32>) -> Option<String> {
    let namespace = item.split(':').next()?;
    sources::texture_names(item).iter().find_map(|name| {
        let bytes = read(namespace, name, sources::MAX_TEXTURE)?;
        let animated = read(
            namespace,
            &format!("{name}.mcmeta"),
            sources::MAX_DEFINITION,
        )
        .is_some();
        let (side, rgba) = sources::square(&bytes, animated)?;
        if most.is_some_and(|most| side > most) {
            return None;
        }
        sources::png_url(side, &rgba)
    })
}

/// The pixel of a square texture at `u`, `v` in 0..1.
fn sample((side, rgba): &(u32, Vec<u8>), u: f32, v: f32) -> [u8; 4] {
    let side = *side as usize;
    let at = |t: f32| ((t.clamp(0.0, 0.999) * side as f32) as usize).min(side - 1);
    let i = (at(v) * side + at(u)) * 4;
    rgba.get(i..i + 4)
        .map_or([0; 4], |p| [p[0], p[1], p[2], p[3]])
}

/// A block seen from above at an angle, as the game shows one in a slot:
/// the top lit, the left face a little darker, the right darker still.
pub fn cube(top: &(u32, Vec<u8>), left: &(u32, Vec<u8>), right: &(u32, Vec<u8>)) -> Vec<u8> {
    let side = BLOCK_SIDE as f32;
    let half = side / 2.0;
    let quarter = side / 4.0;
    let mut out = vec![0u8; (BLOCK_SIDE * BLOCK_SIDE * 4) as usize];
    for y in 0..BLOCK_SIDE {
        for x in 0..BLOCK_SIDE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let inside = |t: f32| (0.0..1.0).contains(&t);
            // Top: from (half, 0) along (half, quarter) and (-half, quarter).
            let a = (px - half) / half;
            let b = py / quarter;
            let (tu, tv) = ((b + a) / 2.0, (b - a) / 2.0);
            let face = if inside(tu) && inside(tv) {
                Some((sample(top, tu, tv), 1.0))
            } else if px < half {
                // Left: from (0, quarter) along (half, quarter) and (0, half).
                let u = px / half;
                let v = (py - quarter - quarter * u) / half;
                (inside(u) && inside(v)).then(|| (sample(left, u, v), 0.8))
            } else {
                // Right: from (half, half) along (half, -quarter) and (0, half).
                let u = (px - half) / half;
                let v = (py - half + quarter * u) / half;
                (inside(u) && inside(v)).then(|| (sample(right, u, v), 0.6))
            };
            if let Some((p, light)) = face {
                let i = ((y * BLOCK_SIDE + x) * 4) as usize;
                for c in 0..3 {
                    out[i + c] = (f32::from(p[c]) * light) as u8;
                }
                out[i + 3] = p[3];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn files(pairs: &[(&str, Value)]) -> HashMap<String, Vec<u8>> {
        pairs
            .iter()
            .map(|(n, v)| ((*n).to_owned(), serde_json::to_vec(v).unwrap()))
            .collect()
    }

    fn looks(files: &HashMap<String, Vec<u8>>, item: &str) -> Option<Look> {
        let mut read = |_: &str, name: &str, _: u64| files.get(name).cloned();
        look(item, &mut read)
    }

    #[test]
    fn items_are_drawn_from_their_models() {
        let f = files(&[
            // A tool whose texture lies in a folder of its own.
            (
                "assets/m/models/item/hammer.json",
                json!({"parent": "minecraft:item/handheld", "textures": {"layer0": "m:item/tools/hammer"}}),
            ),
            // A machine: a block model with faces.
            (
                "assets/m/models/item/press.json",
                json!({"parent": "m:block/press"}),
            ),
            (
                "assets/m/models/block/press.json",
                json!({"parent": "minecraft:block/orientable", "textures": {"front": "m:block/press_front", "side": "#base", "base": "m:block/casing", "top": "m:block/casing_top"}}),
            ),
            (
                "assets/minecraft/models/block/orientable.json",
                json!({"parent": "block/cube"}),
            ),
            // 1.21.4: the item names its model.
            (
                "assets/m/items/ore.json",
                json!({"model": {"type": "minecraft:model", "model": "m:block/ore"}}),
            ),
            (
                "assets/m/models/block/ore.json",
                json!({"parent": "minecraft:block/cube_all", "textures": {"all": "m:block/ore"}}),
            ),
            // A shape of its own.
            (
                "assets/m/models/item/pipe.json",
                json!({"parent": "m:block/pipe"}),
            ),
            (
                "assets/m/models/block/pipe.json",
                json!({"parent": "block/block", "elements": [], "textures": {"particle": "m:block/pipe_sheet"}}),
            ),
            // Drawn by code.
            (
                "assets/m/models/item/tank.json",
                json!({"parent": "builtin/entity"}),
            ),
            // A loop and junk.
            (
                "assets/m/models/item/loop.json",
                json!({"parent": "m:item/loop"}),
            ),
            (
                "assets/m/models/item/bad.json",
                json!({"textures": {"layer0": "../../x"}}),
            ),
        ]);
        assert_eq!(
            looks(&f, "m:hammer"),
            Some(Look::Flat("m:item/tools/hammer".into()))
        );
        assert_eq!(
            looks(&f, "m:press"),
            Some(Look::Block {
                top: "m:block/casing_top".into(),
                left: "m:block/press_front".into(),
                right: "m:block/casing".into(),
                shaped: false,
            })
        );
        assert_eq!(
            looks(&f, "m:ore"),
            Some(Look::Block {
                top: "m:block/ore".into(),
                left: "m:block/ore".into(),
                right: "m:block/ore".into(),
                shaped: false,
            })
        );
        assert_eq!(looks(&f, "m:tank"), Some(Look::Unknown));
        assert!(matches!(
            looks(&f, "m:pipe"),
            Some(Look::Block { shaped: true, .. })
        ));
        assert_eq!(looks(&f, "m:loop"), Some(Look::Unknown));
        assert_eq!(looks(&f, "m:bad"), Some(Look::Unknown));
        assert_eq!(looks(&f, "m:missing"), None);
    }

    #[test]
    fn a_plain_block_gives_its_faces_and_nothing_else_does() {
        use base64::Engine as _;
        let png = |c: u8| {
            let url = sources::png_url(16, &[c, c, c, 255].repeat(256)).unwrap();
            let data = url.strip_prefix("data:image/png;base64,").unwrap();
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .unwrap()
        };
        let mut f = files(&[
            (
                "assets/m/models/item/log.json",
                json!({"parent": "m:block/log"}),
            ),
            (
                "assets/m/models/block/log.json",
                json!({"parent": "minecraft:block/cube_column", "textures": {"end": "m:block/log_top", "side": "m:block/log"}}),
            ),
            (
                "assets/m/models/item/stick.json",
                json!({"parent": "item/generated", "textures": {"layer0": "m:item/stick"}}),
            ),
        ]);
        f.insert("assets/m/textures/block/log.png".into(), png(90));
        f.insert("assets/m/textures/block/log_top.png".into(), png(200));
        f.insert("assets/m/textures/item/stick.png".into(), png(30));
        let mut read = |_: &str, name: &str, _: u64| f.get(name).cloned();
        let [side, top] = faces("m:log", &mut read).unwrap();
        assert_eq!(
            side,
            sources::png_url(16, &[90, 90, 90, 255].repeat(256)).unwrap()
        );
        assert_eq!(
            top,
            sources::png_url(16, &[200, 200, 200, 255].repeat(256)).unwrap()
        );
        assert_eq!(faces("m:stick", &mut read), None);
        assert_eq!(faces("m:missing", &mut read), None);
    }

    #[test]
    fn a_cube_has_three_shaded_faces_and_clear_corners() {
        let face = |c: u8| (2, [c, c, c, 255].repeat(4));
        let px = cube(&face(200), &face(200), &face(200));
        let at = |x: u32, y: u32| {
            let i = ((y * BLOCK_SIDE + x) * 4) as usize;
            [px[i], px[i + 3]]
        };
        assert_eq!(at(16, 4), [200, 255]);
        assert_eq!(at(4, 20), [160, 255]);
        assert_eq!(at(28, 20), [120, 255]);
        assert_eq!(at(0, 0)[1], 0);
        assert_eq!(at(31, 31)[1], 0);
    }

    #[test]
    fn dispatched_item_models_resolve_resting_and_gui_icons() {
        let f = files(&[
            // Clock: range_dispatch without fallback, picks first entry.
            (
                "assets/minecraft/items/clock.json",
                json!({
                    "model": {
                        "type": "minecraft:range_dispatch",
                        "property": "minecraft:time",
                        "entries": [
                            {"threshold": 0.0, "model": {"type": "minecraft:model", "model": "minecraft:item/clock_00"}},
                            {"threshold": 1.0, "model": {"type": "minecraft:model", "model": "minecraft:item/clock_01"}}
                        ]
                    }
                }),
            ),
            (
                "assets/minecraft/models/item/clock_00.json",
                json!({"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:item/clock_00"}}),
            ),
            // Compass: select -> fallback -> range_dispatch -> compass_16.
            (
                "assets/minecraft/items/compass.json",
                json!({
                    "model": {
                        "type": "minecraft:select",
                        "property": "minecraft:component",
                        "cases": [
                            {"when": "lodestone", "model": {"type": "minecraft:model", "model": "minecraft:item/compass_00"}}
                        ],
                        "fallback": {
                            "type": "minecraft:range_dispatch",
                            "property": "minecraft:compass",
                            "entries": [
                                {"threshold": 0.0, "model": {"type": "minecraft:model", "model": "minecraft:item/compass_16"}}
                            ]
                        }
                    }
                }),
            ),
            (
                "assets/minecraft/models/item/compass_16.json",
                json!({"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:item/compass_16"}}),
            ),
            // Spyglass: select on display_context prefers the 2D gui case over in-hand fallback.
            (
                "assets/minecraft/items/spyglass.json",
                json!({
                    "model": {
                        "type": "minecraft:select",
                        "property": "minecraft:display_context",
                        "cases": [
                            {"when": ["gui", "ground", "fixed"], "model": {"type": "minecraft:model", "model": "minecraft:item/spyglass"}}
                        ],
                        "fallback": {"type": "minecraft:model", "model": "minecraft:item/spyglass_in_hand"}
                    }
                }),
            ),
            (
                "assets/minecraft/models/item/spyglass.json",
                json!({"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:item/spyglass"}}),
            ),
            // Elytra: condition prefers resting on_false model.
            (
                "assets/minecraft/items/elytra.json",
                json!({
                    "model": {
                        "type": "minecraft:condition",
                        "property": "minecraft:broken",
                        "on_true": {"type": "minecraft:model", "model": "minecraft:item/broken_elytra"},
                        "on_false": {"type": "minecraft:model", "model": "minecraft:item/elytra"}
                    }
                }),
            ),
            (
                "assets/minecraft/models/item/elytra.json",
                json!({"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:item/elytra"}}),
            ),
            // Composite: takes the first resolvable child model.
            (
                "assets/m/items/layered.json",
                json!({
                    "model": {
                        "type": "minecraft:composite",
                        "models": [
                            {"type": "minecraft:model", "model": "m:item/layered_base"}
                        ]
                    }
                }),
            ),
            (
                "assets/m/models/item/layered_base.json",
                json!({"parent": "minecraft:item/generated", "textures": {"layer0": "m:item/layered_base"}}),
            ),
        ]);
        assert_eq!(
            looks(&f, "minecraft:clock"),
            Some(Look::Flat("minecraft:item/clock_00".into()))
        );
        assert_eq!(
            looks(&f, "minecraft:compass"),
            Some(Look::Flat("minecraft:item/compass_16".into()))
        );
        assert_eq!(
            looks(&f, "minecraft:spyglass"),
            Some(Look::Flat("minecraft:item/spyglass".into()))
        );
        assert_eq!(
            looks(&f, "minecraft:elytra"),
            Some(Look::Flat("minecraft:item/elytra".into()))
        );
        assert_eq!(
            looks(&f, "m:layered"),
            Some(Look::Flat("m:item/layered_base".into()))
        );
        assert!(
            sources::texture_names("minecraft:clock")
                .iter()
                .any(|n| n == "assets/minecraft/textures/item/clock_00.png")
        );
        assert!(
            sources::texture_names("minecraft:compass")
                .iter()
                .any(|n| n == "assets/minecraft/textures/item/compass_16.png")
        );
    }
}
