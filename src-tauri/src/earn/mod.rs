//! The creator program: Earn in the rail. Players who post videos
//! about the launcher are paid for their views, in coins.
//!
//! The launcher reads the program's rules (open to everyone yet, the price per
//! thousand views, the threshold, the coins) and, with the launcher account,
//! the player's cabinet from `earn.lapi.sh`, and joins the program when the
//! player agrees to the rules; since stage 3 it asks for a payout in a coin and
//! cancels one that waits. Everything the service answers is checked here
//! against the service's own bounds before the interface sees it; nothing is
//! kept on disk.

use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::LauncherResult;
use crate::reviews::{Accounts, Token};
use crate::state::AppState;

/// The address sign-in callbacks name: always Cloudflare's.
pub const BASE: &str = "https://earn.lapi.sh";
/// Where creators' links lead (`<GO>/r/<code>`): a name of the site, counted by earn.
pub const GO: &str = "https://go.fenek.to";
/// earn.lapi.sh on the way in use.
fn base() -> String {
    crate::routes::base(crate::routes::Service::Earn)
}
/// The answers are small: the rules and at most 200 journal lines.
const MAX_ANSWER: usize = 256 * 1024;
/// The account's export holds the whole journal.
const MAX_EXPORT: usize = 16 * 1024 * 1024;
/// A view this old is asked for again when the rail needs it.
const FRESH_FOR: Duration = Duration::from_secs(10 * 60);

/// The service's own bounds (services/earn): an answer outside them is junk.
const MICRO: i64 = 1_000_000;
const MAX_MONEY: i64 = 10_000_000 * MICRO;
const MAX_RATE: i64 = 100 * MICRO;
const MAX_THRESHOLD: i64 = 10_000 * MICRO;
const MAX_FEE: i64 = 1000 * MICRO;
const MAX_PAYOUTS: usize = 32;
const MAX_LINES: usize = 200;
const MAX_REASON_CHARS: usize = 300;
const MAX_VIDEOS: usize = 100;
const MAX_CHANNELS: usize = 10;
const MAX_TITLE_CHARS: usize = 200;
const MAX_VIEWS: i64 = 10_000_000_000_000;
/// The longest link the player may send (the service reads 500).
pub const MAX_LINK: usize = 500;
/// The platforms the program counts.
pub const PLATFORMS: [&str; 7] = [
    "youtube",
    "vk",
    "twitch",
    "telegram",
    "vkpost",
    "rutube",
    "twitchclip",
];
const VIDEO_STATES: [&str; 6] = [
    "checking", "counting", "fix", "review", "rejected", "closed",
];
const PAYOUT_STATES: [&str; 5] = ["waiting", "sending", "sent", "refused", "cancelled"];
/// Payouts a cabinet lists (the service sends 20).
const MAX_WITHDRAWALS: usize = 32;
/// The longest wallet address and memo the service takes.
pub const MAX_ADDRESS: usize = 100;
pub const MAX_MEMO: usize = 64;
/// Where anyone sees a network's transactions, as the service links them:
/// the network's name in the rules, then the address before the ID.
const EXPLORERS: [(&str, &str); 7] = [
    ("TRON", "https://tronscan.org/#/transaction/"),
    ("TON", "https://tonviewer.com/transaction/"),
    ("BNB Smart Chain", "https://bscscan.com/tx/"),
    ("Ethereum", "https://etherscan.io/tx/"),
    ("Solana", "https://solscan.io/tx/"),
    ("Bitcoin", "https://mempool.space/tx/"),
    ("Litecoin", "https://litecoinspace.org/tx/"),
];
/// Journal times between 2020 and 2100.
const FIRST_TIME: i64 = 1_577_836_800;
const LAST_TIME: i64 = 4_102_444_800;

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A request to the service: method, path, JSON body and headers; the answer's
/// status and body. Tests put a fake service here.
pub trait Transport: Send + Sync {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        headers: Vec<(&'static str, String)>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>>;
}

pub struct Http(crate::net::PublicClient);

impl Http {
    pub fn new(app_version: &str) -> LauncherResult<Self> {
        crate::net::PublicClient::new(crate::net::SourcePolicy::Earn, app_version).map(Self)
    }
}

impl Transport for Http {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        headers: Vec<(&'static str, String)>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let url = url::Url::parse(&format!("{}{path}", base())).map_err(|e| e.to_string())?;
            let max = if path == "/v1/export" {
                MAX_EXPORT
            } else {
                MAX_ANSWER
            };
            let (status, _, body) = if method == "POST" {
                let mut request = self
                    .0
                    .post(&url)
                    .map_err(|e| e.message)?
                    .timeout(Duration::from_secs(30));
                for (name, value) in headers {
                    request = request.header(name, value);
                }
                if let Some(body) = body {
                    request = request
                        .header(reqwest::header::CONTENT_TYPE, "application/json")
                        .body(body);
                }
                self.0.get_bounded(request, max).await
            } else {
                self.0
                    .fetch_document(
                        &url,
                        |mut req| {
                            req = req.timeout(Duration::from_secs(30));
                            for (name, value) in &headers {
                                req = req.header(*name, value);
                            }
                            req
                        },
                        max,
                    )
                    .await
            }
            .map_err(|e| e.message)?;
            Ok((status.as_u16(), body))
        })
    }
}

