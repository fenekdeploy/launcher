//! "Create" in the wardrobe (stage 3): skins drawn from recipes on
//! this computer, by the same code the skins service draws the catalog's
//! batches with (shared/skin-recipe). "Random", "Similar" and the
//! constructor ("By parts") need no model, no account and no network; a
//! recipe the model wrote comes from the service already checked and is
//! checked again here before it is drawn. Nothing leaves this computer until
//! the player wears or keeps a skin, which is then an ordinary upload.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use skin_recipe::skin::{self, Recipe, S};
use skin_recipe::{cape, cape_make, make};

use crate::skins::{Kind, SkinsProblem};

/// A recipe's title as the interface may show it, at most.
pub const TITLE_CHARS: usize = 32;
/// A title as it may come in, at most (it is cut to `TITLE_CHARS` after).
pub const TITLE_MAX_BYTES: usize = 1024;

/// A recipe drawn, for the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drawn {
    /// The PNG as a `data:` URL.
    pub preview: String,
    pub slim: bool,
}

/// One choice of a part, drawn into the recipe it would make; none when that
/// recipe does not pass (hair the colour of the skin, a person without
/// clothes). Hair is also drawn without what is on the head for its tile,
/// which would hide it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartChoice {
    pub value: &'static str,
    pub preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile: Option<String>,
    /// A cape's choice: the recipe the preview is drawn from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe: Option<cape::Recipe>,
}

/// A drawn PNG with what glows in the dark in it, if anything does.
fn with_glow(png: &[u8], glow: Option<Vec<u8>>) -> Result<Vec<u8>, SkinsProblem> {
    skin_recipe::glow::attach(png, glow.as_deref()).ok_or(SkinsProblem::BadPng)
}

/// The PNG of a recipe that passes, or why not.
pub fn png(recipe: &Recipe) -> Result<(Vec<u8>, bool), SkinsProblem> {
    let checked = recipe.check().map_err(|_| SkinsProblem::Invalid)?;
    let png = crate::skins_import::encode(S as u32, S as u32, &checked.draw())?;
    let png = with_glow(&png, checked.glow_strip(S, "none"))?;
    Ok((png, checked.slim()))
}

pub fn draw(recipe: &Recipe) -> Result<Drawn, SkinsProblem> {
    let (png, slim) = png(recipe)?;
    Ok(Drawn {
        preview: crate::skins::data_url(&png),
        slim,
    })
}

/// Every choice of the part `field`, each drawn into `recipe`.
pub fn choices(recipe: &Recipe, field: &str) -> Result<Vec<PartChoice>, SkinsProblem> {
    let (_, list) = make::PARTS
        .iter()
        .find(|(name, _)| *name == field)
        .ok_or(SkinsProblem::Invalid)?;
    recipe.check().map_err(|_| SkinsProblem::Invalid)?;
    Ok(list
        .iter()
        .map(|value| {
            let mut r = recipe.clone();
            r.set_part(field, value);
            let preview = draw(&r).ok().map(|d| d.preview);
            let tile = if field == "hair" && r.headwear != "none" && preview.is_some() {
                r.headwear = "none".into();
                draw(&r).ok().map(|d| d.preview)
            } else {
                None
            };
            PartChoice {
                value,
                preview,
                tile,
                recipe: None,
            }
        })
        .collect())
}

/// How many variants "Random" gives, as "Similar" and the model do.
pub const VARIANTS: usize = 4;

/// `VARIANTS` recipes from nothing, each from its own seed (one clock reading
/// could be the same twice in a row).
pub fn random(seed: u64) -> Vec<Recipe> {
    (0..VARIANTS as u64)
        .map(|i| make::random(seed.wrapping_add(i.wrapping_mul(0x9E37_79B9_7F4A_7C15))))
        .collect()
}

/// A seed for "Random" and "Similar": the clock's nanoseconds, enough
/// for pictures nobody has to guess.
pub fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

