//! The player's own invite link: `fenek.to/i/<code>`, the messengers it goes
//! through, and the question a guest who came by one answers.
//!
//! Which messengers are offered is the server's list (`invite` of the signed kind
//! `external-links`), by the country of the player's address, else by the launcher's
//! language: people in one country write in VK, in another in LINE. What each one is, and
//! the only address it opens, stays here.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Runtime};

use super::{Friends, FriendsProblem};

/// Where an invite leads: the site, which shows the page in the visitor's language.
const LINK: &str = "https://fenek.to/i/";
const LEN: usize = 8;
/// The symbols of a code (`services/friends`): no 0/o, 1/i/l.
const SYMBOLS: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
/// The longest message to a friend; the catalogs' are a few times shorter.
const MAX_TEXT: usize = 1000;
/// Messengers shown at most.
const SHOWN: usize = 3;

/// A messenger an invite goes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Vk,
    Telegram,
    Whatsapp,
    Line,
    // These have no page that opens with a message written: the interface copies the
    // invite and says to paste it.
    Viber,
    Messenger,
    Kakaotalk,
    Zalo,
    Wechat,
    Qq,
}

impl Place {
    /// The messenger's own page with the invite written in it.
    fn url(self, link: &str, text: &str) -> Option<url::Url> {
        // The words without the link, for a messenger that shows it by itself.
        let words = text.replace(link, "");
        let words = words.trim().trim_end_matches(':').trim_end();
        let (page, query): (&str, &[(&str, &str)]) = match self {
            Self::Vk => ("https://vk.com/share.php", &[("url", link)]),
            Self::Telegram => ("https://t.me/share/url", &[("url", link), ("text", words)]),
            Self::Whatsapp => ("https://wa.me/", &[("text", text)]),
            Self::Line => ("https://line.me/R/share", &[("text", text)]),
            _ => return None,
        };
        url::Url::parse_with_params(page, query).ok()
    }
}

/// The invite as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub code: String,
    pub link: String,
    /// How often its page opened, and how many who came by it are friends now.
    pub opened: u32,
    pub joined: u32,
    /// How many of them count for the rewards so far.
    pub played: u32,
    /// Who came by it, the newest first.
    pub guests: Vec<Guest>,
    /// The achievements they bring, and how many friends each takes.
    pub rewards: Vec<Reward>,
    pub places: Vec<Offer>,
}

/// A friend who came by the link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guest {
    pub nick: String,
    pub state: GuestState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuestState {
    /// Played, and counts for the rewards.
    Counted,
    /// Has not played yet.
    Waits,
    /// Was not new to Fenek.
    Known,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reward {
    pub id: String,
    pub need: u64,
}

/// Guests read from the service's answer at most, and a nick's longest.
const MAX_GUESTS: usize = 200;
const MAX_NICK: usize = 32;

fn guests_in(answer: &Value) -> Vec<Guest> {
    let list = answer["guests"].as_array().into_iter().flatten();
    list.take(MAX_GUESTS)
        .filter_map(|guest| serde_json::from_value::<Guest>(guest.clone()).ok())
        .filter(|guest| {
            (1..=MAX_NICK).contains(&guest.nick.chars().count())
                && !guest.nick.chars().any(char::is_control)
        })
        .collect()
}

/// The achievements for invited friends, as the book in use has them.
fn rewards() -> Vec<Reward> {
    let book = crate::achievements::book::current();
    book.items()
        .filter(|item| matches!(item.rule, crate::achievements::book::Rule::Invites(_)))
        .map(|item| Reward {
            id: item.id.clone(),
            need: item.rule.need().1,
        })
        .collect()
}

/// One messenger of the invite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub place: Place,
    /// It opens with the message written; else the invite is copied to paste there.
    pub opens: bool,
}

/// Who invites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    pub id: String,
    pub nick: String,
    /// They are friends already.
    pub friends: bool,
}

/// A code as it is kept: lower case; none when it cannot be one.
pub fn read_code(text: &str) -> Option<String> {
    let code = text.to_ascii_lowercase();
    (code.len() == LEN && code.bytes().all(|b| SYMBOLS.contains(&b))).then_some(code)
}