/// A coin and network the program pays in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payout {
    pub id: String,
    pub coin: String,
    pub network: String,
    /// The network wants a memo or comment besides the address.
    pub memo: bool,
    /// The least taken out this way, in micro-dollars (the threshold holds).
    pub min_micro: i64,
    /// What the network takes, in micro-dollars.
    pub fee_micro: i64,
}

/// The program's rules, the same for every player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    /// Open to every player; while closed, only test accounts see it.
    pub open: bool,
    pub currency: String,
    /// Micro-dollars per thousand counted views (YouTube videos' price).
    pub rate_per_1000_micro: i64,
    /// Each platform's price, YouTube Shorts apart; older services send none.
    #[serde(default)]
    pub rates_per_1000_micro: Option<KindRates>,
    /// The least balance taken out.
    pub threshold_micro: i64,
    /// Views are counted for this many days from a video's publication.
    pub window_days: i64,
    /// Earnings wait this many days before they can be taken out.
    pub hold_days: i64,
    /// The version of the rules a player agrees to.
    pub terms: i64,
    pub payouts: Vec<Payout>,
}

/// Micro-dollars per thousand counted views on each platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindRates {
    pub youtube: i64,
    pub shorts: i64,
    pub vk: i64,
    pub twitch: i64,
    /// Telegram posts; a service from before Telegram sends none.
    #[serde(default)]
    pub telegram: Option<i64>,
    /// VK wall posts, Rutube videos and Twitch clips; older services send none.
    #[serde(default)]
    pub vkpost: Option<i64>,
    #[serde(default)]
    pub rutube: Option<i64>,
    #[serde(default)]
    pub twitchclip: Option<i64>,
}

/// The kinds a video's price is chosen by: the platform, YouTube Shorts apart.
const KINDS: [&str; 8] = [
    "youtube",
    "shorts",
    "vk",
    "twitch",
    "telegram",
    "vkpost",
    "rutube",
    "twitchclip",
];

/// One line of the player's money journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub id: i64,
    /// Unix seconds.
    pub at: i64,
    /// `earn`, `adjust`, `payout`, `refund` or `void`.
    pub kind: String,
    pub amount_micro: i64,
    pub reason: String,
}

/// The signed-in player's place in the program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cabinet {
    /// The program is open, or this is a test account.
    pub visible: bool,
    pub tester: bool,
    pub joined: bool,
    /// The rules' current version.
    pub terms: i64,
    /// The version the player agreed to, once joined.
    pub accepted_terms: Option<i64>,
    pub adult: Option<bool>,
    /// `active` or `blocked`, once joined.
    pub status: Option<String>,
    pub balance_micro: i64,
    pub available_micro: i64,
    pub pending_micro: i64,
    pub paid_micro: i64,
    pub today_micro: i64,
    pub threshold_micro: i64,
    pub lines: Vec<Line>,
    /// The creator's code, once joined (stage 2).
    #[serde(default)]
    pub code: Option<String>,
    /// The link for descriptions: `https://go.fenek.to/r/<code>`.
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub channels: Vec<ChannelLink>,
    /// Which platforms are counted now.
    #[serde(default)]
    pub platforms: Vec<PlatformState>,
    #[serde(default)]
    pub videos: Vec<Video>,
    /// Asked for and not sent yet (already off the balance; stage 3).
    #[serde(default)]
    pub paying_micro: i64,
    /// The newest payouts the player asked for.
    #[serde(default)]
    pub payouts: Vec<Withdrawal>,
}

/// A payout the player asked for (stage 3): a person sends it by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Withdrawal {
    pub id: i64,
    /// The payout way, as in the rules.
    pub rail: String,
    pub coin: Option<String>,
    pub network: Option<String>,
    pub address: String,
    pub memo: String,
    /// Taken off the balance, the network's fee included.
    pub amount_micro: i64,
    pub fee_micro: i64,
    /// `waiting`, `sending`, `sent`, `refused` or `cancelled`.
    pub state: String,
    pub asked: i64,
    pub done: Option<i64>,
    /// The network's transaction, once sent, and where it is seen.
    pub tx: Option<String>,
    pub tx_url: Option<String>,
    /// What was sent, in the coin.
    pub coin_amount: Option<String>,
    /// The program's words for the player, when refused.
    pub note: String,
}

/// A channel the player proved is theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelLink {
    pub platform: String,
    pub title: String,
    pub linked: i64,
}

/// Whether a platform's views are counted (`count`) now: the service has
/// its keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformState {
    pub id: String,
    pub count: bool,
}

/// A video the player sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub id: i64,
    pub platform: String,
    /// The video's address on its platform, as the service writes it.
    pub url: String,
    pub title: String,
    /// `checking`, `counting`, `fix`, `review`, `rejected` or `closed`.
    pub state: String,
    /// A fixed word: what to fix, or why it waits or stopped.
    pub problem: String,
    /// The program's words for the player.
    pub note: String,
    pub added: i64,
    pub published: Option<i64>,
    /// When its views stop counting.
    pub window_end: Option<i64>,
    pub views: i64,
    pub earned_micro: i64,
    pub checked: Option<i64>,
    /// When the player may ask for a new check.
    pub recheck_at: Option<i64>,
    /// Which price it earns by (`shorts` for YouTube Shorts); empty while unknown.
    #[serde(default)]
    pub kind: String,
    /// The multiplier its newest counted day was paid at, and why; none before.
    #[serde(default)]
    pub level: Option<VideoLevel>,
}

