//! 3D cosmetics: the catalog at skins.lapi.sh, its files by hash, and
//! what the launcher account wears. Anyone may look at the catalog; wearing
//! needs the account. A tried-on item is recoloured here to suit the skin on
//! the stage, the same way the service colours it for others in the game
//! (`skin_recipe::decor_colour`).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use skin_recipe::decor_colour;
use skin_recipe::glow;
use tauri::{AppHandle, Runtime};

use super::{
    Payload, Skins, SkinsProblem, base, data_url, frame_buffer, header_size, is_hash, png_reader,
};
use crate::launcher_account::{BodyError, body_within};
use crate::sync::lock;

/// The slots an item may sit in, as the service names them.
pub const SLOTS: [&str; 9] = [
    "head", "face", "neck", "shoulder", "chest", "back", "waist", "arm", "tail",
];
/// The most items the catalog may list.
const MAX_ITEMS: usize = 500;
/// The catalog's answer at most.
const MAX_CATALOG_BYTES: usize = 1024 * 1024;
/// A model at most (the mod takes the same).
const MAX_MODEL_BYTES: usize = 64 * 1024;
/// A texture, a slot map or a preview at most.
const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
/// The most pixels a cosmetic's texture or slot map has (the service's rule).
const MAX_PIXELS: u64 = 256 * 256 * 32;
/// A frame's side at most, and the frames of a strip.
const MAX_SIDE: u32 = 256;
const MAX_FRAMES: u32 = 32;
/// How long a fetched catalog is shown before it is asked again.
const CATALOG_KEPT: Duration = Duration::from_secs(10 * 60);
/// Files kept in memory, by hash: the last used last.
const FILES_KEPT: usize = 160;
const FILES_KEPT_BYTES: usize = 24 * 1024 * 1024;

/// One item of the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecorItem {
    pub id: String,
    pub slot: String,
    /// "free", "reward" (opened by playing) or "special" (given by hand).
    pub unlock: String,
    /// What opens it, for a reward or special item: a launcher
    /// achievement, a game's or mod's advancement, or a whole tab (`tab:` and
    /// its root advancement).
    pub achievement: Option<String>,
    /// Whether "auto" turns it to the skin's colours, or keeps its own.
    pub auto_colour: bool,
    pub preview: String,
    pub model: String,
    /// The model for slim (3-pixel) arms, for an arm or shoulder item that has one.
    pub slim: Option<String>,
    pub texture: DecorTexture,
    /// The slot map, for items whose colours change.
    pub slots: Option<String>,
    /// A trophy item's place: `head`, `chest`, `back` or `hip`.
    pub place: Option<String>,
    /// A hip trophy item's model for the other hip than the one it is drawn
    /// for.
    pub other_hip: Option<OtherHip>,
    /// Which of main, second and accent change.
    #[serde(skip)]
    pub recolor: [bool; 3],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherHip {
    pub model: String,
    /// The item as drawn (its `model`) hangs on the left hip.
    pub left: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecorTexture {
    pub hash: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    /// One time per frame, for an animation.
    pub frame_ms: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecorCatalog {
    /// What a player picks to wear.
    pub items: Vec<DecorItem>,
    /// The trophies' own shapes, worn only as a trophy.
    pub trophy_items: Vec<DecorItem>,
    /// What a trophy looks like by its game's item, as the service's
    /// `trophy_forms`: `items` by id, `rules` (an ending and a shape) and the
    /// `default`; a shape is `back`, `charm` or a trophy item's id.
    pub trophy_forms: TrophyForms,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrophyForms {
    pub items: std::collections::BTreeMap<String, String>,
    pub rules: Vec<(String, String)>,
    pub default: String,
}

/// What the account wears, and the reward and special items opened for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecorMine {
    pub worn: Vec<String>,
    pub open: Vec<String>,
    pub trophies: Vec<Trophy>,
}

/// Where trophies sit, one in each; which fits a trophy depends on its
/// shape (the catalog's `trophy_forms`).
pub const PLACES: [&str; 5] = ["head", "chest", "back", "hip_right", "hip_left"];
/// The most trophies worn at once.
pub const MAX_TROPHIES: usize = 3;

/// A worn trophy: for which achievement or advancement, the game's item it
/// shows and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trophy {
    pub of: String,
    pub item: String,
    pub place: String,
}

impl Trophy {
    fn fits(&self) -> bool {
        reward_of(&self.of)
            && crate::achievements::book::game_item(&self.item)
            && PLACES.contains(&self.place.as_str())
    }
}

/// What may open an item or carry a trophy: a launcher achievement, an
/// advancement, or a whole tab as `tab:<root advancement>`.
pub fn reward_of(text: &str) -> bool {
    is_item_id(text)
        || crate::achievements::account::advancement(text.strip_prefix("tab:").unwrap_or(text))
}

/// The catalog and files fetched lately.
#[derive(Default)]
pub struct Cache {
    catalog: Mutex<Option<(Instant, DecorCatalog)>>,
    files: Mutex<VecDeque<(String, Vec<u8>)>>,
}

/// An item's ID: lowercase letters, digits and `_`, up to 40.
pub fn is_item_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 40
        && text
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'))
}