/// The messengers of `data` for a player there, the first that is known: the country's,
/// the language's, the default ones. A name this launcher does not know is left out.
fn places_in(data: Option<&Value>, country: Option<&str>, language: &str) -> Vec<Place> {
    let read = |list: &Value| -> Vec<Place> {
        let mut places = Vec::new();
        for name in list.as_array().into_iter().flatten().take(16) {
            if let Ok(place) = serde_json::from_value::<Place>(name.clone())
                && !places.contains(&place)
                && places.len() < SHOWN
            {
                places.push(place);
            }
        }
        places
    };
    let lists = data.map_or(&Value::Null, |d| &d["invite"]);
    let first = language.split('-').next().unwrap_or_default();
    [
        country.map(|c| &lists["countries"][c]),
        Some(&lists["languages"][language]),
        Some(&lists["languages"][first]),
        Some(&lists["default"]),
    ]
    .into_iter()
    .flatten()
    .map(read)
    .find(|places| !places.is_empty())
    .unwrap_or_else(|| vec![Place::Whatsapp, Place::Telegram, Place::Messenger])
}

fn invite_of(answer: &Value, places: Vec<Place>) -> Option<Invite> {
    let code = read_code(answer["code"].as_str()?)?;
    let count = |name: &str| {
        answer[name]
            .as_u64()
            .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
    };
    Some(Invite {
        link: format!("{LINK}{code}"),
        opened: count("opened"),
        joined: count("joined"),
        played: count("played"),
        guests: guests_in(answer),
        rewards: rewards(),
        places: places
            .into_iter()
            .map(|place| Offer {
                place,
                opens: place.url(LINK, "").is_some(),
            })
            .collect(),
        code,
    })
}

/// Opens `place` with the message, or a phone's share sheet when none is named. The
/// message holds the code's own link and no other.
pub fn send<R: Runtime>(
    app: &AppHandle<R>,
    code: &str,
    text: &str,
    place: Option<Place>,
) -> Result<(), FriendsProblem> {
    let link = checked(code, text)?;
    match place {
        Some(place) => {
            use tauri_plugin_opener::OpenerExt;
            let url = place.url(&link, text).ok_or(FriendsProblem::Invalid)?;
            app.opener()
                .open_url(url.as_str(), None::<&str>)
                .map_err(|_| FriendsProblem::Server)
        }
        #[cfg(target_os = "android")]
        None => crate::file_dialog::share_text(text).map_err(|_| FriendsProblem::Server),
        #[cfg(not(target_os = "android"))]
        None => Err(FriendsProblem::Invalid),
    }
}

/// The code's link, when `text` is a message with it.
fn checked(code: &str, text: &str) -> Result<String, FriendsProblem> {
    let code = read_code(code).ok_or(FriendsProblem::Invalid)?;
    let link = format!("{LINK}{code}");
    let one = text.matches("://").count() == 1 && text.contains(&link);
    if text.len() > MAX_TEXT || !one || text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(FriendsProblem::Invalid);
    }
    Ok(link)
}

