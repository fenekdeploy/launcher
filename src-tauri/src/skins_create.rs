//! "Create" in the wardrobe (stage 3): skins drawn from recipes on
//! this computer, by the same code the skins service draws the catalog's
//! batches with (shared/skin-recipe). "Random", "Similar" and the
//! constructor ("By parts") need no model, no account and no network; a
//! recipe the model wrote comes from the service already checked and is
//! checked again here before it is drawn. Nothing leaves this computer until
//! the player wears or keeps a skin, which is then an ordinary upload.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use skin_recipe::make;
use skin_recipe::skin::{self, Recipe, S};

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
}

/// The PNG of a recipe that passes, or why not.
pub fn png(recipe: &Recipe) -> Result<(Vec<u8>, bool), SkinsProblem> {
    let checked = recipe.check().map_err(|_| SkinsProblem::Invalid)?;
    let png = crate::skins_import::encode(S as u32, S as u32, &checked.draw())?;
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

/// The recipe a wardrobe skin was made from in "Create" (the service keeps
/// it, own_recipe.rs there): "Similar" start from it. The finish is absent
/// for 64 and still.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnRecipe {
    pub recipe: Recipe,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
}

impl OwnRecipe {
    /// The one to keep with a drawn skin: the finish only when it is not 64 and still.
    pub fn of(recipe: Recipe, finish: &Finish) -> Self {
        let plain = *finish == Finish::default();
        Self {
            recipe,
            finish: (!plain).then(|| finish.clone()),
        }
    }

    /// One the service gave back, drawn by us: none when anything is off.
    pub fn checked(value: serde_json::Value) -> Option<Self> {
        let own: Self = serde_json::from_value(value).ok()?;
        own.recipe.check().ok()?;
        if let Some(f) = &own.finish {
            f.checked().ok()?;
        }
        Some(own)
    }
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

/// What the player asks with.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Words {
    pub text: String,
    #[serde(default)]
    pub style: String,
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
    if chars == 0
        || chars > WORDS_CHARS
        || !(words.style.is_empty() || STYLES.contains(&words.style.as_str()))
        || !matches!(words.arms.as_str(), "classic" | "slim")
        || !matches!(words.freedom.as_str(), "close" | "bold")
        || !colors_fine
    {
        return Err(SkinsProblem::Invalid);
    }
    Ok(json!({
        "text": text,
        "kind": "skin",
        "style": words.style,
        "arms": words.arms,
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
    Ok(CreateState {
        available: value["available"].as_bool().unwrap_or(false),
        allowed: value["allowed"].as_bool().unwrap_or(false),
        left: count(&value["left"]),
        day: count(&value["day"]),
        waiting: value["waiting"]
            .as_str()
            .filter(|id| is_ask_id(id))
            .map(str::to_owned),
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

/// A skin the model made, checked again here, with its title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub recipe: Recipe,
    pub title: String,
}

/// Where an ask is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Outcome {
    Waiting,
    Done {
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
            let mut skins: Vec<Made> = Vec::new();
            for one in value["skins"]
                .as_array()
                .into_iter()
                .flatten()
                .take(VARIANTS * 2)
            {
                let Ok(recipe) = serde_json::from_value::<Recipe>(one["recipe"].clone()) else {
                    continue;
                };
                if recipe.check().is_err()
                    || skins.len() == VARIANTS
                    || skins.iter().any(|m| m.recipe == recipe)
                {
                    continue;
                }
                let raw = one["title"].as_str().unwrap_or("");
                let raw = if raw.len() > TITLE_MAX_BYTES { "" } else { raw };
                skins.push(Made {
                    title: title(raw),
                    recipe,
                });
            }
            if skins.is_empty() {
                Outcome::Failed { reason: "failed" }
            } else {
                Outcome::Done { skins }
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
        let unknown = serde_json::from_value::<Words>(serde_json::json!({
            "text": "x", "arms": "slim", "freedom": "close", "kind": "cape"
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
                waiting: Some(id.clone())
            })
        );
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
        let Outcome::Done { skins } = outcome_of(200, &answer).unwrap() else {
            panic!("done");
        };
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
}