fn hash_of(value: &Value) -> Option<String> {
    value["hash"]
        .as_str()
        .filter(|h| is_hash(h))
        .map(str::to_owned)
}

fn texture_of(value: &Value) -> Option<DecorTexture> {
    let number = |k: &str| value[k].as_u64().and_then(|v| u32::try_from(v).ok());
    let (width, height, frames) = (number("width")?, number("height")?, number("frames")?);
    if !(1..=MAX_SIDE).contains(&width)
        || !(1..=MAX_FRAMES).contains(&frames)
        || height != width.checked_mul(frames)?
    {
        return None;
    }
    let frame_ms: Vec<u32> = match value["frame_ms"].as_array() {
        None => Vec::new(),
        Some(list) => list
            .iter()
            .map(|v| v.as_u64().and_then(|v| u32::try_from(v).ok()))
            .collect::<Option<Vec<u32>>>()?,
    };
    // One time per frame of an animated one, none for a still one.
    let wanted = if frames > 1 { frames as usize } else { 0 };
    if frame_ms.len() != wanted || frame_ms.iter().any(|ms| !(50..=10_000).contains(ms)) {
        return None;
    }
    Some(DecorTexture {
        hash: hash_of(value)?,
        width,
        height,
        frames,
        frame_ms,
    })
}

fn item_of(value: &Value) -> Option<DecorItem> {
    let id = value["id"].as_str().filter(|id| is_item_id(id))?;
    let slot = value["slot"].as_str().filter(|s| SLOTS.contains(s))?;
    let unlock = value["unlock"]
        .as_str()
        .filter(|u| matches!(*u, "free" | "reward" | "special" | "trophy"))?;
    let place = match (unlock, value["place"].as_str()) {
        ("trophy", Some(p @ ("head" | "chest" | "back" | "hip"))) => Some(p.to_owned()),
        ("trophy", _) => return None,
        _ => None,
    };
    let other_hip = match (place.as_deref(), &value["other_hip"]) {
        (Some("hip"), other) => Some(OtherHip {
            model: hash_of(other)?,
            left: other["left"].as_bool()?,
        }),
        _ => None,
    };
    let auto_colour = match value["colour"].as_str()? {
        "auto" => true,
        "design" => false,
        _ => return None,
    };
    let recolor = ["main", "second", "accent"].map(|k| value["recolor"][k].as_bool() == Some(true));
    let recolours = recolor.contains(&true);
    Some(DecorItem {
        id: id.to_owned(),
        slot: slot.to_owned(),
        unlock: unlock.to_owned(),
        achievement: value["achievement"]
            .as_str()
            .filter(|a| matches!(unlock, "reward" | "special") && reward_of(a))
            .map(str::to_owned),
        auto_colour,
        preview: value["preview"]
            .as_str()
            .and_then(|url| url.rsplit('/').next())
            .filter(|h| is_hash(h))?
            .to_owned(),
        model: hash_of(&value["model"])?,
        slim: if value["slim"].is_null() {
            None
        } else {
            Some(hash_of(&value["slim"])?)
        },
        texture: texture_of(&value["texture"])?,
        slots: if recolours {
            Some(hash_of(&value["slots"])?)
        } else {
            None
        },
        place,
        other_hip,
        recolor,
    })
}