impl Friends {
    pub async fn invite<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        renew: bool,
        language: &str,
    ) -> Result<Invite, FriendsProblem> {
        let (method, path) = if renew {
            (reqwest::Method::POST, "/v1/invite/renew")
        } else {
            (reqwest::Method::GET, "/v1/invite")
        };
        let answer = self.call(app, method, path, None).await?;
        let data = crate::signed_data::current(crate::signed_data::EXTERNAL_LINKS);
        let country = crate::public_mirror::shared().country();
        let places = places_in(data.as_deref(), country.as_deref(), language);
        invite_of(&answer, places).ok_or(FriendsProblem::Server)
    }

    pub async fn invite_look<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
    ) -> Result<Host, FriendsProblem> {
        let code = read_code(code).ok_or(FriendsProblem::NoSuchInvite)?;
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                "/v1/invites/look",
                Some(json!({ "code": code })),
            )
            .await?;
        serde_json::from_value(answer).map_err(|_| FriendsProblem::Server)
    }

    pub async fn invite_join<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
    ) -> Result<(), FriendsProblem> {
        let code = read_code(code).ok_or(FriendsProblem::NoSuchInvite)?;
        self.call(
            app,
            reqwest::Method::POST,
            "/v1/invites/join",
            Some(json!({ "code": code })),
        )
        .await?;
        let _ = self.refresh(app).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "k7qm3xrp";

    #[test]
    fn a_countrys_messengers_come_first() {
        let data = json!({ "invite": {
            "default": ["whatsapp"],
            "languages": { "ru": ["telegram"], "zh-Hans": ["wechat"] },
            "countries": { "RU": ["vk", "telegram", "vk", "smoke-signals", "whatsapp", "line"], "XX": [] },
        }});
        let at = |country: Option<&str>, language: &str| places_in(Some(&data), country, language);
        assert_eq!(
            at(Some("RU"), "en"),
            [Place::Vk, Place::Telegram, Place::Whatsapp]
        );
        assert_eq!(at(Some("KZ"), "ru"), [Place::Telegram]);
        assert_eq!(at(None, "zh-Hans"), [Place::Wechat]);
        assert_eq!(at(None, "ru-RU"), [Place::Telegram]);
        assert_eq!(at(Some("XX"), "fr"), [Place::Whatsapp]);
        for junk in [None, Some(json!({ "invite": 7 })), Some(json!([]))] {
            assert_eq!(places_in(junk.as_ref(), Some("RU"), "ru").len(), 3);
        }
    }

    #[test]
    fn a_messenger_opens_only_its_own_page() {
        let link = format!("{LINK}{CODE}");
        let text = format!("Let's play & build? 100% #1: {link}");
        assert_eq!(checked(CODE, &text).as_deref(), Ok(link.as_str()));
        for (place, host) in [
            (Place::Vk, "vk.com"),
            (Place::Telegram, "t.me"),
            (Place::Whatsapp, "wa.me"),
            (Place::Line, "line.me"),
        ] {
            let url = place.url(&link, &text).unwrap();
            assert_eq!((url.scheme(), url.host_str()), ("https", Some(host)));
            assert_eq!(url.fragment(), None);
            assert!(url.query_pairs().any(|(_, value)| value.contains(&link)));
            assert!(url.query_pairs().count() <= 2);
        }
        let telegram = Place::Telegram.url(&link, &text).unwrap();
        let words = telegram.query_pairs().find(|(k, _)| k == "text").unwrap().1;
        assert_eq!(words, "Let's play & build? 100% #1");
        assert_eq!(Place::Zalo.url(&link, &text), None);
    }

    #[test]
    fn a_message_holds_the_codes_link_and_no_other() {
        let link = format!("{LINK}{CODE}");
        for bad in [
            String::new(),
            "Come and play".to_owned(),
            format!("{link} https://evil.example"),
            format!("{link}\u{0}"),
            format!("{link}{}", "a".repeat(MAX_TEXT)),
        ] {
            assert_eq!(checked(CODE, &bad), Err(FriendsProblem::Invalid), "{bad}");
        }
        assert!(checked("../../x", &link).is_err());
    }

    #[test]
    fn reads_the_services_answer() {
        let places = vec![Place::Whatsapp, Place::Viber];
        let invite = invite_of(&json!({ "code": CODE, "opened": 5, "joined": 2 }), places).unwrap();
        assert_eq!(invite.link, "https://fenek.to/i/k7qm3xrp");
        assert_eq!((invite.opened, invite.joined), (5, 2));
        assert_eq!(
            invite.places.iter().map(|o| o.opens).collect::<Vec<_>>(),
            [true, false]
        );
        for junk in [
            json!({}),
            json!({ "code": "https://evil.example" }),
            json!(7),
        ] {
            assert_eq!(invite_of(&junk, Vec::new()), None);
        }
    }

    #[test]
    fn guests_are_read_one_by_one() {
        let answer = json!({ "code": CODE, "played": 1, "guests": [
            { "nick": "Alex", "state": "counted" },
            { "nick": "Steve", "state": "waits" },
            { "nick": "Kira", "state": "known" },
            { "nick": "Eve", "state": "banned" },
            { "nick": "", "state": "waits" },
            { "nick": "a\u{7}b", "state": "waits" },
            { "nick": "x".repeat(33), "state": "waits" },
            { "nick": 5, "state": "waits" },
            "junk",
        ] });
        let invite = invite_of(&answer, Vec::new()).unwrap();
        assert_eq!(invite.played, 1);
        let states: Vec<_> = invite
            .guests
            .iter()
            .map(|g| (g.nick.as_str(), g.state))
            .collect();
        assert_eq!(
            states,
            [
                ("Alex", GuestState::Counted),
                ("Steve", GuestState::Waits),
                ("Kira", GuestState::Known),
            ]
        );
        let needs: Vec<_> = invite.rewards.iter().map(|r| r.need).collect();
        assert_eq!(needs, [1, 3, 5]);
        let many =
            json!({ "code": CODE, "guests": vec![json!({ "nick": "A", "state": "waits" }); 500] });
        assert_eq!(
            invite_of(&many, Vec::new()).unwrap().guests.len(),
            MAX_GUESTS
        );
        assert!(
            invite_of(&json!({ "code": CODE, "guests": "x" }), Vec::new())
                .unwrap()
                .guests
                .is_empty()
        );
    }
}
