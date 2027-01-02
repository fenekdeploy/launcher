//! Tips on a phone's start screen: one line under "Starting the game…" that names a
//! feature of the launcher's own controls over the game, the ones about this phone first.
//! The words are the catalogs' (`phoneTips.*`); which tips show, and in what order, is the
//! list `tips` of the signed kind `phone-pace`. What only the game screen can see (the
//! gyroscope, a gamepad, the screen's rates) and how often a tip was shown is
//! `StartTips.kt`'s.
use serde::Serialize;

use i18n_fmt::Arg;

use crate::{i18n, smooth::Tier};

/// Every tip, in the built-in order (`PACE_TIPS` on the update server).
pub const TIPS: [&str; 12] = [
    "slowStart",
    "slowGame",
    "fastScreen",
    "gyro",
    "gamepad",
    "mods",
    "friends",
    "layout",
    "bedrock",
    "stack",
    "scroll",
    "fps",
];
/// More mods with buttons than this, and the rest wait under "Mods" (`TouchControls.kt`).
const MODS_ON_SCREEN: usize = 2;

/// A tip for the game screen, in the launcher's language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tip {
    pub id: &'static str,
    pub text: String,
}

/// What the core knows of the game that starts.
#[derive(Debug, Clone, Copy)]
pub struct Game {
    pub tier: Tier,
    /// Its mods with touch buttons.
    pub mods: usize,
    /// Whether friends can be invited to its worlds.
    pub hosts: bool,
}

/// The tips for a game that starts now.
pub fn for_launch(language: &str, game: Game) -> Vec<Tip> {
    let data = crate::signed_data::current(crate::signed_data::PHONE_PACE);
    ids_in(data.as_deref())
        .into_iter()
        .filter(|id| fits(id, game))
        .map(|id| Tip {
            id,
            text: text(language, id),
        })
        .filter(|tip| !tip.text.is_empty())
        .collect()
}

/// The tips `data`'s `tips` names, in its order; without that list, all of them. Unknown and
/// repeated names are passed over, so an empty list turns the tips off.
fn ids_in(data: Option<&serde_json::Value>) -> Vec<&'static str> {
    let Some(list) = data
        .and_then(|d| d.get("tips"))
        .and_then(serde_json::Value::as_array)
    else {
        return TIPS.to_vec();
    };
    let mut ids = Vec::new();
    for name in list.iter().take(64).filter_map(serde_json::Value::as_str) {
        if let Some(id) = TIPS.iter().find(|id| **id == name)
            && !ids.contains(id)
        {
            ids.push(*id);
        }
    }
    ids
}

fn fits(id: &str, game: Game) -> bool {
    match id {
        "slowStart" | "slowGame" => game.tier == Tier::Light,
        // A strong phone's screen is at its highest rate by itself.
        "fastScreen" => game.tier != Tier::Strong,
        "mods" => game.mods > MODS_ON_SCREEN,
        "friends" => game.hosts,
        _ => true,
    }
}

/// The tip's words with the buttons' names as the game screen shows them. The screen's rate
/// stays `{hz}`: the game screen fills it.
fn text(language: &str, id: &str) -> String {
    let word = |key: &str| Arg::Text(i18n::t(language, key));
    i18n::fmt(
        language,
        &format!("phoneTips.{id}"),
        &[
            ("controls", word("phoneControls.controls")),
            ("layout", word("phoneControls.edit")),
            ("invite", word("phoneControls.invite")),
            ("shift", word("phoneControls.shiftClick")),
            ("gyro", word("phoneControls.gyro")),
            ("mods", word("phoneControls.mods")),
            ("gamepad", word("phoneGamepad.title")),
            ("rate", word("phoneSettings.screenRate")),
            ("max", word("phoneSettings.screenRateMax")),
            ("fps", word("phoneSettings.showFps")),
            ("layouts", word("phoneEditor.layouts")),
            ("bedrock", word("phoneEditor.presetBedrock")),
            ("hz", Arg::Text("{hz}")),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WEAK: Game = Game {
        tier: Tier::Light,
        mods: 3,
        hosts: true,
    };

    #[test]
    fn a_phone_gets_the_tips_that_fit_it() {
        let ids = |game| {
            for_launch("en", game)
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(WEAK), TIPS);
        let strong = ids(Game {
            tier: Tier::Strong,
            mods: 2,
            hosts: false,
        });
        for id in ["slowStart", "slowGame", "fastScreen", "mods", "friends"] {
            assert!(!strong.contains(&id), "{id}");
        }
        assert!(strong.contains(&"gyro"));
    }

    #[test]
    fn the_servers_list_orders_the_tips_and_junk_is_passed_over() {
        assert_eq!(ids_in(None), TIPS);
        assert_eq!(ids_in(Some(&json!({"rules": []}))), TIPS);
        assert_eq!(ids_in(Some(&json!({"tips": "fps"}))), TIPS);
        assert_eq!(
            ids_in(Some(&json!({"tips": ["fps", 7, "fps", "../x", "gyro"]}))),
            ["fps", "gyro"]
        );
        assert!(ids_in(Some(&json!({"tips": []}))).is_empty());
    }

    #[test]
    fn every_tip_reads_whole_in_every_language() {
        for language in i18n::TAGS {
            for id in TIPS {
                let text = text(language, id);
                assert!(
                    (1..=256).contains(&text.chars().count()),
                    "{language} {id}: {text}"
                );
                assert_eq!(text.contains("{hz}"), id == "fastScreen", "{language} {id}");
                assert!(!text.replace("{hz}", "").contains(['{', '}']), "{text}");
            }
        }
        assert_eq!(
            text("en", "layout"),
            "You can move and resize the touch buttons. Pause and tap Fenek’s “Layout” button."
        );
    }
}