/// A video's price level: `permille` of the kind's
/// price, told by `from` (`language:hi,clicks:300,installs:40,plays:12`, or
/// empty when nothing told it and the base tier's price applies).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoLevel {
    pub permille: i64,
    pub from: String,
}

/// The highest multiplier the program sets (×20).
const MAX_LEVEL_PERMILLE: i64 = 20_000;
/// The longest `from` a level may carry.
const MAX_LEVEL_FROM: usize = 80;

impl VideoLevel {
    fn sound(&self) -> bool {
        (0..=MAX_LEVEL_PERMILLE).contains(&self.permille) && level_from(&self.from)
    }
}

/// `from` of a level: empty, or up to four distinct `key:value` parts, the
/// language in two or three lower-case letters and the counts in digits.
fn level_from(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    if text.len() > MAX_LEVEL_FROM {
        return false;
    }
    let mut seen = Vec::new();
    text.split(',').all(|part| {
        let Some((key, value)) = part.split_once(':') else {
            return false;
        };
        let fine = match key {
            "language" => {
                (2..=3).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_lowercase())
            }
            "clicks" | "installs" | "plays" => {
                (1..=9).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
            }
            _ => false,
        };
        let fresh = !seen.contains(&key);
        seen.push(key);
        fine && fresh
    })
}

/// What asking for a payout, or cancelling one, came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum PayoutDone {
    Done {
        view: Box<EarnView>,
    },
    /// Not an address of that coin's network (or its checksum is wrong).
    Address,
    /// A memo where the network has none, or one with other characters.
    Memo,
    /// The coin is not paid in now.
    Rail,
    /// Less than the coin's minimum or the threshold.
    BelowMinimum,
    /// Less is free to take out than asked.
    Short,
    /// One payout waits already.
    Open,
    /// Newer rules: read and agree to them first.
    Terms,
    /// It is being sent or is settled: it can no longer be cancelled.
    State,
    Missing,
    TooMany,
    Closed,
    NotJoined,
    Blocked,
    /// The account came back by a recovery lately: no payouts yet.
    Held,
    SignedOut,
    SignInAgain,
    Unreachable,
}

/// Why the cabinet is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Problem {
    /// No launcher account signed in.
    SignedOut,
    /// The sign-in ended: sign in again.
    SignInAgain,
    /// The service did not answer, or answered junk.
    Unreachable,
}

/// The service answers only launchers from `minimum` on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outdated {
    /// The least version answered, `X.Y.Z`.
    pub minimum: String,
    /// Earn shows in the rail: the program is open, or the player tests it.
    pub shown: bool,
}

/// What the interface shows: the rules and the player's cabinet, or why not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EarnView {
    pub rules: Option<Rules>,
    pub cabinet: Option<Cabinet>,
    pub problem: Option<Problem>,
    /// Set when this launcher is too old for the service; rules and cabinet are none.
    pub outdated: Option<Outdated>,
}

impl EarnView {
    /// Earn shows in the rail: the program is open, or the player tests it.
    pub fn shown(&self) -> bool {
        self.rules.as_ref().is_some_and(|r| r.open)
            || self.cabinet.as_ref().is_some_and(|c| c.visible)
            || self.outdated.as_ref().is_some_and(|o| o.shown)
    }
}

/// The service's 426 `update`: the least version and the flag named `flag`
/// (`open` for the rules, `visible` for the cabinet). Junk is none.
fn update_asked(body: &[u8], flag: &str) -> Option<(String, bool)> {
    let answer: serde_json::Value = serde_json::from_slice(body).ok()?;
    if answer["error"] != "update" {
        return None;
    }
    let minimum = answer["minimum"].as_str()?;
    let mut parts = minimum.split('.');
    let fine = minimum.len() <= 14
        && (0..3).all(|_| {
            parts.next().is_some_and(|p| {
                (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit())
            })
        })
        && parts.next().is_none();
    fine.then(|| (minimum.to_owned(), answer[flag].as_bool() == Some(true)))
}

/// The rules, or why there are none.
enum RulesAnswer {
    Rules(Rules),
    Outdated(Outdated),
    Unreachable,
}

/// What joining came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum Joined {
    Joined {
        view: EarnView,
    },
    /// The rules changed since the player read them: read them again.
    NewTerms {
        view: EarnView,
    },
    /// The program is closed to this account.
    Closed,
    /// The account was blocked in the program.
    Blocked,
    SignedOut,
    SignInAgain,
    Unreachable,
}

/// What sending a video, or asking for its new check, came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum VideoDone {
    Done {
        view: Box<EarnView>,
    },
    /// Not a video link the program reads.
    NotAVideo,
    /// A platform the program will count later (TikTok, Telegram).
    Later,
    /// Another account sent this video.
    Taken,
    /// Ten a day, fifty open at once.
    TooMany,
    /// A new check only after this time (Unix seconds).
    Wait {
        #[serde(rename = "retryAt")]
        retry_at: i64,
    },
    /// The platform cannot be asked yet.
    NotReady,
    /// The platform did not answer.
    Platform,
    /// No such video of this account, or it is counted already.
    Missing,
    Closed,
    NotJoined,
    Blocked,
    SignedOut,
    SignInAgain,
    Unreachable,
}