/// A title the interface may show: printable letters only (no controls, no
/// direction or invisible marks), spaces folded, at most `TITLE_CHARS`.
/// Kept for the player alone; nobody else sees it unless they type it.
pub fn title(text: &str) -> String {
    let plain: String = text
        .chars()
        .map(|c| {
            if c.is_control() || crate::skins::is_hidden_mark(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    plain
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(TITLE_CHARS)
        .collect()
}

/// How large a skin is drawn and how it moves (stage 5): 64, 128 or
/// 256 px; still, blinking or with glowing eyes. Anything else is refused.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Finish {
    pub size: u16,
    pub animation: String,
}

impl Default for Finish {
    fn default() -> Self {
        Self {
            size: S as u16,
            animation: "none".into(),
        }
    }
}

impl Finish {
    fn checked(&self) -> Result<(usize, &'static str), SkinsProblem> {
        let size = usize::from(self.size);
        let animation = skin::ANIMATIONS
            .iter()
            .find(|a| **a == self.animation)
            .ok_or(SkinsProblem::Invalid)?;
        if !skin::SIZES.contains(&size) {
            return Err(SkinsProblem::Invalid);
        }
        Ok((size, animation))
    }
}

/// The recipe a wardrobe skin or cape was made from in "Create" (the service
/// keeps it, own_recipe.rs there): "Similar" starts from it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum OwnRecipe {
    Skin {
        recipe: Box<Recipe>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish: Option<Finish>,
    },
    Cape {
        cape: Box<cape::Recipe>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<u16>,
    },
}

impl OwnRecipe {
    /// The one to keep with a drawn skin: the finish only when it is not 64 and still.
    pub fn of(recipe: Recipe, finish: &Finish) -> Self {
        let plain = *finish == Finish::default();
        Self::Skin {
            recipe: Box::new(recipe),
            finish: (!plain).then(|| finish.clone()),
        }
    }

    /// The one to keep with a drawn cape: size only when not 64.
    pub fn of_cape(cape: cape::Recipe, size: usize) -> Self {
        Self::Cape {
            cape: Box::new(cape),
            size: (size != cape::W).then_some(size as u16),
        }
    }

    /// One the service gave back, drawn by us: none when anything is off.
    pub fn checked(value: serde_json::Value) -> Option<Self> {
        let obj = value.as_object()?;
        let is_skin =
            obj.contains_key("recipe") && obj.keys().all(|k| k == "recipe" || k == "finish");
        let is_cape = obj.contains_key("cape") && obj.keys().all(|k| k == "cape" || k == "size");
        if !(is_skin ^ is_cape) {
            return None;
        }
        let own: Self = serde_json::from_value(value).ok()?;
        match &own {
            Self::Skin { recipe, finish } => {
                recipe.check().ok()?;
                if let Some(f) = finish {
                    f.checked().ok()?;
                }
            }
            Self::Cape { cape, size } => {
                cape.check().ok()?;
                if let Some(s) = size
                    && !cape::SIZES.contains(&usize::from(*s))
                {
                    return None;
                }
            }
        }
        Some(own)
    }

    pub fn finish(&self) -> Option<&Finish> {
        match self {
            Self::Skin { finish, .. } => finish.as_ref(),
            Self::Cape { .. } => None,
        }
    }

    pub fn matches_kind(&self, kind: Kind) -> bool {
        matches!(
            (self, kind),
            (Self::Skin { .. }, Kind::Skin) | (Self::Cape { .. }, Kind::Cape)
        )
    }
}

/// How large a cape is drawn and how it moves: 64, 128 or 256 px; none or one
/// of `cape::ANIMATIONS`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapeFinish {
    pub size: u16,
    pub animation: String,
}

impl Default for CapeFinish {
    fn default() -> Self {
        Self {
            size: cape::W as u16,
            animation: "none".into(),
        }
    }
}

impl CapeFinish {
    fn checked(&self) -> Result<(usize, &'static str), SkinsProblem> {
        let size = usize::from(self.size);
        let animation = cape::ANIMATIONS
            .iter()
            .find(|a| **a == self.animation)
            .ok_or(SkinsProblem::Invalid)?;
        if !cape::SIZES.contains(&size) {
            return Err(SkinsProblem::Invalid);
        }
        Ok((size, animation))
    }
}

/// A cape recipe drawn at its size and animation, for cards or the fitting room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawnCape {
    pub preview: String,
    pub size: u32,
    pub frames: u32,
    pub frame_ms: Vec<u32>,
}

/// Four random capes from nothing, each from its own seed.
pub fn cape_random(seed: u64) -> Vec<cape::Recipe> {
    (0..VARIANTS as u64)
        .map(|i| cape_make::random(seed.wrapping_add(i.wrapping_mul(0x9E37_79B9_7F4A_7C15))))
        .collect()
}

/// Four capes like `recipe`.
pub fn cape_similar(recipe: &cape::Recipe, seed: u64) -> Result<Vec<cape::Recipe>, SkinsProblem> {
    recipe.check().map_err(|_| SkinsProblem::Invalid)?;
    Ok(cape_make::similar(recipe, seed))
}

/// A cape matched to a skin recipe's palette and motif.
pub fn cape_for_skin(recipe: &Recipe, seed: u64) -> Result<cape::Recipe, SkinsProblem> {
    recipe.check().map_err(|_| SkinsProblem::Invalid)?;
    Ok(cape_make::for_skin(recipe, seed))
}

type CapeStrip = (Vec<u8>, usize, u32, Vec<u32>, cape::Recipe);