/// The catalog as the service answered it: items that are not well formed
/// are left out, and so is a second item of one ID.
pub fn catalog_of(value: &Value) -> Result<DecorCatalog, SkinsProblem> {
    let list = value["items"].as_array().ok_or(SkinsProblem::Server)?;
    let mut items: Vec<DecorItem> = Vec::new();
    for item in list.iter().filter_map(item_of) {
        if items.len() == MAX_ITEMS {
            break;
        }
        if !items.iter().any(|i| i.id == item.id) {
            items.push(item);
        }
    }
    let (trophy_items, items) = items.into_iter().partition(|i| i.unlock == "trophy");
    Ok(DecorCatalog {
        items,
        trophy_items,
        trophy_forms: forms_of(&value["trophy_forms"]),
    })
}

/// The most entries of the trophy shapes' table.
const MAX_FORMS: usize = 2000;

/// The table of trophy shapes; one not well formed, or a service from before
/// it, gives every trophy the hip charm.
fn forms_of(value: &Value) -> TrophyForms {
    let shape = |s: &str| is_item_id(s).then(|| s.to_owned());
    let items = value["items"]
        .as_object()
        .into_iter()
        .flatten()
        .take(MAX_FORMS)
        .filter(|(k, _)| crate::achievements::book::game_item(k))
        .filter_map(|(k, v)| Some((k.clone(), shape(v.as_str()?)?)))
        .collect();
    let rules = value["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_FORMS)
        .filter_map(|r| {
            let end = r[0]
                .as_str()
                .filter(|e| (2..=40).contains(&e.len()) && e.starts_with('_') && is_item_id(e))?;
            Some((end.to_owned(), shape(r[1].as_str()?)?))
        })
        .collect();
    let default = value["default"]
        .as_str()
        .and_then(shape)
        .unwrap_or_else(|| "charm".to_owned());
    TrophyForms {
        items,
        rules,
        default,
    }
}

fn mine_of(value: &Value) -> Result<DecorMine, SkinsProblem> {
    let ids = |list: &Value| -> Result<Vec<String>, SkinsProblem> {
        list.as_array()
            .ok_or(SkinsProblem::Server)?
            .iter()
            .take(MAX_ITEMS)
            .map(|v| {
                v.as_str()
                    .or_else(|| v["id"].as_str())
                    .filter(|id| is_item_id(id))
                    .map(str::to_owned)
                    .ok_or(SkinsProblem::Server)
            })
            .collect()
    };
    // A service from before trophies names none.
    let trophies = match &value["trophies"] {
        Value::Null => Vec::new(),
        list => list
            .as_array()
            .ok_or(SkinsProblem::Server)?
            .iter()
            .take(MAX_TROPHIES)
            .map(|t| {
                // The shape is the service's word for the game; the stage
                // finds it from the catalog's table.
                let mut t = t.clone();
                if let Some(o) = t.as_object_mut() {
                    o.remove("form");
                }
                serde_json::from_value::<Trophy>(t)
                    .ok()
                    .filter(Trophy::fits)
                    .ok_or(SkinsProblem::Server)
            })
            .collect::<Result<_, _>>()?,
    };
    Ok(DecorMine {
        worn: ids(&value["worn"])?,
        open: ids(&value["open"])?,
        trophies,
    })
}

/// A cosmetic's PNG as the service may serve it: its header within
/// `MAX_PIXELS`, the bound the service checks when the item is added.
fn fits_decor_png(png: &[u8]) -> bool {
    header_size(png).is_ok_and(|(w, h)| w > 0 && h > 0 && u64::from(w) * u64::from(h) <= MAX_PIXELS)
}

/// The pixels of a PNG (its first IDAT image), four bytes each; none past
/// `MAX_PIXELS`, whatever size its header claims.
pub fn rgba_of(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = png_reader(png)?;
    let (width, height) = (reader.info().width, reader.info().height);
    let mut buffer = frame_buffer(&reader)?;
    reader.next_frame(&mut buffer).ok()?;
    let rgba = match reader.output_color_type().0 {
        png::ColorType::Rgba => buffer,
        png::ColorType::GrayscaleAlpha => buffer
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => return None,
    };
    (rgba.len() as u64 == u64::from(width) * u64::from(height) * 4).then_some((width, height, rgba))
}

/// The item's texture in the colours "auto" gives it on this skin (a PNG),
/// its glow mask kept; as drawn when it keeps its own colours, has no slot
/// map, or the skin has too little colour to go by.
pub fn coloured(
    item: &DecorItem,
    texture: &[u8],
    slots: Option<&[u8]>,
    skin: Option<&[u8]>,
) -> Vec<u8> {
    let made = || -> Option<Vec<u8>> {
        let slots = slots.filter(|_| item.auto_colour)?;
        let (sw, sh, skin) = rgba_of(skin?)?;
        let palette = decor_colour::palette(&skin, sw, sh)?;
        let (w, h, mut rgba) = rgba_of(texture)?;
        let (_, _, map) = rgba_of(slots)?;
        if map.len() != rgba.len() {
            return None;
        }
        decor_colour::recolour(
            item.recolor,
            &mut rgba,
            &map,
            decor_colour::targets(&item.slot, &palette),
        );
        let levels = glow::mask_of(texture, rgba.len() / 4).ok()?;
        let png = crate::skins_import::encode(w, h, &rgba).ok()?;
        glow::attach(&png, levels.as_deref())
    };
    made().unwrap_or_else(|| texture.to_vec())
}

impl Skins {
    /// The catalog: anyone may look.
    pub async fn decor_catalog(&self) -> Result<DecorCatalog, SkinsProblem> {
        if let Some((at, catalog)) = lock(&self.decor.catalog).as_ref()
            && at.elapsed() < CATALOG_KEPT
        {
            return Ok(catalog.clone());
        }
        let request = self
            .http
            .get(format!("{}/v1/decor", base()))
            .header(reqwest::header::ACCEPT, "application/json");
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| SkinsProblem::Network)?;
        if response.status().as_u16() != 200 {
            return Err(SkinsProblem::Server);
        }
        let bytes = body_within(response, MAX_CATALOG_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => SkinsProblem::Network,
                BodyError::TooLarge => SkinsProblem::Server,
            })?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| SkinsProblem::Server)?;
        let catalog = catalog_of(&value)?;
        *lock(&self.decor.catalog) = Some((Instant::now(), catalog.clone()));
        Ok(catalog)
    }

    async fn decor_item(&self, id: &str) -> Result<DecorItem, SkinsProblem> {
        if !is_item_id(id) {
            return Err(SkinsProblem::Invalid);
        }
        let catalog = self.decor_catalog().await?;
        catalog
            .items
            .into_iter()
            .chain(catalog.trophy_items)
            .find(|i| i.id == id)
            .ok_or(SkinsProblem::Gone)
    }

    /// A file of the catalog; it must be the file its hash names.
    async fn decor_file(&self, hash: &str, max: usize) -> Result<Vec<u8>, SkinsProblem> {
        if !is_hash(hash) {
            return Err(SkinsProblem::Invalid);
        }
        {
            let mut files = lock(&self.decor.files);
            if let Some(at) = files.iter().position(|(h, _)| h == hash) {
                let entry = files.remove(at).expect("found above");
                let bytes = entry.1.clone();
                files.push_back(entry);
                return Ok(bytes);
            }
        }
        let request = self.http.get(format!("{}/v1/decor/files/{hash}", base()));
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| SkinsProblem::Network)?;
        if response.status().as_u16() != 200 {
            return Err(SkinsProblem::Server);
        }
        let bytes = body_within(response, max).await.map_err(|e| match e {
            BodyError::Network => SkinsProblem::Network,
            BodyError::TooLarge => SkinsProblem::Server,
        })?;
        let sum: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if sum != hash {
            return Err(SkinsProblem::Server);
        }
        let mut files = lock(&self.decor.files);
        let mut kept: usize = files.iter().map(|(_, b)| b.len()).sum();
        while !files.is_empty()
            && (files.len() >= FILES_KEPT || kept + bytes.len() > FILES_KEPT_BYTES)
        {
            kept -= files.pop_front().map_or(0, |(_, b)| b.len());
        }
        files.push_back((hash.to_owned(), bytes.clone()));
        Ok(bytes)
    }

    async fn decor_png(&self, hash: &str) -> Result<Vec<u8>, SkinsProblem> {
        let png = self.decor_file(hash, MAX_FILE_BYTES).await?;
        // The page decodes the card's picture too: no larger image than the
        // service's own rule lets in reaches it.
        if !fits_decor_png(&png) {
            return Err(SkinsProblem::Server);
        }
        Ok(png)
    }

    /// An item's picture for its card, as a `data:` URL.
    pub async fn decor_preview(&self, hash: &str) -> Result<String, SkinsProblem> {
        Ok(data_url(&self.decor_png(hash).await?))
    }

    /// An item's model (the JSON the mod reads too).
    pub async fn decor_model(&self, hash: &str) -> Result<Value, SkinsProblem> {
        let bytes = self.decor_file(hash, MAX_MODEL_BYTES).await?;
        let model: Value = serde_json::from_slice(&bytes).map_err(|_| SkinsProblem::Server)?;
        if !model.is_object() {
            return Err(SkinsProblem::Server);
        }
        Ok(model)
    }

    /// An item's texture as a `data:` URL, coloured for this skin (the skin
    /// on the stage, a PNG `data:` URL that passes the skin rules) as others
    /// will see it.
    pub async fn decor_texture(
        &self,
        id: &str,
        skin: Option<&str>,
    ) -> Result<String, SkinsProblem> {
        let item = self.decor_item(id).await?;
        let texture = self.decor_png(&item.texture.hash).await?;
        let slots = match (&item.slots, item.auto_colour) {
            (Some(hash), true) => Some(self.decor_png(hash).await?),
            _ => None,
        };
        let skin = skin.and_then(|url| {
            let data = url.strip_prefix("data:image/png;base64,").unwrap_or(url);
            super::texture(super::Kind::Skin, data).ok()
        });
        Ok(data_url(&coloured(
            &item,
            &texture,
            slots.as_deref(),
            skin.as_deref(),
        )))
    }

    /// What the account wears.
    pub async fn decor_mine<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<DecorMine, SkinsProblem> {
        let token = self.token(app).await?;
        mine_of(
            &self
                .call(&token, reqwest::Method::GET, "/v1/me/decor", Payload::None)
                .await?,
        )
    }

    /// Wears these items and nothing else, each in "auto" colours, and these
    /// trophies when given (left out, they stay).
    pub async fn decor_wear<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        ids: &[String],
        trophies: Option<&[Trophy]>,
    ) -> Result<DecorMine, SkinsProblem> {
        if ids.len() > SLOTS.len() || !ids.iter().all(|id| is_item_id(id)) {
            return Err(SkinsProblem::Invalid);
        }
        if let Some(list) = trophies {
            let mut places: Vec<&str> = list.iter().map(|t| t.place.as_str()).collect();
            places.sort_unstable();
            places.dedup();
            if list.len() > MAX_TROPHIES
                || places.len() != list.len()
                || !list.iter().all(Trophy::fits)
            {
                return Err(SkinsProblem::Invalid);
            }
        }
        let worn: Vec<Value> = ids
            .iter()
            .map(|id| json!({"id": id, "colour": "auto"}))
            .collect();
        let token = self.token(app).await?;
        let mine = mine_of(
            &self
                .call(
                    &token,
                    reqwest::Method::PUT,
                    "/v1/me/decor",
                    Payload::Json(match trophies {
                        Some(list) => json!({ "worn": worn, "trophies": list }),
                        None => json!({ "worn": worn }),
                    }),
                )
                .await?,
        )?;
        self.worn_changed();
        Ok(mine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> Value {
        let h = "a".repeat(64);
        json!({
            "id": id, "slot": "back", "unlock": "free", "colour": "auto",
            "recolor": {"main": true, "second": false, "accent": false},
            "slots": {"hash": h, "url": "x"},
            "preview": format!("https://skins.lapi.sh/v1/decor/files/{h}"),
            "model": {"hash": h, "url": "x"},
            "texture": {"hash": h, "width": 64, "height": 128, "frames": 2,
                "frame_ms": [100, 200], "url": "x"},
        })
    }

    #[test]
    fn an_arm_item_may_have_a_model_for_slim_arms() {
        let mut slim = item("wristband");
        slim["slim"] = json!({"hash": "b".repeat(64), "url": "x"});
        let mut bad = item("watch");
        bad["slim"] = json!({"hash": "../../etc", "url": "x"});
        let catalog = catalog_of(&json!({"items": [slim, bad, item("scarf")]})).unwrap();
        let slims: Vec<(&str, Option<&str>)> = catalog
            .items
            .iter()
            .map(|i| (i.id.as_str(), i.slim.as_deref()))
            .collect();
        assert_eq!(
            slims,
            [
                ("wristband", Some("b".repeat(64).as_str())),
                ("scarf", None)
            ]
        );
    }

    #[test]
    fn the_catalog_keeps_only_well_formed_items() {
        let mut bad_slot = item("b");
        bad_slot["slot"] = json!("hat");
        let mut bad_strip = item("c");
        bad_strip["texture"]["height"] = json!(100);
        let mut bad_ms = item("d");
        bad_ms["texture"]["frame_ms"] = json!([10, 200]);
        let mut bad_hash = item("e");
        bad_hash["model"]["hash"] = json!("../../etc");
        let mut bad_preview = item("f");
        bad_preview["preview"] = json!("https://skins.lapi.sh/v1/decor/files/zz");
        let catalog = catalog_of(&json!({"items": [
            item("angel_wings"), item("Angel"), item("x/y"), bad_slot, bad_strip, bad_ms,
            bad_hash, bad_preview, item("angel_wings"), 7, null
        ]}))
        .unwrap();
        let ids: Vec<&str> = catalog.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["angel_wings"]);
        assert_eq!(catalog.items[0].texture.frame_ms, [100, 200]);
        assert_eq!(catalog.items[0].achievement, None);
        // An achievement opens a reward item; on a free one, or not plain, it is dropped.
        let mut reward = item("dragon_wings");
        reward["unlock"] = json!("reward");
        reward["achievement"] = json!("hours_100");
        let mut junk = item("medal");
        junk["unlock"] = json!("reward");
        junk["achievement"] = json!("../x");
        let mut free = item("scarf");
        free["achievement"] = json!("friend");
        let mut elytra = item("firework_pack");
        elytra["unlock"] = json!("reward");
        elytra["achievement"] = json!("minecraft:end/elytra");
        let mut tab = item("gear_pack");
        tab["unlock"] = json!("reward");
        tab["achievement"] = json!("tab:create:root");
        let three = catalog_of(&json!({"items": [reward, junk, free, elytra, tab]})).unwrap();
        let opened: Vec<Option<&str>> = three
            .items
            .iter()
            .map(|i| i.achievement.as_deref())
            .collect();
        assert_eq!(
            opened,
            [
                Some("hours_100"),
                None,
                None,
                Some("minecraft:end/elytra"),
                Some("tab:create:root")
            ]
        );
        assert!(catalog_of(&json!({"items": 1})).is_err());
        let many: Vec<Value> = (0..600).map(|i| item(&format!("i{i}"))).collect();
        assert_eq!(
            catalog_of(&json!({ "items": many })).unwrap().items.len(),
            MAX_ITEMS
        );
    }

    #[test]
    fn trophy_items_have_a_place_and_the_catalog_its_shapes() {
        let mut bobber = item("fishing_bobber");
        bobber["unlock"] = json!("trophy");
        bobber["place"] = json!("head");
        let mut bucket = item("mini_bucket__water");
        bucket["unlock"] = json!("trophy");
        bucket["place"] = json!("hip");
        bucket["other_hip"] = json!({"hash": "c".repeat(64), "url": "x", "left": true});
        let mut placeless = item("moon_pin");
        placeless["unlock"] = json!("trophy");
        let mut no_other = item("paw_tag");
        no_other["unlock"] = json!("trophy");
        no_other["place"] = json!("hip");
        let mut free_place = item("scarf");
        free_place["place"] = json!("head");
        let catalog = catalog_of(&json!({
            "items": [bobber, bucket, placeless, no_other, free_place],
            "trophy_forms": {
                "items": {"minecraft:fishing_rod": "fishing_bobber", "cake": "x", "minecraft:bow": "../x"},
                "rules": [["_bucket", "mini_bucket__water"], ["", "back"], ["_x"], 5],
                "default": "charm",
            },
        }))
        .unwrap();
        assert_eq!(catalog.items.len(), 1);
        let places: Vec<(&str, Option<&str>, Option<bool>)> = catalog
            .trophy_items
            .iter()
            .chain(&catalog.items)
            .map(|i| {
                (
                    i.id.as_str(),
                    i.place.as_deref(),
                    i.other_hip.as_ref().map(|o| o.left),
                )
            })
            .collect();
        assert_eq!(
            places,
            [
                ("fishing_bobber", Some("head"), None),
                ("mini_bucket__water", Some("hip"), Some(true)),
                ("scarf", None, None),
            ]
        );
        let forms = &catalog.trophy_forms;
        assert_eq!(forms.items.len(), 1);
        assert_eq!(
            forms.rules,
            [("_bucket".to_owned(), "mini_bucket__water".to_owned())]
        );
        assert_eq!(forms.default, "charm");
        // A service from before shapes: every trophy is a charm.
        let old = catalog_of(&json!({"items": []})).unwrap();
        assert_eq!(old.trophy_forms.default, "charm");
    }

    #[test]
    fn what_is_worn_reads_ids_only() {
        let mine = mine_of(&json!({"worn": [{"id": "halo", "colour": "auto"}], "open": ["crown"]}))
            .unwrap();
        assert_eq!(mine.worn, ["halo"]);
        assert_eq!(mine.open, ["crown"]);
        assert!(mine_of(&json!({"worn": [{"id": "../x"}], "open": []})).is_err());
        assert!(mine_of(&json!({})).is_err());
        // Trophies: none from a service before them; junk refuses the answer.
        let cake = json!({"of": "first_game", "item": "minecraft:cake", "place": "hip_left", "form": "charm"});
        let mine = mine_of(&json!({"worn": [], "open": [], "trophies": [cake]})).unwrap();
        assert_eq!(mine.trophies[0].item, "minecraft:cake");
        for junk in [
            json!({"of": "first_game", "item": "cake", "place": "hip_left"}),
            json!({"of": "../x", "item": "minecraft:cake", "place": "hip_left"}),
            json!({"of": "first_game", "item": "minecraft:cake", "place": "belt"}),
            json!({"of": "first_game", "item": "minecraft:cake", "place": "hip_left", "x": 1}),
        ] {
            assert!(
                mine_of(&json!({"worn": [], "open": [], "trophies": [junk]})).is_err(),
                "{junk}"
            );
        }
    }

    #[test]
    fn item_ids_are_plain() {
        assert!(is_item_id("fennec_ears"));
        for bad in ["", "A", "a-b", "a/b", "ä", &"a".repeat(41)] {
            assert!(!is_item_id(bad), "{bad}");
        }
    }

    fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let rgba: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| pixel(x, y))
            .collect();
        crate::skins_import::encode(width, height, &rgba).unwrap()
    }

    #[test]
    fn a_tried_item_takes_the_skins_colours() {
        let mut item = catalog_of(&json!({"items": [item("wings")]}))
            .unwrap()
            .items[0]
            .clone();
        item.texture.height = 16;
        let texture = png(16, 16, |_, _| [250, 250, 250, 255]);
        let slots = png(16, 16, |_, _| [255, 0, 0, 255]);
        let skin = png(64, 64, |_, y| {
            if y < 10 {
                [200, 160, 40, 255]
            } else {
                [30, 90, 160, 255]
            }
        });
        let made = coloured(&item, &texture, Some(&slots), Some(&skin));
        let (_, _, rgba) = rgba_of(&made).unwrap();
        assert_ne!(&rgba[..3], &[250, 250, 250], "recoloured");
        // As drawn: an item that keeps its colours, no skin, or a broken one.
        item.auto_colour = false;
        assert_eq!(
            coloured(&item, &texture, Some(&slots), Some(&skin)),
            texture
        );
        item.auto_colour = true;
        assert_eq!(coloured(&item, &texture, Some(&slots), None), texture);
        assert_eq!(
            coloured(&item, &texture, Some(&slots), Some(b"junk")),
            texture
        );
        let small = png(8, 8, |_, _| [255, 0, 0, 255]);
        assert_eq!(
            coloured(&item, &texture, Some(&small), Some(&skin)),
            texture
        );
    }

    #[test]
    fn a_picture_claiming_a_huge_size_is_never_made_room_for() {
        let bomb = crate::skins::test_png::claiming(16_384, 1_000_000);
        assert!(rgba_of(&bomb).is_none());
        assert!(!fits_decor_png(&bomb));
        assert!(!fits_decor_png(&crate::skins::test_png::claiming(
            4096, 4096
        )));
        assert!(fits_decor_png(&crate::skins::test_png::claiming(
            256,
            256 * 32
        )));
        assert!(!fits_decor_png(b"\x89PNG\r\n\x1a\n"));
    }
}