/// One line of text as a person wrote it: no control or direction characters.
fn plain(text: &str, max: usize) -> bool {
    text.chars().count() <= max
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}')
                || ('\u{202a}'..='\u{202e}').contains(&c)
                || ('\u{2066}'..='\u{2069}').contains(&c)
        })
}

fn money(value: i64) -> bool {
    (-MAX_MONEY..=MAX_MONEY).contains(&value)
}

fn word(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Payout {
    fn sound(&self) -> bool {
        word(&self.id, 32)
            && (2..=10).contains(&self.coin.len())
            && self.coin.bytes().all(|b| b.is_ascii_uppercase())
            && !self.network.is_empty()
            && plain(&self.network, 40)
            && (0..=MAX_THRESHOLD).contains(&self.min_micro)
            && (0..=MAX_FEE).contains(&self.fee_micro)
    }
}

impl Rules {
    fn sound(&self) -> bool {
        self.currency == "USD"
            && (0..=MAX_RATE).contains(&self.rate_per_1000_micro)
            && self.rates_per_1000_micro.is_none_or(|r| {
                [
                    r.youtube,
                    r.shorts,
                    r.vk,
                    r.twitch,
                    r.telegram.unwrap_or(0),
                    r.vkpost.unwrap_or(0),
                    r.rutube.unwrap_or(0),
                    r.twitchclip.unwrap_or(0),
                ]
                .iter()
                .all(|rate| (0..=MAX_RATE).contains(rate))
            })
            && (MICRO..=MAX_THRESHOLD).contains(&self.threshold_micro)
            && (1..=365).contains(&self.window_days)
            && (0..=90).contains(&self.hold_days)
            && (1..=1000).contains(&self.terms)
            && self.payouts.len() <= MAX_PAYOUTS
            && self.payouts.iter().all(Payout::sound)
    }
}

impl Line {
    fn sound(&self) -> bool {
        self.id > 0
            && (FIRST_TIME..=LAST_TIME).contains(&self.at)
            && matches!(
                self.kind.as_str(),
                "earn" | "adjust" | "payout" | "refund" | "void"
            )
            && money(self.amount_micro)
            && plain(&self.reason, MAX_REASON_CHARS)
    }
}

fn time(at: i64) -> bool {
    (FIRST_TIME..=LAST_TIME).contains(&at)
}

/// A platform's video address as the service writes it, and nothing else.
pub fn video_url(platform: &str, url: &str) -> bool {
    let digits = |t: &str, max: usize| {
        !t.is_empty() && t.len() <= max && t.bytes().all(|b| b.is_ascii_digit())
    };
    match platform {
        "youtube" => url
            .strip_prefix("https://www.youtube.com/watch?v=")
            .is_some_and(|id| {
                id.len() == 11
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            }),
        "vk" => url
            .strip_prefix("https://vkvideo.ru/video")
            .and_then(|rest| rest.split_once('_'))
            .is_some_and(|(owner, id)| {
                digits(owner.strip_prefix('-').unwrap_or(owner), 19) && digits(id, 19)
            }),
        "twitch" => url
            .strip_prefix("https://www.twitch.tv/videos/")
            .is_some_and(|id| digits(id, 20)),
        // `https://t.me/<channel>/<post>`, the channel in lower case.
        "telegram" => url
            .strip_prefix("https://t.me/")
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(channel, post)| {
                (5..=32).contains(&channel.len())
                    && channel
                        .bytes()
                        .next()
                        .is_some_and(|b| b.is_ascii_lowercase())
                    && channel
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    && digits(post, 10)
                    && !post.starts_with('0')
            }),
        "vkpost" => url
            .strip_prefix("https://vk.com/wall")
            .and_then(|rest| rest.split_once('_'))
            .is_some_and(|(owner, id)| {
                let bare = owner.strip_prefix('-').unwrap_or(owner);
                digits(bare, 19) && !bare.starts_with('0') && digits(id, 19) && !id.starts_with('0')
            }),
        "rutube" => url
            .strip_prefix("https://rutube.ru/video/")
            .and_then(|rest| rest.strip_suffix('/'))
            .is_some_and(|id| {
                id.len() == 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }),
        "twitchclip" => url
            .strip_prefix("https://clips.twitch.tv/")
            .is_some_and(|slug| {
                !slug.is_empty()
                    && slug.len() <= 100
                    && slug
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            }),
        _ => false,
    }
}

/// The address of a transaction on its network's explorer, exactly as the
/// service links it, and nothing else.
pub fn tx_url(network: &str, url: &str) -> bool {
    EXPLORERS
        .iter()
        .any(|(name, prefix)| *name == network && url.strip_prefix(prefix).is_some_and(tx_id))
}

/// Any explorer address of [`EXPLORERS`].
pub fn any_tx_url(url: &str) -> bool {
    EXPLORERS.iter().any(|(network, _)| tx_url(network, url))
}