/// Applies an optional `CapeFinish` (size + animation) to a cape recipe.
/// If the requested animation needs an emblem or border the cape lacks, keeps
/// `"none"` instead of refusing to draw.
fn cape_strip(
    recipe: &cape::Recipe,
    finish: Option<&CapeFinish>,
) -> Result<CapeStrip, SkinsProblem> {
    let (size, effective) = match finish {
        Some(f) => {
            let (size, anim) = f.checked()?;
            let mut r = recipe.clone();
            if anim == "none" || !cape::animation_fits(&r, anim) {
                "none".clone_into(&mut r.animation);
            } else {
                anim.clone_into(&mut r.animation);
            }
            (size, r)
        }
        None => (cape::W, recipe.clone()),
    };
    let checked = effective.check().map_err(|_| SkinsProblem::Invalid)?;
    let (rgba, frames, ms) = checked.draw_at(size);
    let k = size / cape::W;
    let png =
        crate::skins_import::encode((cape::W * k) as u32, ((cape::H * k) as u32) * frames, &rgba)?;
    let png = with_glow(&png, checked.glow_at(size))?;
    let frame_ms = if frames > 1 {
        vec![ms; frames as usize]
    } else {
        Vec::new()
    };
    Ok((png, size, frames, frame_ms, effective))
}

pub fn cape_draw(
    recipe: &cape::Recipe,
    finish: Option<&CapeFinish>,
) -> Result<DrawnCape, SkinsProblem> {
    let (png, size, frames, frame_ms, _) = cape_strip(recipe, finish)?;
    Ok(DrawnCape {
        preview: crate::skins::data_url(&png),
        size: size as u32,
        frames,
        frame_ms,
    })
}

/// Every choice of a cape part `field`, drawn static at 64×32 for fast tiles.
pub fn cape_choices(recipe: &cape::Recipe, field: &str) -> Result<Vec<PartChoice>, SkinsProblem> {
    let list = cape_make::choices(field).ok_or(SkinsProblem::Invalid)?;
    recipe.check().map_err(|_| SkinsProblem::Invalid)?;
    let still = CapeFinish::default();
    Ok(list
        .into_iter()
        .map(|value| {
            let mut r = recipe.clone();
            let preview = if cape_make::set_part(&mut r, field, value) {
                cape_draw(&r, Some(&still)).ok().map(|d| d.preview)
            } else {
                None
            };
            PartChoice {
                value,
                recipe: preview.is_some().then_some(r),
                preview,
                tile: None,
            }
        })
        .collect())
}

/// Draws a cape recipe as a picked cape ready to wear or keep as an upload.
pub fn cape_picked(
    recipe: &cape::Recipe,
    finish: Option<&CapeFinish>,
) -> Result<(crate::skins_import::Imported, cape::Recipe, usize), SkinsProblem> {
    let (png, size, frames, frame_ms, effective) = cape_strip(recipe, finish)?;
    let mut imported = crate::skins_import::import(Kind::Cape, &png)?;
    if imported.shape.frames != frames {
        return Err(SkinsProblem::Invalid);
    }
    imported.frame_ms = frame_ms;
    Ok((imported, effective, size))
}

/// A recipe drawn at its size and with its animation, for the fitting room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finished {
    /// The PNG as a `data:` URL: the frames one under another.
    pub preview: String,
    pub slim: bool,
    pub size: u32,
    pub frames: u32,
    /// One per frame; empty for a still skin.
    pub frame_ms: Vec<u32>,
}

/// The PNG of a recipe at its finish, its arms and its frames' times.
fn strip(
    recipe: &Recipe,
    finish: &Finish,
) -> Result<(Vec<u8>, bool, usize, Vec<u32>), SkinsProblem> {
    let checked = recipe.check().map_err(|_| SkinsProblem::Invalid)?;
    let (size, animation) = finish.checked()?;
    let (rgba, ms) = checked.draw_strip(size, animation);
    let frames = ms.len();
    let png = crate::skins_import::encode(size as u32, (size * frames) as u32, &rgba)?;
    let png = with_glow(&png, checked.glow_strip(size, animation))?;
    let ms = if frames > 1 { ms } else { Vec::new() };
    Ok((png, checked.slim(), size, ms))
}

pub fn finished(recipe: &Recipe, finish: &Finish) -> Result<Finished, SkinsProblem> {
    let (png, slim, size, frame_ms) = strip(recipe, finish)?;
    Ok(Finished {
        preview: crate::skins::data_url(&png),
        slim,
        size: size as u32,
        frames: frame_ms.len().max(1) as u32,
        frame_ms,
    })
}

