//! Icons of items drawn from their models. Many mods name no flat
//! texture after an item: a machine is a block model, and a tool's texture
//! lies in a folder of its own. The game finds both through the item's model,
//! so the launcher follows it as well. Model files are the mod's text: ids in
//! them are checked like any other, and chains and sizes are bounded.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::sources::{self, resource_id};

/// Models followed up a chain of parents, at most.
const MAX_PARENTS: usize = 8;
/// `#name` texture references followed, at most.
const MAX_REFERENCES: usize = 8;
/// The largest face of a mod's own shape drawn as a cube.
const SHAPED_FACE: u32 = 16;
/// The boxes of a shape and the layers of a flat item, at most.
const MAX_ELEMENTS: usize = 64;
const MAX_LAYERS: usize = 8;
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

/// Unwraps a 1.21.4+ `items/` model definition to a single resting/GUI model id,
/// with the colours it lays over the model's tinted faces.
fn item_model_from(model: &Value, depth: usize) -> Option<(String, Vec<Value>)> {
    if depth >= MAX_PARENTS {
        return None;
    }
    let kind = model.get("type").and_then(Value::as_str)?;
    let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
    match kind {
        "model" => model
            .get("model")
            .and_then(Value::as_str)
            .and_then(resource_id)
            .map(|id| {
                let tints = model.get("tints").and_then(Value::as_array);
                (id, tints.cloned().unwrap_or_default())
            }),
        "special" => model
            .get("base")
            .and_then(Value::as_str)
            .and_then(resource_id)
            .map(|id| (id, Vec::new())),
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
/// `models/item/` file before, whose colours the game's code held.
fn item_model(item: &str, read: &mut Read<'_>) -> Option<(String, Vec<Value>)> {
    let (namespace, path) = item.split_once(':')?;
    let named = json(read, item, "items").and_then(|v| item_model_from(v.get("model")?, 0));
    named.or_else(|| {
        let tint = match path {
            _ if namespace != "minecraft" => None,
            "grass_block" | "grass" | "short_grass" | "tall_grass" | "fern" | "large_fern"
            | "vine" => Some(json!({"type": "grass"})),
            _ if path.starts_with("leather_") => Some(json!({"default": 0x00A0_6540})),
            "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow" => {
                Some(json!({"default": 0x0038_5DC6}))
            }
            _ => None,
        };
        let id = resource_id(&format!("{namespace}:item/{path}"))?;
        Some((id, tint.into_iter().collect()))
    })
}

/// An item's model with what it takes from the models it builds on.
struct Model {
    textures: HashMap<String, String>,
    /// The boxes of its shape; none for a flat item or a model without one.
    elements: Vec<Value>,
    tints: Vec<Value>,
    /// Builds on a block's model.
    block: bool,
    /// A mod's own shape (a pipe, a press): drawn as a cube only from plain
    /// 16 px faces, since larger ones are usually sheets of parts.
    shaped: bool,
}

fn model_of(item: &str, read: &mut Read<'_>) -> Option<Model> {
    let (mut model, tints) = item_model(item, read)?;
    let mut out = Model {
        textures: HashMap::new(),
        elements: Vec::new(),
        tints,
        block: false,
        shaped: false,
    };
    let mut first = true;
    for _ in 0..MAX_PARENTS {
        let Some(value) = json(read, &model, "models") else {
            if first {
                return None;
            }
            break;
        };
        first = false;
        out.shaped |= !model.starts_with("minecraft:")
            && (value.get("elements").is_some() || value.get("loader").is_some());
        if let Some(own) = value.get("textures").and_then(Value::as_object) {
            for (key, texture) in own.iter().take(64) {
                // 26.x: an object naming the picture beside how it is drawn.
                let texture = texture.get("sprite").unwrap_or(texture);
                if let Some(texture) = texture.as_str().filter(|t| t.len() <= 256) {
                    out.textures
                        .entry(key.clone())
                        .or_insert_with(|| texture.to_owned());
                }
            }
        }
        if out.elements.is_empty()
            && let Some(own) = value.get("elements").and_then(Value::as_array)
            && own.len() <= MAX_ELEMENTS
        {
            out.elements.clone_from(own);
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
            out.block = true;
        }
        model = parent;
    }
    Some(out)
}

/// What `item` looks like, from its model and the models it builds on;
/// none when it has no model file.
#[cfg(test)]
pub fn look(item: &str, read: &mut Read<'_>) -> Option<Look> {
    model_of(item, read).map(|m| look_of(&m))
}

fn look_of(model: &Model) -> Look {
    let find = |keys: &[&str]| keys.iter().find_map(|k| texture(&model.textures, k));
    if let Some(flat) = find(&["layer0"]) {
        return Look::Flat(flat);
    }
    if !model.block {
        return Look::Unknown;
    }
    let any = ["all", "texture", "particle"];
    let face = |first: &[&str]| find(&[first, &any[..]].concat());
    let faces = (
        face(&["top", "up", "end"]),
        face(&["front", "north", "side"]),
        face(&["side", "east", "west"]),
    );
    match faces {
        (Some(top), Some(left), Some(right)) => Look::Block {
            top,
            left,
            right,
            shaped: model.shaped,
        },
        _ => Look::Unknown,
    }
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
    let Some(model) = model_of(item, read) else {
        return named(item, read, None);
    };
    match look_of(&model) {
        Look::Unknown => named(item, read, Some(SHAPED_FACE)),
        Look::Flat(_) => layers(&model, read),
        Look::Block {
            top,
            left,
            right,
            shaped,
        } => {
            if shaped {
                if let Some(own) = named(item, read, Some(SHAPED_FACE)) {
                    return Some(own);
                }
            } else if !plain_cube(&model.elements)
                && let Some(px) = shape(&model, read)
            {
                return sources::png_url(BLOCK_SIDE, &px);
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
/// cube of it (a trophy); none for anything else. What the model names
/// comes first, then a texture named after the block (the beacon's, inside its
/// glass), as in the mod (`Trophies.java`), which builds the same cube in the game.
pub fn faces(item: &str, read: &mut Read<'_>) -> Option<[String; 2]> {
    let model = model_of(item, read)?;
    let Look::Block {
        top,
        left,
        shaped: false,
        ..
    } = look_of(&model)
    else {
        return None;
    };
    let (namespace, path) = item.split_once(':')?;
    let find = |keys: &[&str]| keys.iter().find_map(|k| texture(&model.textures, k));
    let (side, mut lid) = if let Some(side) = find(&["front", "north", "side", "all", "texture"]) {
        let lid = find(&["top", "up", "end"]).unwrap_or_else(|| side.clone());
        (pixels(&side, read)?, pixels(&lid, read)?)
    } else {
        let mut own = |end: &str| pixels(&format!("{namespace}:block/{path}{end}"), read);
        if let Some(side) = ["", "_side", "_front"].iter().find_map(|end| own(end)) {
            let lid = own("_top").unwrap_or_else(|| side.clone());
            (side, lid)
        } else {
            (pixels(&left, read)?, pixels(&top, read)?)
        }
    };
    // A side that is mostly holes (a rod) makes no cube; the empty rows above a low
    // block (a sensor, a slab) are none of its side.
    let rows = side.1.chunks(side.0 as usize * 4);
    let seen = |row: &[u8]| row.as_chunks::<4>().0.iter().filter(|p| p[3] > 16).count();
    let (count, all) = rows
        .map(|row| (seen(row), side.0 as usize))
        .skip_while(|(n, _)| *n == 0)
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    if count * 2 <= all {
        return None;
    }
    // The block's name before 1.13 was the plant's after it, which is flat.
    if matches!(item, "minecraft:grass_block" | "minecraft:grass") {
        paint(&mut lid.1, GRASS);
    }
    Some([
        sources::png_url(side.0, &side.1)?,
        sources::png_url(lid.0, &lid.1)?,
    ])
}

/// A plains meadow's green: the game's file of a grass block's top is grey.
const GRASS: [u8; 3] = [0x79, 0xC0, 0x5A];

/// Lays a colour over grey pixels, as the game tints them.
fn paint(rgba: &mut [u8], colour: [u8; 3]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        for c in 0..3 {
            p[c] = (u16::from(p[c]) * u16::from(colour[c]) / 255) as u8;
        }
    }
}

/// The colour the game lays over the faces or the layer of tint `index`: a
/// constant, a meadow's green, or what an undyed, unfilled item has.
fn tint(tints: &[Value], index: u64) -> Option<[u8; 3]> {
    let tint = tints.get(usize::try_from(index).ok()?)?;
    if tint
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|t| t.strip_prefix("minecraft:").unwrap_or(t) == "grass")
    {
        return Some(GRASS);
    }
    let colour = tint
        .get("value")
        .or_else(|| tint.get("default"))?
        .as_i64()?;
    let [.., r, g, b] = colour.to_be_bytes();
    Some([r, g, b])
}

/// `over` drawn on `under`, both with an alpha.
fn blend(under: [f32; 4], over: [f32; 4]) -> [f32; 4] {
    let alpha = over[3] + under[3] * (1.0 - over[3]);
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let mix = |c: usize| (over[c] * over[3] + under[c] * under[3] * (1.0 - over[3])) / alpha;
    [mix(0), mix(1), mix(2), alpha]
}

/// A flat item: its layers one over another, each in its colour (a potion is
/// its drink and its bottle).
fn layers(model: &Model, read: &mut Read<'_>) -> Option<String> {
    let mut found = Vec::new();
    for n in 0..MAX_LAYERS {
        let Some(id) = texture(&model.textures, &format!("layer{n}")) else {
            break;
        };
        let Some(mut layer) = pixels(&id, read) else {
            if n == 0 {
                return None;
            }
            continue;
        };
        if let Some(colour) = tint(&model.tints, n as u64) {
            paint(&mut layer.1, colour);
        }
        found.push(layer);
    }
    if let [only] = found.as_slice() {
        return sources::png_url(only.0, &only.1);
    }
    let side = found.iter().map(|l| l.0).max()?;
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let at = |n: u32| (n as f32 + 0.5) / side as f32;
            let px = found.iter().fold([0.0; 4], |px, layer| {
                blend(
                    px,
                    sample(layer, at(x), at(y)).map(|c| f32::from(c) / 255.0),
                )
            });
            out.extend(px.map(|c| (c * 255.0).round() as u8));
        }
    }
    sources::png_url(side, &out)
}

type Vec3 = [f32; 3];

/// Three numbers of a model, held to a few blocks around it.
fn vec3(value: Option<&Value>) -> Option<Vec3> {
    let v = value?.as_array().filter(|v| v.len() == 3)?;
    let at = |i: usize| v[i].as_f64().map(|n| n.clamp(-32.0, 48.0) as f32);
    Some([at(0)?, at(1)?, at(2)?])
}

/// Whether a shape is the game's whole cube with nothing tinted: [`cube`] draws it.
fn plain_cube(elements: &[Value]) -> bool {
    elements.iter().all(|e| {
        vec3(e.get("from")) == Some([0.0; 3])
            && vec3(e.get("to")) == Some([16.0; 3])
            && e.get("faces")
                .and_then(Value::as_object)
                .is_none_or(|f| f.values().all(|f| f.get("tintindex").is_none()))
    })
}

/// How a box is turned: about an axis through a point.
fn turned(p: Vec3, rotation: Option<&Value>, direction: bool) -> Vec3 {
    let Some(r) = rotation else { return p };
    let angle = r.get("angle").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let (a, b) = match r.get("axis").and_then(Value::as_str) {
        Some("x") => (1, 2),
        Some("y") => (2, 0),
        Some("z") => (0, 1),
        _ => return p,
    };
    let origin = match vec3(r.get("origin")) {
        Some(o) if !direction => o,
        _ => [0.0; 3],
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    let (da, db) = (p[a] - origin[a], p[b] - origin[b]);
    let mut out = p;
    out[a] = origin[a] + da * cos - db * sin;
    out[b] = origin[b] + da * sin + db * cos;
    out
}

/// A block's own shape seen as [`cube`] is: its boxes from the corner between
/// the east side (left) and the north one (right), the way the game's slot
/// shows them. None when nothing of it can be drawn.
fn shape(model: &Model, read: &mut Read<'_>) -> Option<Vec<u8>> {
    let side = BLOCK_SIDE as usize;
    let half = BLOCK_SIDE as f32 / 2.0;
    let on_screen = |p: Vec3| {
        (
            half * (32.0 - p[0] - p[2]) / 16.0,
            half * (16.0 + p[0] - p[2]) / 32.0 + half * (16.0 - p[1]) / 16.0,
        )
    };
    let mut found: HashMap<String, Option<(u32, Vec<u8>)>> = HashMap::new();
    // Each pixel's faces: how near, and the colour.
    let mut drawn: Vec<Vec<(f32, [f32; 4])>> = vec![Vec::new(); side * side];
    for element in &model.elements {
        let (Some(from), Some(to)) = (vec3(element.get("from")), vec3(element.get("to"))) else {
            continue;
        };
        let Some(faces) = element.get("faces").and_then(Value::as_object) else {
            continue;
        };
        let rotation = element.get("rotation");
        let [x1, y1, z1] = from;
        let [x2, y2, z2] = to;
        let (dx, dy, dz) = (x2 - x1, y2 - y1, z2 - z1);
        for (name, face) in faces.iter().take(6) {
            // Its corner, its picture's right and down, where it looks, its part of the picture.
            let (corner, right, down, normal, whole) = match name.as_str() {
                "up" => (
                    [x1, y2, z1],
                    [dx, 0.0, 0.0],
                    [0.0, 0.0, dz],
                    [0.0, 1.0, 0.0],
                    [x1, z1, x2, z2],
                ),
                "north" => (
                    [x2, y2, z1],
                    [-dx, 0.0, 0.0],
                    [0.0, -dy, 0.0],
                    [0.0, 0.0, -1.0],
                    [16.0 - x2, 16.0 - y2, 16.0 - x1, 16.0 - y1],
                ),
                "south" => (
                    [x1, y2, z2],
                    [dx, 0.0, 0.0],
                    [0.0, -dy, 0.0],
                    [0.0, 0.0, 1.0],
                    [x1, 16.0 - y2, x2, 16.0 - y1],
                ),
                "west" => (
                    [x1, y2, z1],
                    [0.0, 0.0, dz],
                    [0.0, -dy, 0.0],
                    [-1.0, 0.0, 0.0],
                    [z1, 16.0 - y2, z2, 16.0 - y1],
                ),
                "east" => (
                    [x2, y2, z2],
                    [0.0, 0.0, -dz],
                    [0.0, -dy, 0.0],
                    [1.0, 0.0, 0.0],
                    [16.0 - z2, 16.0 - y2, 16.0 - z1, 16.0 - y1],
                ),
                _ => continue,
            };
            let normal = turned(normal, rotation, true);
            if normal[0] + normal[1] - normal[2] <= 0.01 {
                continue; // Looks away.
            }
            let light = normal[0].powi(2) * 0.8 + normal[1].powi(2) + normal[2].powi(2) * 0.6;
            let Some(id) = face.get("texture").and_then(Value::as_str).and_then(|t| {
                match t.strip_prefix('#') {
                    Some(key) => texture(&model.textures, key),
                    None => resource_id(t),
                }
            }) else {
                continue;
            };
            let picture = found.entry(id.clone()).or_insert_with(|| pixels(&id, read));
            let Some(picture) = picture else { continue };
            let colour = face
                .get("tintindex")
                .and_then(Value::as_u64)
                .and_then(|i| tint(&model.tints, i))
                .unwrap_or([255; 3]);
            let uv = face
                .get("uv")
                .and_then(Value::as_array)
                .and_then(|v| {
                    let at = |i: usize| v.get(i)?.as_f64().map(|n| n as f32);
                    Some([at(0)?, at(1)?, at(2)?, at(3)?])
                })
                .unwrap_or(whole);
            let quarter = face.get("rotation").and_then(Value::as_i64).unwrap_or(0);
            let corner = turned(corner, rotation, false);
            let right = turned(right, rotation, true);
            let down = turned(down, rotation, true);
            let add = |a: Vec3, b: Vec3| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
            let near = |p: Vec3| p[0] + p[1] - p[2];
            let (ox, oy) = on_screen(corner);
            let (rx, ry) = on_screen(add(corner, right));
            let (bx, by) = on_screen(add(corner, down));
            let (ax, ay, cx, cy) = (rx - ox, ry - oy, bx - ox, by - oy);
            let area = ax * cy - ay * cx;
            if area.abs() < 1e-3 {
                continue;
            }
            for (i, pixel) in drawn.iter_mut().enumerate() {
                let px = (i % side) as f32 + 0.5 - ox;
                let py = (i / side) as f32 + 0.5 - oy;
                let s = (px * cy - py * cx) / area;
                let t = (py * ax - px * ay) / area;
                if !(-1e-4..=1.0001).contains(&s) || !(-1e-4..=1.0001).contains(&t) {
                    continue;
                }
                let (a, b) = match quarter {
                    90 => (t, 1.0 - s),
                    180 => (1.0 - s, 1.0 - t),
                    270 => (1.0 - t, s),
                    _ => (s, t),
                };
                // Off the edge of its part, so a neighbour's pixels never show.
                let (a, b) = (a.clamp(0.001, 0.999), b.clamp(0.001, 0.999));
                let u = (uv[0] + (uv[2] - uv[0]) * a) / 16.0;
                let v = (uv[1] + (uv[3] - uv[1]) * b) / 16.0;
                let c = sample(picture, u, v);
                if c[3] == 0 {
                    continue;
                }
                let lit = |n: usize| f32::from(c[n]) / 255.0 * f32::from(colour[n]) / 255.0 * light;
                let depth = near(corner) + near(right) * s + near(down) * t;
                pixel.push((depth, [lit(0), lit(1), lit(2), f32::from(c[3]) / 255.0]));
            }
        }
    }
    if drawn.iter().all(Vec::is_empty) {
        return None;
    }
    let mut out = Vec::with_capacity(side * side * 4);
    for mut faces in drawn {
        // The farthest first; of two in one place (a grass block's side and its
        // green edge) the later one lies over.
        faces.sort_by_key(|f| (f.0 * 64.0).round() as i32);
        let px = faces.iter().fold([0.0; 4], |px, f| blend(px, f.1));
        out.extend(px.map(|c| (c * 255.0).round() as u8));
    }
    Some(out)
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

    /// A picture of one colour, as a texture file.
    fn plain(c: [u8; 4]) -> Vec<u8> {
        use base64::Engine as _;
        let url = sources::png_url(16, &c.repeat(256)).unwrap();
        base64::engine::general_purpose::STANDARD
            .decode(url.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap()
    }

    /// The drawn icon's pixels.
    fn drawn(files: &HashMap<String, Vec<u8>>, item: &str) -> Option<(u32, Vec<u8>)> {
        use base64::Engine as _;
        let mut read = |_: &str, name: &str, _: u64| files.get(name).cloned();
        let url = draw(item, &mut read)?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(url.strip_prefix("data:image/png;base64,")?)
            .ok()?;
        sources::square(&png, false)
    }

    fn at(icon: &(u32, Vec<u8>), x: u32, y: u32) -> [u8; 4] {
        let i = ((y * icon.0 + x) * 4) as usize;
        [icon.1[i], icon.1[i + 1], icon.1[i + 2], icon.1[i + 3]]
    }

    #[test]
    fn a_shape_is_drawn_from_its_boxes() {
        let faces =
            json!({"up": {"texture": "#a"}, "north": {"texture": "#a"}, "east": {"texture": "#a"}});
        let mut f = files(&[
            // Half a block, as the sculk sensor.
            (
                "assets/minecraft/models/item/half.json",
                json!({"parent": "block/block", "textures": {"a": {"sprite": "block/a"}, "top": "#a", "side": "#a"},
                    "elements": [{"from": [0, 0, 0], "to": [16, 8, 16], "faces": faces}]}),
            ),
            // A cube whose green is laid over a grey top, as the grass block.
            (
                "assets/minecraft/items/turf.json",
                json!({"model": {"type": "model", "model": "block/turf", "tints": [{"type": "constant", "value": -16_711_936}]}}),
            ),
            (
                "assets/minecraft/models/block/turf.json",
                json!({"parent": "block/block", "textures": {"top": "block/a", "side": "block/a"},
                    "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
                        "up": {"texture": "#top", "tintindex": 0}, "north": {"texture": "#side"}, "east": {"texture": "#side"}}}]}),
            ),
            // Junk: too many boxes, numbers and textures that are none.
            (
                "assets/minecraft/models/item/heap.json",
                json!({"parent": "block/block", "textures": {"all": "block/a"},
                    "elements": vec![json!({"from": [0, 0, 0], "to": [1, 1, 1], "faces": faces}); 65]}),
            ),
            (
                "assets/minecraft/models/item/junk.json",
                json!({"parent": "block/block", "textures": {"all": "block/a"},
                    "elements": [3, {"from": "x"}, {"from": [0, 0, 0], "to": [1e300, 1, 1], "rotation": {"angle": 1e300, "axis": "y", "origin": []},
                        "faces": {"up": {"texture": 1}, "north": {"texture": "#no"}, "odd": {}}}]}),
            ),
        ]);
        f.insert(
            "assets/minecraft/textures/block/a.png".into(),
            plain([200, 200, 200, 255]),
        );
        let half = drawn(&f, "minecraft:half").unwrap();
        assert_eq!(at(&half, 16, 4)[3], 0);
        assert_eq!(at(&half, 16, 12), [200, 200, 200, 255]);
        assert_eq!(at(&half, 4, 20), [160, 160, 160, 255]);
        assert_eq!(at(&half, 27, 20), [120, 120, 120, 255]);
        let turf = drawn(&f, "minecraft:turf").unwrap();
        assert_eq!(at(&turf, 16, 4), [0, 200, 0, 255]);
        assert_eq!(at(&turf, 4, 20), [160, 160, 160, 255]);
        // Nothing to draw of the shape: the cube, as before.
        assert_eq!(at(&drawn(&f, "minecraft:heap").unwrap(), 16, 4)[3], 255);
        assert_eq!(at(&drawn(&f, "minecraft:junk").unwrap(), 16, 4)[3], 255);
    }

    #[test]
    fn a_flat_items_layers_lie_one_over_another() {
        let mut f = files(&[(
            "assets/minecraft/models/item/leather_cap.json",
            json!({"parent": "item/generated", "textures": {"layer0": "item/cap", "layer1": "item/cap_edge"}}),
        )]);
        f.insert(
            "assets/minecraft/textures/item/cap.png".into(),
            plain([255, 255, 255, 255]),
        );
        f.insert(
            "assets/minecraft/textures/item/cap_edge.png".into(),
            plain([0, 0, 0, 0]),
        );
        // Undyed leather, as the older games' code paints it.
        let cap = drawn(&f, "minecraft:leather_cap").unwrap();
        assert_eq!(at(&cap, 8, 8), [0xA0, 0x65, 0x40, 255]);
        f.insert(
            "assets/minecraft/textures/item/cap_edge.png".into(),
            plain([9, 9, 9, 255]),
        );
        let cap = drawn(&f, "minecraft:leather_cap").unwrap();
        assert_eq!(at(&cap, 8, 8), [9, 9, 9, 255]);
    }

    #[test]
    fn a_blocks_faces_come_from_its_model_then_by_name() {
        let mut f = files(&[
            (
                "assets/minecraft/models/item/beacon.json",
                json!({"parent": "block/block", "textures": {"particle": "block/glass"}}),
            ),
            (
                "assets/minecraft/models/item/grass_block.json",
                json!({"parent": "block/block", "textures": {"top": "block/top", "side": "block/glass"}}),
            ),
            (
                "assets/minecraft/models/item/grass.json",
                json!({"parent": "block/block", "textures": {"top": "block/top", "side": "block/glass"}}),
            ),
        ]);
        for (name, c) in [("glass", 1), ("beacon", 2), ("top", 255)] {
            f.insert(
                format!("assets/minecraft/textures/block/{name}.png"),
                plain([c, c, c, 255]),
            );
        }
        let mut read = |_: &str, name: &str, _: u64| f.get(name).cloned();
        let url = |c: [u8; 4]| sources::png_url(16, &c.repeat(256)).unwrap();
        assert_eq!(
            faces("minecraft:beacon", &mut read),
            Some([url([2, 2, 2, 255]), url([2, 2, 2, 255])])
        );
        // Half a block is one, a rod is not.
        let row = |y: u32, x: u32| match y {
            0..8 => 0,
            _ if x < 2 => 255,
            _ => 128,
        };
        let png = |alpha: &dyn Fn(u32, u32) -> u8| {
            use base64::Engine as _;
            let px: Vec<u8> = (0..256)
                .flat_map(|i| [9, 9, 9, alpha(i / 16, i % 16)])
                .collect();
            let url = sources::png_url(16, &px).unwrap();
            base64::engine::general_purpose::STANDARD
                .decode(url.strip_prefix("data:image/png;base64,").unwrap())
                .unwrap()
        };
        let mut holed = f.clone();
        holed.insert(
            "assets/minecraft/textures/block/beacon.png".into(),
            png(&row),
        );
        let mut read = |_: &str, name: &str, _: u64| holed.get(name).cloned();
        assert!(faces("minecraft:beacon", &mut read).is_some());
        let mut holed = f.clone();
        holed.insert(
            "assets/minecraft/textures/block/beacon.png".into(),
            png(&|_, x| if x < 3 { 255 } else { 0 }),
        );
        let mut read = |_: &str, name: &str, _: u64| holed.get(name).cloned();
        assert_eq!(faces("minecraft:beacon", &mut read), None);
        let mut read = |_: &str, name: &str, _: u64| f.get(name).cloned();
        for grass in ["minecraft:grass_block", "minecraft:grass"] {
            assert_eq!(
                faces(grass, &mut read),
                Some([url([1, 1, 1, 255]), url([0x79, 0xC0, 0x5A, 255])])
            );
        }
    }
}