/// A transaction ID as the networks write them: letters and digits only.
fn tx_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 100 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A wallet address as the player typed it: printable ASCII, no spaces.
fn address(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_ADDRESS && text.bytes().all(|b| b.is_ascii_graphic())
}

/// A memo: letters, digits, `-` and `_`; empty is none.
fn memo(text: &str) -> bool {
    text.len() <= MAX_MEMO
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Withdrawal {
    fn sound(&self) -> bool {
        let coin_ok = self.coin.as_deref().is_none_or(|c| {
            (2..=10).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_uppercase())
        });
        let network_ok = self
            .network
            .as_deref()
            .is_none_or(|n| !n.is_empty() && plain(n, 40));
        let tx_ok = match (&self.tx, &self.tx_url) {
            (None, None) => true,
            (Some(tx), None) => tx_id(tx),
            (Some(tx), Some(url)) => {
                tx_id(tx)
                    && self.network.as_deref().is_some_and(|n| {
                        EXPLORERS
                            .iter()
                            .any(|(name, prefix)| *name == n && *url == format!("{prefix}{tx}"))
                    })
            }
            (None, Some(_)) => false,
        };
        self.id > 0
            && word(&self.rail, 32)
            && coin_ok
            && network_ok
            // A deleted account's address is gone.
            && (self.address.is_empty() || address(&self.address))
            && memo(&self.memo)
            && (1..=MAX_MONEY).contains(&self.amount_micro)
            && (0..self.amount_micro).contains(&self.fee_micro)
            && PAYOUT_STATES.contains(&self.state.as_str())
            && time(self.asked)
            && self.done.is_none_or(time)
            && tx_ok
            && self.coin_amount.as_deref().is_none_or(|a| {
                !a.is_empty() && a.len() <= 31 && a.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            })
            && plain(&self.note, MAX_REASON_CHARS)
    }
}

impl ChannelLink {
    fn sound(&self) -> bool {
        PLATFORMS.contains(&self.platform.as_str())
            && plain(&self.title, MAX_TITLE_CHARS)
            && time(self.linked)
    }
}

impl Video {
    fn sound(&self) -> bool {
        self.id > 0
            && video_url(&self.platform, &self.url)
            && plain(&self.title, MAX_TITLE_CHARS)
            && VIDEO_STATES.contains(&self.state.as_str())
            && (self.problem.is_empty() || word(&self.problem, 32))
            && plain(&self.note, MAX_REASON_CHARS)
            && time(self.added)
            && self.checked.is_none_or(time)
            // An old video is older than the journal.
            && [self.published, self.window_end, self.recheck_at]
                .into_iter()
                .flatten()
                .all(|at| (0..=LAST_TIME).contains(&at))
            && (0..=MAX_VIEWS).contains(&self.views)
            && money(self.earned_micro)
            && (self.kind.is_empty() || KINDS.contains(&self.kind.as_str()))
            && self.level.as_ref().is_none_or(VideoLevel::sound)
    }
}

impl Cabinet {
    fn sound(&self) -> bool {
        let code_ok = match (&self.code, &self.link) {
            (None, None) => true,
            (Some(code), Some(link)) => {
                code.len() == 7
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || (b'2'..=b'9').contains(&b))
                    && *link == format!("{GO}/r/{code}")
            }
            _ => false,
        };
        code_ok
            && self.channels.len() <= MAX_CHANNELS
            && self.channels.iter().all(ChannelLink::sound)
            && self.platforms.len() <= PLATFORMS.len()
            && self
                .platforms
                .iter()
                .all(|p| PLATFORMS.contains(&p.id.as_str()))
            && self.videos.len() <= MAX_VIDEOS
            && self.videos.iter().all(Video::sound)
            && money(self.paying_micro)
            && self.payouts.len() <= MAX_WITHDRAWALS
            && self.payouts.iter().all(Withdrawal::sound)
            && self.sound_basics()
    }

    fn sound_basics(&self) -> bool {
        (1..=1000).contains(&self.terms)
            && self.accepted_terms.is_none_or(|t| (1..=1000).contains(&t))
            && self
                .status
                .as_deref()
                .is_none_or(|s| matches!(s, "active" | "blocked"))
            && self.joined == self.status.is_some()
            && [
                self.balance_micro,
                self.available_micro,
                self.pending_micro,
                self.paid_micro,
                self.today_micro,
            ]
            .into_iter()
            .all(money)
            && (MICRO..=MAX_THRESHOLD).contains(&self.threshold_micro)
            && self.lines.len() <= MAX_LINES
            && self.lines.iter().all(Line::sound)
    }
}

/// The service's answer read as `T`, or none when it is junk.
fn parse<T: serde::de::DeserializeOwned>(body: &[u8], sound: impl Fn(&T) -> bool) -> Option<T> {
    serde_json::from_slice::<T>(body).ok().filter(|v| sound(v))
}

/// Why a signed-in request did not reach the service's answer.
enum Early {
    SignedOut,
    SignInAgain,
    Unreachable,
}

struct Remembered {
    at: Instant,
    account: Option<String>,
    view: EarnView,
}

pub struct Earn {
    transport: Box<dyn Transport>,
    /// The last view, when it came and for which launcher account.
    last: std::sync::Mutex<Option<Remembered>>,
}