/// Draws a recipe as a picked skin at its finish, ready to wear or keep as an
/// upload.
pub fn picked(
    recipe: &Recipe,
    finish: &Finish,
) -> Result<(crate::skins_import::Imported, bool), SkinsProblem> {
    let (png, slim, _, frame_ms) = strip(recipe, finish)?;
    let mut imported = crate::skins_import::import(Kind::Skin, &png)?;
    if imported.shape.frames as usize != frame_ms.len().max(1) {
        return Err(SkinsProblem::Invalid);
    }
    imported.frame_ms = frame_ms;
    Ok((imported, slim))
}

// "Come up with 4 variants": the player's words, through the skins service.

/// A description, in characters, at most (the service's bound).
pub const WORDS_CHARS: usize = 200;
/// The kinds of skin the player may pick (the catalog's, the service's list).
pub const STYLES: [&str; 12] = [
    "animals", "warriors", "mages", "fantasy", "simple", "holidays", "anime", "robots", "military",
    "cats", "girls", "hoodies",
];
/// The main colours a player may name (the service's list).
pub const COLORS: [&str; 12] = [
    "black", "white", "grey", "brown", "red", "orange", "yellow", "green", "blue", "purple",
    "pink", "beige",
];
pub const KINDS: [&str; 3] = ["skin", "cape", "set"];

fn default_kind() -> String {
    "skin".into()
}

/// What the player asks with.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Words {
    pub text: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub arms: String,
    pub freedom: String,
    #[serde(default)]
    pub colors: Vec<String>,
}

/// The request's body, the words checked as the service checks them: line
/// breaks become spaces, any other hidden character refuses them.
pub fn ask_body(words: &Words) -> Result<Value, SkinsProblem> {
    if words.text.len() > WORDS_CHARS * 6 {
        return Err(SkinsProblem::Invalid);
    }
    let text: String = words
        .text
        .chars()
        .map(|c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();
    if text
        .chars()
        .any(|c| c.is_control() || crate::skins::is_hidden_mark(c))
    {
        return Err(SkinsProblem::Invalid);
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars = text.chars().count();
    let colors_fine = words.colors.len() <= 3
        && words.colors.iter().all(|c| COLORS.contains(&c.as_str()))
        && words
            .colors
            .iter()
            .enumerate()
            .all(|(i, c)| !words.colors[..i].contains(c));
    let arms = if words.kind == "cape" && words.arms.is_empty() {
        "classic"
    } else {
        words.arms.as_str()
    };
    if chars == 0
        || chars > WORDS_CHARS
        || !KINDS.contains(&words.kind.as_str())
        || !(words.style.is_empty() || STYLES.contains(&words.style.as_str()))
        || !matches!(arms, "classic" | "slim")
        || !matches!(words.freedom.as_str(), "close" | "bold")
        || !colors_fine
    {
        return Err(SkinsProblem::Invalid);
    }
    Ok(json!({
        "text": text,
        "kind": words.kind,
        "style": words.style,
        "arms": arms,
        "freedom": words.freedom,
        "colors": words.colors,
    }))
}

/// An ask's ID as the service gives them: 32 hex digits, all that ever goes
/// into the address.
pub fn is_ask_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether words are taken now and from this account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateState {
    /// The owner turned it on.
    pub available: bool,
    /// Not a new account (a day old, or its email confirmed).
    pub allowed: bool,
    /// Asks left today, of `day`.
    pub left: u32,
    pub day: u32,
    /// The account's ask being made now, to follow after a restart.
    pub waiting: Option<String>,
    /// Kinds the service accepts (`["skin"]` on older servers).
    pub kinds: Vec<String>,
}

fn count(value: &Value) -> u32 {
    value
        .as_u64()
        .map_or(0, |n| u32::try_from(n.min(1000)).unwrap_or(0))
}

pub fn state_of(status: u16, value: &Value) -> Result<CreateState, SkinsProblem> {
    if status != 200 {
        return Err(SkinsProblem::Server);
    }
    let kinds: Vec<String> = match value["kinds"].as_array() {
        Some(list) => {
            let valid: Vec<String> = list
                .iter()
                .filter_map(|v| v.as_str())
                .filter(|k| KINDS.contains(k))
                .map(str::to_owned)
                .collect();
            if valid.is_empty() {
                vec!["skin".into()]
            } else {
                valid
            }
        }
        None => vec!["skin".into()],
    };
    Ok(CreateState {
        available: value["available"].as_bool().unwrap_or(false),
        allowed: value["allowed"].as_bool().unwrap_or(false),
        left: count(&value["left"]),
        day: count(&value["day"]),
        waiting: value["waiting"]
            .as_str()
            .filter(|id| is_ask_id(id))
            .map(str::to_owned),
        kinds,
    })
}

/// What came of asking: the ask to follow, or why not now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Asked {
    Asked {
        id: String,
        left: u32,
    },
    /// unavailable, new_account, limit (the day's), rate_limited (an hour's),
    /// waiting (one is being made), busy.
    Refused {
        reason: &'static str,
    },
}

pub fn asked_of(status: u16, value: &Value) -> Result<Asked, SkinsProblem> {
    let word = value["error"].as_str().unwrap_or("");
    Ok(match (status, word) {
        (200, _) => match value["id"].as_str().filter(|id| is_ask_id(id)) {
            Some(id) => Asked::Asked {
                id: id.to_owned(),
                left: count(&value["left"]),
            },
            None => return Err(SkinsProblem::Server),
        },
        (503, "unavailable") => Asked::Refused {
            reason: "unavailable",
        },
        (503, _) => Asked::Refused { reason: "busy" },
        (403, "new_account") => Asked::Refused {
            reason: "new_account",
        },
        (429, "limit") => Asked::Refused { reason: "limit" },
        (429, _) => Asked::Refused {
            reason: "rate_limited",
        },
        (409, "waiting") => Asked::Refused { reason: "waiting" },
        (400, _) => return Err(SkinsProblem::Invalid),
        _ => return Err(SkinsProblem::Server),
    })
}

/// A variant the model made, checked again here, with its title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe: Option<Recipe>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cape: Option<cape::Recipe>,
    pub title: String,
}

/// Where an ask is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Outcome {
    Waiting,
    Done {
        kind: String,
        skins: Vec<Made>,
    },
    /// refused (the words were not taken), failed (on our side, the day's
    /// count given back), gone (too old, or not the account's).
    Failed {
        reason: &'static str,
    },
}

pub fn outcome_of(status: u16, value: &Value) -> Result<Outcome, SkinsProblem> {
    match status {
        200 => {}
        404 => return Ok(Outcome::Failed { reason: "gone" }),
        _ => return Err(SkinsProblem::Server),
    }
    Ok(match value["state"].as_str() {
        Some("waiting") => Outcome::Waiting,
        Some("done") => {
            let kind = value["kind"]
                .as_str()
                .filter(|k| KINDS.contains(k))
                .unwrap_or("skin")
                .to_owned();
            let mut skins: Vec<Made> = Vec::new();
            let mut seen_capes: Vec<String> = Vec::new();
            for one in value["skins"]
                .as_array()
                .into_iter()
                .flatten()
                .take(VARIANTS * 2)
            {
                if skins.len() == VARIANTS {
                    break;
                }
                let raw = one["title"].as_str().unwrap_or("");
                let raw = if raw.len() > TITLE_MAX_BYTES { "" } else { raw };
                match kind.as_str() {
                    "cape" => {
                        let Ok(c) = serde_json::from_value::<cape::Recipe>(one["cape"].clone())
                        else {
                            continue;
                        };
                        let Ok(checked) = c.check() else {
                            continue;
                        };
                        let look = checked.look();
                        if seen_capes.contains(&look) {
                            continue;
                        }
                        seen_capes.push(look);
                        skins.push(Made {
                            title: title(raw),
                            recipe: None,
                            cape: Some(c),
                        });
                    }
                    "set" => {
                        let Ok(r) = serde_json::from_value::<Recipe>(one["recipe"].clone()) else {
                            continue;
                        };
                        let Ok(c) = serde_json::from_value::<cape::Recipe>(one["cape"].clone())
                        else {
                            continue;
                        };
                        let Ok(checked) = c.check() else {
                            continue;
                        };
                        if r.check().is_err() {
                            continue;
                        }
                        let look = checked.look();
                        if skins
                            .iter()
                            // The same pair again; one skin with another cape is new.
                            .any(|m| {
                                m.recipe.as_ref() == Some(&r)
                                    && m.cape
                                        .as_ref()
                                        .and_then(|c| c.check().ok())
                                        .is_some_and(|c| c.look() == look)
                            })
                        {
                            continue;
                        }
                        skins.push(Made {
                            title: title(raw),
                            recipe: Some(r),
                            cape: Some(c),
                        });
                    }
                    _ => {
                        let Ok(recipe) = serde_json::from_value::<Recipe>(one["recipe"].clone())
                        else {
                            continue;
                        };
                        if recipe.check().is_err()
                            || skins.iter().any(|m| m.recipe.as_ref() == Some(&recipe))
                        {
                            continue;
                        }
                        skins.push(Made {
                            title: title(raw),
                            recipe: Some(recipe),
                            cape: None,
                        });
                    }
                }
            }
            if skins.is_empty() {
                Outcome::Failed { reason: "failed" }
            } else {
                Outcome::Done { kind, skins }
            }
        }
        Some("failed") if value["error"] == "refused" => Outcome::Failed { reason: "refused" },
        Some("failed") => Outcome::Failed { reason: "failed" },
        _ => return Err(SkinsProblem::Server),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "By parts" shows a cape's parts by name, so each has one in the catalog.
    #[test]
    fn every_part_of_a_cape_has_a_name() {
        use skin_recipe::cape;
        let text = include_str!("../../src/locales/messages/en.json");
        let all: serde_json::Value = serde_json::from_str(text).unwrap();
        let names = &all["ui"]["accounts"]["skins"]["create"]["capeNames"];
        let check = |kind: &str, parts: &[&str]| {
            for part in parts {
                assert!(names[kind][part].is_string(), "{kind} {part}");
            }
        };
        check("background", &cape::BACKGROUNDS);
        check("shape", &cape::SHAPES);
        check("shape", &["none"]);
        check("border", &cape::BORDERS);
        // A large emblem has its small one's name.
        let emblems: Vec<&str> = cape::emblems()
            .map(|e| e.trim_end_matches("_big"))
            .collect();
        check("emblem", &emblems);
    }

    #[test]
    fn a_recipe_is_drawn_only_when_it_passes() {
        let r = make::random(1);
        let drawn = draw(&r).unwrap();
        assert!(drawn.preview.starts_with("data:image/png;base64,"));
        let mut bad = r.clone();
        bad.colors.hair = "red".into();
        assert_eq!(draw(&bad), Err(SkinsProblem::Invalid));
        let mut bad = r;
        bad.hair = "wig".into();
        assert_eq!(draw(&bad), Err(SkinsProblem::Invalid));
    }

    #[test]
    fn every_choice_of_a_part_is_offered() {
        let r = make::random(2);
        let hair = choices(&r, "hair").unwrap();
        assert_eq!(hair.len(), skin_recipe::skin::HAIRS.len());
        assert!(hair.iter().filter(|c| c.preview.is_some()).count() > 10);
        assert!(hair.iter().all(|c| c.tile.is_none()) || r.headwear != "none");
        let mut hat = r.clone();
        hat.headwear = "cap".into();
        if hat.check().is_ok() {
            let hair = choices(&hat, "hair").unwrap();
            assert!(hair.iter().any(|c| c.tile.is_some() && c.tile != c.preview));
        }
        assert_eq!(choices(&r, "colors"), Err(SkinsProblem::Invalid));
        assert_eq!(choices(&r, "../hair"), Err(SkinsProblem::Invalid));
    }

    #[test]
    fn a_drawn_skin_is_an_upload_like_any_other() {
        let (imported, slim) = picked(&make::random(3), &Finish::default()).unwrap();
        assert_eq!((imported.shape.width, imported.shape.height), (64, 64));
        assert_eq!(slim, make::random(3).arms == "slim");
        assert!(imported.frame_ms.is_empty());
    }

    #[test]
    fn a_skin_is_drawn_large_and_moving_as_picked() {
        let finish = |size: u16, animation: &str| Finish {
            size,
            animation: animation.into(),
        };
        let (imported, _) = picked(&make::random(5), &finish(256, "blink")).unwrap();
        assert_eq!(
            (
                imported.shape.width,
                imported.shape.height,
                imported.shape.frames
            ),
            (256, 512, 2)
        );
        assert_eq!(imported.frame_ms, vec![2600, 140]);
        assert_eq!(skin_recipe::glow::find(&imported.png), Ok(None));
        // Glowing eyes travel in the file, a level per pixel of the strip.
        let (imported, _) = picked(&make::random(5), &finish(128, "glow")).unwrap();
        let mask = skin_recipe::glow::mask_of(&imported.png, 128 * 128 * 8)
            .unwrap()
            .expect("a mask");
        assert_eq!(mask.iter().copied().max(), Some(15));
        let shown = finished(&make::random(5), &finish(128, "glow")).unwrap();
        assert_eq!(
            (shown.size, shown.frames, shown.frame_ms.len()),
            (128, 8, 8)
        );
        assert!(shown.preview.starts_with("data:image/png;base64,"));
        // Only our sizes and our animations.
        for (size, animation) in [
            (512, "none"),
            (96, "none"),
            (0, "none"),
            (64, "dance"),
            (64, ""),
        ] {
            assert_eq!(
                finished(&make::random(5), &finish(size, animation)),
                Err(SkinsProblem::Invalid)
            );
        }
        let junk: Result<Finish, _> =
            serde_json::from_value(json!({ "size": 64, "animation": "none", "more": 1 }));
        assert!(junk.is_err());
        let junk: Result<Finish, _> =
            serde_json::from_value(json!({ "size": 70000, "animation": "none" }));
        assert!(junk.is_err());
    }

    #[test]
    fn random_gives_four_different_ones() {
        let four = random(7);
        assert_eq!(four.len(), VARIANTS);
        assert!(four.iter().all(|r| r.check().is_ok()));
        for (i, a) in four.iter().enumerate() {
            assert!(four[i + 1..].iter().all(|b| b != a));
        }
    }

    #[test]
    fn a_title_is_plain_and_short() {
        assert_eq!(title("  Рыцарь\u{202e}  в\nброне "), "Рыцарь в броне");
        assert_eq!(title(&"я".repeat(80)).chars().count(), TITLE_CHARS);
        assert_eq!(title("\u{200b}\u{2066}"), "");
    }

    fn words(text: &str) -> Words {
        Words {
            text: text.into(),
            kind: "skin".into(),
            style: "mages".into(),
            arms: "slim".into(),
            freedom: "close".into(),
            colors: vec!["purple".into(), "black".into()],
        }
    }

    #[test]
    fn words_are_checked_before_they_leave() {
        let body = ask_body(&words("  огненный\nмаг   в плаще ")).unwrap();
        assert_eq!(body["text"], "огненный маг в плаще");
        assert_eq!(body["kind"], "skin");
        assert!(ask_body(&words(&"я".repeat(200))).is_ok());
        for junk in [
            String::new(),
            "   ".into(),
            "я".repeat(201),
            "x".repeat(5000),
            "a\u{0}b".into(),
            "a\u{202E}b".into(),
            "a\u{200B}b".into(),
        ] {
            assert_eq!(
                ask_body(&words(&junk)),
                Err(SkinsProblem::Invalid),
                "{junk:?}"
            );
        }
        let fine = words("a knight");
        for change in [
            |w: &mut Words| w.kind = "elytra".into(),
            |w: &mut Words| w.style = "Mages".into(),
            |w: &mut Words| w.arms = "wide".into(),
            |w: &mut Words| w.freedom = "any".into(),
            |w: &mut Words| w.colors = vec!["#ff0000".into()],
            |w: &mut Words| w.colors = vec!["red".into(), "red".into()],
            |w: &mut Words| {
                w.colors = vec!["red".into(), "blue".into(), "pink".into(), "grey".into()]
            },
        ] {
            let mut w = fine.clone();
            change(&mut w);
            assert_eq!(ask_body(&w), Err(SkinsProblem::Invalid), "{w:?}");
        }
        let cape_words = serde_json::from_value::<Words>(serde_json::json!({
            "text": "starlight cape", "freedom": "close", "kind": "cape"
        }))
        .unwrap();
        let cape_body = ask_body(&cape_words).unwrap();
        assert_eq!(cape_body["kind"], "cape");
        assert_eq!(cape_body["arms"], "classic");
        let unknown = serde_json::from_value::<Words>(serde_json::json!({
            "text": "x", "arms": "slim", "freedom": "close", "extra": 1
        }));
        assert!(unknown.is_err());
    }

    #[test]
    fn the_service_answers_are_read_with_care() {
        let id = "ab".repeat(16);
        assert_eq!(
            state_of(
                200,
                &json!({ "available": true, "allowed": true, "left": 19, "day": 20, "waiting": id })
            ),
            Ok(CreateState {
                available: true,
                allowed: true,
                left: 19,
                day: 20,
                waiting: Some(id.clone()),
                kinds: vec!["skin".into()],
            })
        );
        let with_kinds = state_of(
            200,
            &json!({ "available": true, "allowed": true, "left": 5, "day": 20, "kinds": ["skin", "cape", "set", "bogus"] }),
        )
        .unwrap();
        assert_eq!(with_kinds.kinds, vec!["skin", "cape", "set"]);
        let junk = state_of(
            200,
            &json!({ "available": "yes", "left": -5, "waiting": "../x" }),
        )
        .unwrap();
        assert!(!junk.available && junk.left == 0 && junk.waiting.is_none());
        assert_eq!(state_of(500, &json!({})), Err(SkinsProblem::Server));

        assert_eq!(
            asked_of(200, &json!({ "id": id, "left": 3 })),
            Ok(Asked::Asked {
                id: id.clone(),
                left: 3
            })
        );
        assert_eq!(
            asked_of(200, &json!({ "id": "../../v1/me" })),
            Err(SkinsProblem::Server)
        );
        for (status, word, reason) in [
            (503, "unavailable", "unavailable"),
            (503, "busy", "busy"),
            (403, "new_account", "new_account"),
            (429, "limit", "limit"),
            (429, "rate_limited", "rate_limited"),
            (409, "waiting", "waiting"),
        ] {
            assert_eq!(
                asked_of(status, &json!({ "error": word })),
                Ok(Asked::Refused { reason })
            );
        }
        assert_eq!(
            asked_of(400, &json!({ "error": "invalid" })),
            Err(SkinsProblem::Invalid)
        );
    }

    #[test]
    fn made_skins_are_checked_again_and_their_titles_plain() {
        let good = |seed| serde_json::to_value(make::random(seed)).unwrap();
        let mut bad = good(3);
        bad["hair"] = json!("<script>");
        let answer = json!({ "state": "done", "skins": [
            { "recipe": good(1), "title": "Маг\u{202E}  огня\nи льда" },
            { "recipe": good(1), "title": "the same again" },
            { "recipe": bad, "title": "bad" },
            { "recipe": "junk" },
            { "recipe": good(2), "title": "x".repeat(2000) },
            { "recipe": good(4), "title": "я".repeat(40) },
            { "recipe": good(5) },
            { "recipe": good(6), "title": "fifth" },
        ]});
        let Outcome::Done { kind, skins } = outcome_of(200, &answer).unwrap() else {
            panic!("done");
        };
        assert_eq!(kind, "skin");
        assert_eq!(skins.len(), 4);
        assert_eq!(skins[0].title, "Маг огня и льда");
        assert_eq!(skins[1].title, "");
        assert_eq!(skins[2].title.chars().count(), 32);
        assert_eq!(skins[3].title, "");
        assert_eq!(
            outcome_of(
                200,
                &json!({ "state": "done", "skins": [{ "recipe": bad }] })
            ),
            Ok(Outcome::Failed { reason: "failed" })
        );
        assert_eq!(
            outcome_of(200, &json!({ "state": "waiting" })),
            Ok(Outcome::Waiting)
        );
        assert_eq!(
            outcome_of(200, &json!({ "state": "failed", "error": "refused" })),
            Ok(Outcome::Failed { reason: "refused" })
        );
        assert_eq!(
            outcome_of(200, &json!({ "state": "failed", "error": "<b>" })),
            Ok(Outcome::Failed { reason: "failed" })
        );
        assert_eq!(
            outcome_of(404, &json!({})),
            Ok(Outcome::Failed { reason: "gone" })
        );
        assert_eq!(
            outcome_of(200, &json!({ "state": "odd" })),
            Err(SkinsProblem::Server)
        );
    }

    #[test]
    fn capes_and_sets_draw_check_and_parse_cleanly() {
        let capes = cape_random(13);
        assert_eq!(capes.len(), VARIANTS);
        let drawn = cape_draw(
            &capes[0],
            Some(&CapeFinish {
                size: 128,
                animation: "twinkle".into(),
            }),
        )
        .unwrap();
        assert_eq!(drawn.size, 128);
        assert!(drawn.frames > 1);
        assert_eq!(drawn.frame_ms.len(), drawn.frames as usize);
        assert!(drawn.preview.starts_with("data:image/png;base64,"));

        let (imported, effective, size) = cape_picked(
            &capes[0],
            Some(&CapeFinish {
                size: 128,
                animation: "twinkle".into(),
            }),
        )
        .unwrap();
        assert_eq!(size, 128);
        assert_eq!(imported.shape.width, 128);
        assert_eq!(imported.shape.frames, drawn.frames);
        let own = OwnRecipe::of_cape(effective, size);
        let own_json = serde_json::to_value(&own).unwrap();
        assert_eq!(OwnRecipe::checked(own_json), Some(own));

        let skin = make::random(17);
        let matched = cape_for_skin(&skin, 19).unwrap();
        let set_answer = json!({
            "state": "done",
            "kind": "set",
            "skins": [{ "title": "Star Knight", "recipe": skin, "cape": matched }]
        });
        let Outcome::Done { kind, skins } = outcome_of(200, &set_answer).unwrap() else {
            panic!("expected set done");
        };
        assert_eq!(kind, "set");
        assert_eq!(skins.len(), 1);
        assert!(skins[0].recipe.is_some() && skins[0].cape.is_some());

        let choices = cape_choices(&capes[0], "border").unwrap();
        assert_eq!(choices.len(), cape::BORDERS.len());
        // What a tile shows is what picking it gives, a new layer's colour too.
        let mut plain = capes[0].clone();
        plain.layers.clear();
        "solid".clone_into(&mut plain.background);
        plain.main.clone_into(&mut plain.second);
        let mut offered = 0;
        for choice in cape_choices(&plain, "layer0").unwrap() {
            assert_eq!(choice.preview.is_some(), choice.recipe.is_some());
            let (Some(preview), Some(recipe)) = (choice.preview, choice.recipe) else {
                continue;
            };
            let drawn = cape_draw(&recipe, Some(&CapeFinish::default())).unwrap();
            assert_eq!(drawn.preview, preview);
            if let Some(layer) = recipe.layers.first() {
                assert_ne!(layer.color, plain.main);
                offered += 1;
            }
        }
        assert!(offered > 0);
    }
}