impl Earn {
    pub fn new(transport: Box<dyn Transport>) -> Self {
        Self {
            transport,
            last: std::sync::Mutex::new(None),
        }
    }

    fn remember(&self, account: Option<String>, view: &EarnView) {
        // After a failed ask the next one goes to the service again.
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        *last = (view.problem != Some(Problem::Unreachable)).then(|| Remembered {
            at: Instant::now(),
            account,
            view: view.clone(),
        });
    }

    async fn rules(&self) -> Option<Rules> {
        match self.rules_answer().await {
            RulesAnswer::Rules(rules) => Some(rules),
            _ => None,
        }
    }

    async fn rules_answer(&self) -> RulesAnswer {
        match self
            .transport
            .call("GET", "/v1/rules", None, Vec::new())
            .await
        {
            Ok((200, body)) => {
                parse(&body, Rules::sound).map_or(RulesAnswer::Unreachable, RulesAnswer::Rules)
            }
            Ok((426, body)) => match update_asked(&body, "open") {
                Some((minimum, shown)) => RulesAnswer::Outdated(Outdated { minimum, shown }),
                None => RulesAnswer::Unreachable,
            },
            _ => RulesAnswer::Unreachable,
        }
    }

    /// The cabinet, or why there is none; `Ok(Err(visible))` when the service
    /// wants a newer launcher, with whether this player sees Earn.
    async fn cabinet(&self, token: &str) -> Result<Result<Cabinet, bool>, Problem> {
        let headers = vec![("authorization", format!("Bearer {token}"))];
        match self.transport.call("GET", "/v1/me", None, headers).await {
            Ok((200, body)) => parse(&body, Cabinet::sound)
                .map(Ok)
                .ok_or(Problem::Unreachable),
            Ok((401, _)) => Err(Problem::SignInAgain),
            Ok((426, body)) => update_asked(&body, "visible")
                .map(|(_, visible)| Err(visible))
                .ok_or(Problem::Unreachable),
            _ => Err(Problem::Unreachable),
        }
    }

    /// The rules and the player's cabinet; `refresh` asks the service even
    /// when the last answer is fresh. Never an error: what failed is in
    /// [`EarnView::problem`].
    pub async fn view(&self, state: &AppState, accounts: &dyn Accounts, refresh: bool) -> EarnView {
        let account = accounts.signed_in(state);
        if !refresh {
            let last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(last) = last.as_ref()
                && last.at.elapsed() < FRESH_FOR
                && last.account == account
            {
                return last.view.clone();
            }
        }
        let view = self.ask(state, accounts).await;
        self.remember(account, &view);
        view
    }

    async fn ask(&self, state: &AppState, accounts: &dyn Accounts) -> EarnView {
        let (rules, token) = tokio::join!(self.rules_answer(), accounts.token(state));
        let rules = match rules {
            RulesAnswer::Rules(rules) => rules,
            RulesAnswer::Outdated(mut outdated) => {
                // A tester sees Earn while it is closed: the cabinet says so.
                if !outdated.shown
                    && let Token::Token(token) = token
                    && let Ok(Err(visible)) = self.cabinet(&token).await
                {
                    outdated.shown = visible;
                }
                return EarnView {
                    rules: None,
                    cabinet: None,
                    problem: None,
                    outdated: Some(outdated),
                };
            }
            RulesAnswer::Unreachable => {
                return EarnView {
                    rules: None,
                    cabinet: None,
                    problem: Some(Problem::Unreachable),
                    outdated: None,
                };
            }
        };
        let (cabinet, problem) = match token {
            Token::Token(token) => match self.cabinet(&token).await {
                Ok(Ok(cabinet)) => (Some(cabinet), None),
                // The minimum came between the two answers.
                Ok(Err(_)) => (None, Some(Problem::Unreachable)),
                Err(problem) => (None, Some(problem)),
            },
            Token::SignedOut => (None, Some(Problem::SignedOut)),
            Token::Later => (None, Some(Problem::Unreachable)),
        };
        EarnView {
            rules: Some(rules),
            cabinet,
            problem,
            outdated: None,
        }
    }

    /// Joins the program with the version of the rules the player read.
    pub async fn join(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        terms: i64,
        adult: bool,
    ) -> Joined {
        if !(1..=1000).contains(&terms) {
            return Joined::NewTerms {
                view: self.view(state, accounts, true).await,
            };
        }
        let token = match accounts.token(state).await {
            Token::Token(token) => token,
            Token::SignedOut => return Joined::SignedOut,
            Token::Later => return Joined::Unreachable,
        };
        let body = serde_json::to_vec(&json!({ "terms": terms, "adult": adult })).ok();
        let headers = vec![("authorization", format!("Bearer {token}"))];
        let answer = self.transport.call("POST", "/v1/join", body, headers).await;
        let refused = |body: &[u8]| {
            serde_json::from_slice::<serde_json::Value>(body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_owned))
                .unwrap_or_default()
        };
        match answer {
            Ok((200, _)) => {
                let view = self.view(state, accounts, true).await;
                if view.cabinet.as_ref().is_some_and(|c| c.joined) {
                    Joined::Joined { view }
                } else {
                    Joined::Unreachable
                }
            }
            Ok((401, _)) => Joined::SignInAgain,
            Ok((426, _)) => {
                self.forget();
                Joined::Unreachable
            }
            Ok((409, body)) if refused(&body) == "terms" => Joined::NewTerms {
                view: self.view(state, accounts, true).await,
            },
            Ok((403, body)) if refused(&body) == "blocked" => Joined::Blocked,
            Ok((403, _)) => Joined::Closed,
            _ => Joined::Unreachable,
        }
    }

    /// A signed-in POST to the service: its status and the `error` word.
    async fn post(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<(u16, String, Vec<u8>), Early> {
        let token = match accounts.token(state).await {
            Token::Token(token) => token,
            Token::SignedOut => return Err(Early::SignedOut),
            Token::Later => return Err(Early::Unreachable),
        };
        let body = body.and_then(|b| serde_json::to_vec(&b).ok());
        let headers = vec![("authorization", format!("Bearer {token}"))];
        match self.transport.call("POST", path, body, headers).await {
            Ok((401, _)) => Err(Early::SignInAgain),
            Ok((426, _)) => {
                // The minimum came while the screen was open: the next view asks
                // again and shows "Update the launcher".
                self.forget();
                Err(Early::Unreachable)
            }
            Ok((status, body)) => {
                let error = serde_json::from_slice::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v["error"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                Ok((status, error, body))
            }
            Err(_) => Err(Early::Unreachable),
        }
    }

    /// A cabinet the service answered with, read like any other, as the
    /// view the interface shows next.
    async fn answered(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        body: &[u8],
    ) -> Option<EarnView> {
        let cabinet = parse(body, Cabinet::sound)?;
        let rules = self.rules().await;
        let view = EarnView {
            problem: rules.is_none().then_some(Problem::Unreachable),
            rules,
            cabinet: Some(cabinet),
            outdated: None,
        };
        self.remember(accounts.signed_in(state), &view);
        Some(view)
    }

    /// The answer to a payout request, as the player is told it.
    async fn payout_done(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        answer: Result<(u16, String, Vec<u8>), Early>,
    ) -> PayoutDone {
        let (status, error, body) = match answer {
            Ok(answer) => answer,
            Err(Early::SignedOut) => return PayoutDone::SignedOut,
            Err(Early::SignInAgain) => return PayoutDone::SignInAgain,
            Err(Early::Unreachable) => return PayoutDone::Unreachable,
        };
        match (status, error.as_str()) {
            (200, _) => match self.answered(state, accounts, &body).await {
                Some(view) => PayoutDone::Done {
                    view: Box::new(view),
                },
                None => PayoutDone::Unreachable,
            },
            (422, "address") => PayoutDone::Address,
            (422, "memo") => PayoutDone::Memo,
            (422, "rail") => PayoutDone::Rail,
            (422, "below-minimum" | "amount") => PayoutDone::BelowMinimum,
            (409, "short") => PayoutDone::Short,
            (409, "open") => PayoutDone::Open,
            (409, "terms") => PayoutDone::Terms,
            (409, "state") => PayoutDone::State,
            (404, _) => PayoutDone::Missing,
            (429, _) => PayoutDone::TooMany,
            (403, "not-joined") => PayoutDone::NotJoined,
            (403, "blocked") => PayoutDone::Blocked,
            (403, "held") => PayoutDone::Held,
            (403, _) => PayoutDone::Closed,
            _ => PayoutDone::Unreachable,
        }
    }

    /// Asks for a payout of `amount_micro` (the network's fee included) to a
    /// wallet of the coin's network. The service checks the address with the
    /// network's checksum; here only its shape.
    pub async fn payout(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        rail: &str,
        address_text: &str,
        memo_text: &str,
        amount_micro: i64,
    ) -> PayoutDone {
        let (address_text, memo_text) = (address_text.trim(), memo_text.trim());
        if !word(rail, 32) {
            return PayoutDone::Rail;
        }
        if !address(address_text) {
            return PayoutDone::Address;
        }
        if !memo(memo_text) {
            return PayoutDone::Memo;
        }
        if !(1..=MAX_MONEY).contains(&amount_micro) {
            return PayoutDone::BelowMinimum;
        }
        let body = json!({
            "rail": rail, "address": address_text, "memo": memo_text, "amountMicro": amount_micro,
        });
        let answer = self.post(state, accounts, "/v1/payouts", Some(body)).await;
        self.payout_done(state, accounts, answer).await
    }

    /// Cancels a payout no one has started sending.
    pub async fn cancel_payout(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: i64,
    ) -> PayoutDone {
        if !(1..=999_999_999_999).contains(&id) {
            return PayoutDone::Missing;
        }
        let answer = self
            .post(state, accounts, &format!("/v1/payouts/{id}/cancel"), None)
            .await;
        self.payout_done(state, accounts, answer).await
    }

    /// The answer to a video request, as the player is told it.
    async fn video_done(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        answer: Result<(u16, String, Vec<u8>), Early>,
    ) -> VideoDone {
        let (status, error, body) = match answer {
            Ok(answer) => answer,
            Err(Early::SignedOut) => return VideoDone::SignedOut,
            Err(Early::SignInAgain) => return VideoDone::SignInAgain,
            Err(Early::Unreachable) => return VideoDone::Unreachable,
        };
        match (status, error.as_str()) {
            (200, _) => match self.answered(state, accounts, &body).await {
                Some(view) => VideoDone::Done {
                    view: Box::new(view),
                },
                None => VideoDone::Unreachable,
            },
            (422, "later") => VideoDone::Later,
            (422, _) => VideoDone::NotAVideo,
            (409, "taken") => VideoDone::Taken,
            (409 | 404, _) => VideoDone::Missing,
            (429, "wait") => {
                let retry_at = serde_json::from_slice::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v["retryAt"].as_i64())
                    .filter(|at| time(*at));
                retry_at.map_or(VideoDone::TooMany, |retry_at| VideoDone::Wait { retry_at })
            }
            (429, _) => VideoDone::TooMany,
            (503, "not-ready") => VideoDone::NotReady,
            (502, _) => VideoDone::Platform,
            (403, "not-joined") => VideoDone::NotJoined,
            (403, "blocked") => VideoDone::Blocked,
            (403, _) => VideoDone::Closed,
            _ => VideoDone::Unreachable,
        }
    }

    /// Sends a video link the player copied.
    pub async fn add_video(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        url: &str,
    ) -> VideoDone {
        let url = url.trim();
        if url.is_empty() || url.len() > MAX_LINK || url.chars().any(char::is_control) {
            return VideoDone::NotAVideo;
        }
        let answer = self
            .post(state, accounts, "/v1/videos", Some(json!({ "url": url })))
            .await;
        self.video_done(state, accounts, answer).await
    }

    /// Asks for a new check of a video the player fixed.
    pub async fn recheck(&self, state: &AppState, accounts: &dyn Accounts, id: i64) -> VideoDone {
        if !(1..=999_999_999_999).contains(&id) {
            return VideoDone::Missing;
        }
        let answer = self
            .post(state, accounts, &format!("/v1/videos/{id}/recheck"), None)
            .await;
        self.video_done(state, accounts, answer).await
    }

    /// Everything the service keeps about the signed-in account; none
    /// when signed out or the service did not answer.
    pub async fn export(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
    ) -> Option<serde_json::Value> {
        let Token::Token(token) = accounts.token(state).await else {
            return None;
        };
        let headers = vec![("authorization", format!("Bearer {token}"))];
        match self
            .transport
            .call("GET", "/v1/export", None, headers)
            .await
        {
            Ok((200, body)) => serde_json::from_slice(&body).ok(),
            _ => None,
        }
    }

    /// Forgets the last view, as when the player signs out.
    pub fn forget(&self) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        *last = None;
    }

    /// Tells the creator program that this launcher, installed by a creator's
    /// code, was installed or that its launcher account played a first game
    /// Only while the statistics are on, once each:
    /// the setting says so after the service answered. A first game waits for a
    /// signed-in launcher account.
    pub async fn tell_arrival(&self, state: &AppState, accounts: &dyn Accounts, step: Arrival) {
        let settings = state.settings();
        let Some(code) = settings.creator_code.filter(|c| creator_code(c)) else {
            return;
        };
        let told = match step {
            Arrival::Install => settings.creator_install_told,
            Arrival::Play => settings.creator_play_told,
        };
        if told || !settings.stats {
            return;
        }
        let mut headers = Vec::new();
        if step == Arrival::Play {
            match accounts.token(state).await {
                Token::Token(token) => headers.push(("authorization", format!("Bearer {token}"))),
                Token::SignedOut | Token::Later => return,
            }
        }
        let body = serde_json::to_vec(&json!({ "code": code, "step": step.name() })).ok();
        let answer = self
            .transport
            .call("POST", "/v1/arrivals", body, headers)
            .await;
        // Told, or refused for good (a code the service does not take): not again.
        if matches!(answer, Ok((200 | 400, _))) {
            let _ = state.edit_settings(|settings| match step {
                Arrival::Install => settings.creator_install_told = true,
                Arrival::Play => settings.creator_play_told = true,
            });
        }
    }
}

/// What a launcher installed by a creator's code tells the creator program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    Install,
    Play,
}

impl Arrival {
    fn name(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Play => "play",
        }
    }
}

/// The letters of a creator's code (the service's).
const CODE_LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
/// A creator's code is this long.
const CODE_LENGTH: usize = 7;

/// A creator's code: seven of the program's letters.
pub fn creator_code(text: &str) -> bool {
    text.len() == CODE_LENGTH && text.bytes().all(|b| CODE_LETTERS.contains(&b))
}

/// The creator's code in a downloaded file's name, `<stem>.r-<code>.<ext>`, as
/// the site's download page names it (a browser may add ` (1)` before the
/// extension). `None` when there is none or it is not one.
pub fn creator_in_name(name: &str) -> Option<String> {
    if name.len() > 255 {
        return None;
    }
    let (stem, _) = name.rsplit_once('.')?;
    let stem = stem
        .strip_suffix(')')
        .and_then(|inner| inner.rsplit_once(" ("))
        .filter(|(_, n)| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(stem, |(before, _)| before);
    let (_, code) = stem.rsplit_once(".r-")?;
    creator_code(code).then(|| code.to_owned())
}

#[cfg(test)]
mod tests;
