//! The achievements kept with the Fenek account (stage 2), so a player
//! finds them on every device without turning anything on.
//!
//! The friends service keeps, for the account, the earliest time each
//! achievement was earned and each advancement taken, the largest value each
//! fact reached and until when the player looked. [`pull`] reads what changed
//! there since the last revision read and takes what is earlier or larger than
//! here; [`push`] sends what is earlier or larger here than the service is
//! known to have. Both orders end in the same set on every device.
//!
//! The store remembers which account it last exchanged with: another account
//! starts over from revision 0, and the achievements of this device go to it.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, Runtime};

use super::store::{self, Store, Taken};
use crate::friends::{Friends, FriendsProblem};
use crate::storage::paths::DataRoot;

/// The earliest time the service keeps (2020-01-01).
const EARLIEST: i64 = 1_577_836_800;
/// The longest name of a world or an installation the service keeps.
const MAX_NAME: usize = 100;
/// The largest value of a fact the service keeps.
const MAX_FACT: u64 = 1_000_000_000;
/// Items and bytes of one send at most: under the service's 500 items and
/// 30 KiB.
const SEND_ITEMS: usize = 500;
const SEND_BYTES: usize = 24 * 1024;
/// Pages read in one exchange at most (about 40 KiB each).
const MAX_PAGES: usize = 200;
/// Sends in one exchange at most.
const MAX_SENDS: usize = 40;
/// The least time between two exchanges started by checks.
const EVERY: Duration = Duration::from_secs(120);
const WAIT: Duration = Duration::from_secs(30);

static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether an exchange is due; marks it started when it is.
pub fn due(force: bool) -> bool {
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !force && last.is_some_and(|at| at.elapsed() < EVERY) {
        return false;
    }
    *last = Some(Instant::now());
    true
}

/// Which value of a key wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keep {
    Earliest,
    Largest,
}

fn word(text: &str) -> bool {
    (1..=40).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn fact(text: &str) -> bool {
    (1..=120).contains(&text.len())
        && text.split(':').all(|part| {
            !part.is_empty()
                && part.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b',')
                })
        })
}

pub(crate) fn advancement(text: &str) -> bool {
    (3..=200).contains(&text.len())
        && text.bytes().filter(|b| *b == b':').count() == 1
        && text.split_once(':').is_some_and(|(space, path)| {
            !space.is_empty() && path.split('/').all(|p| !matches!(p, "" | "." | ".."))
        })
        && text.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'.' | b'-' | b'/' | b':')
        })
}

/// A name as the service keeps it: one line without control or direction
/// characters, at most [`MAX_NAME`] characters; empty when nothing is left.
fn name(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
        })
        .collect();
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn time(at: i64, now: i64) -> Option<i64> {
    (at <= now + 86_400).then_some(at.max(EARLIEST))
}

/// This device's items as the service keeps them: key to the number compared,
/// which wins and the value.
fn items(store: &Store, now: i64) -> BTreeMap<String, (i64, Keep, Value)> {
    let mut out = BTreeMap::new();
    for (id, at) in &store.earned {
        if let (true, Some(at)) = (word(id), time(*at, now)) {
            out.insert(format!("earned/{id}"), (at, Keep::Earliest, json!(at)));
        }
    }
    for (id, taken) in &store.taken {
        if let (true, Some(at)) = (advancement(id), time(taken.at, now)) {
            let value = json!({
                "at": at,
                "instance": name(&taken.instance),
                "world": name(&taken.world),
            });
            out.insert(format!("taken/{id}"), (at, Keep::Earliest, value));
        }
    }
    for (root, at) in &store.tabs {
        if let (true, Some(at)) = (advancement(root), time(*at, now)) {
            out.insert(format!("tab/{root}"), (at, Keep::Earliest, json!(at)));
        }
    }
    for (key, n) in &store.facts {
        if fact(key) {
            let n = (*n).min(MAX_FACT) as i64;
            out.insert(format!("fact/{key}"), (n, Keep::Largest, json!(n)));
        }
    }
    if let Some(at) = time(store.seen_until, now).filter(|_| store.seen_until > 0) {
        out.insert("seen".to_owned(), (at, Keep::Largest, json!(at)));
    }
    out
}

fn better(keep: Keep, new: i64, old: i64) -> bool {
    match keep {
        Keep::Earliest => new < old,
        Keep::Largest => new > old,
    }
}

/// What this device has that the service is not known to have, or has worse.
pub(super) fn to_send(store: &Store, now: i64) -> Vec<(String, i64, Value)> {
    items(store, now)
        .into_iter()
        .filter(|(key, (rank, keep, _))| {
            store
                .sent
                .get(key)
                .is_none_or(|known| better(*keep, *rank, *known))
        })
        .map(|(key, (rank, _, value))| (key, rank, value))
        .collect()
}

/// Whether the store holds any completed tab not yet confirmed sent to the account.
pub fn has_unsent_tabs(root: &DataRoot) -> bool {
    let store = store::read(root);
    store
        .tabs
        .keys()
        .any(|id| advancement(id) && !store.sent.contains_key(&format!("tab/{id}")))
}

fn remember_sent(store: &mut Store, key: &str, rank: i64) {
    if store.sent.contains_key(key) || store.sent.len() < store::MAX_SENT {
        store.sent.insert(key.to_owned(), rank);
    }
}

/// Takes one item the service sent: kept here when earlier or larger, and
/// remembered as what the service has. Whether the store changed here.
pub(super) fn take(store: &mut Store, key: &str, value: &Value) -> bool {
    let rank = |v: &Value| v.as_i64();
    if key == "seen" {
        let Some(at) = rank(value) else { return false };
        remember_sent(store, key, at);
        let changed = at > store.seen_until;
        store.seen_until = store.seen_until.max(at);
        return changed;
    }
    let Some((kind, rest)) = key.split_once('/') else {
        return false;
    };
    match kind {
        "earned" if word(rest) => {
            let Some(at) = rank(value) else { return false };
            if !store.earned.contains_key(rest) && store.earned.len() >= store::MAX_ENTRIES {
                return false;
            }
            remember_sent(store, key, at);
            match store.earned.get(rest) {
                Some(here) if *here <= at => false,
                _ => {
                    store.earned.insert(rest.to_owned(), at);
                    true
                }
            }
        }
        "grant" if word(rest) => {
            // Given by the team, or taken back; never sent from here.
            if value["revoked"] == json!(true) {
                return store.granted.remove(rest).is_some();
            }
            let Some(at) = rank(&value["at"]) else {
                return false;
            };
            if !store.granted.contains_key(rest) && store.granted.len() >= store::MAX_ENTRIES {
                return false;
            }
            store.granted.insert(rest.to_owned(), at) != Some(at)
        }
        "fact" if fact(rest) => {
            let Some(n) = rank(value).filter(|n| *n >= 0) else {
                return false;
            };
            remember_sent(store, key, n);
            let before = store.facts.get(rest).copied();
            store.raise(rest, n as u64);
            store.facts.get(rest).copied() != before
        }
        "tab" if advancement(rest) => {
            let Some(at) = rank(value) else { return false };
            remember_sent(store, key, at);
            store.whole_tab(rest, at)
        }
        "taken" if advancement(rest) => {
            let Ok(taken) = serde_json::from_value::<Taken>(value.clone()) else {
                return false;
            };
            remember_sent(store, key, taken.at);
            match store.taken.get(rest) {
                Some(here) if here.at <= taken.at => false,
                Some(_) => {
                    store.taken.insert(
                        rest.to_owned(),
                        Taken {
                            instance: name(&taken.instance),
                            world: name(&taken.world),
                            at: taken.at,
                        },
                    );
                    true
                }
                None => store.take(
                    rest,
                    Taken {
                        instance: name(&taken.instance),
                        world: name(&taken.world),
                        at: taken.at,
                    },
                ),
            }
        }
        _ => false,
    }
}

/// Starts over when the account is another than the one exchanged with last.
pub(super) fn bind(store: &mut Store, account: &str) -> bool {
    if store.account == account {
        return false;
    }
    store.account = account.to_owned();
    store.rev = 0;
    store.sent.clear();
    store.granted.clear();
    true
}

fn query(since: i64, after: &str) -> String {
    let after: String = url::form_urlencoded::byte_serialize(after.as_bytes()).collect();
    format!("/v1/achievements?since={since}&after={after}")
}

/// Reads what changed with the account since the last revision read and takes
/// it here; whether anything here changed. Nothing when not signed in.
pub async fn pull<R: Runtime>(friends: &Friends, app: &AppHandle<R>, root: &DataRoot) -> bool {
    let Some(account) = friends.me() else {
        return false;
    };
    let mut since = store::change(root, |s| {
        let bound = bind(s, &account);
        (bound, s.rev)
    });
    let start = since;
    let mut after = String::new();
    let mut changed = false;
    for _ in 0..MAX_PAGES {
        let Ok(Ok(page)) = friends
            .call_waiting(app, reqwest::Method::GET, &query(since, &after), None, WAIT)
            .await
        else {
            return changed;
        };
        let items = page["items"].as_array().cloned().unwrap_or_default();
        let next = &page["next"];
        let (more, rev) = match (next["since"].as_i64(), next["after"].as_str()) {
            (Some(s), Some(a)) if (s, a) > (since, after.as_str()) => {
                since = s;
                after = a.to_owned();
                (true, s)
            }
            _ => (false, page["rev"].as_i64().unwrap_or(start).max(start)),
        };
        changed |= store::change(root, |s| {
            if s.account != account {
                return (false, false);
            }
            let mut changed = false;
            for item in &items {
                if let Some(key) = item["key"].as_str() {
                    changed |= take(s, key, &item["value"]);
                }
            }
            if !more {
                s.rev = rev;
            }
            (true, changed)
        });
        if !more {
            break;
        }
    }
    changed
}

/// Sends what this device has that the service is not known to have.
pub async fn push<R: Runtime>(friends: &Friends, app: &AppHandle<R>, root: &DataRoot) {
    let Some(account) = friends.me() else {
        return;
    };
    let now = chrono::Utc::now().timestamp();
    let items = store::change(root, |s| {
        if s.account != account {
            return (false, Vec::new());
        }
        (false, to_send(s, now))
    });
    for batch in batches(&items).into_iter().take(MAX_SENDS) {
        let body = json!({
            "items": batch
                .iter()
                .map(|(key, _, value)| json!({ "key": key, "value": value }))
                .collect::<Vec<_>>(),
        });
        let Ok(Ok(_)) = friends
            .call_waiting(
                app,
                reqwest::Method::POST,
                "/v1/achievements",
                Some(body),
                WAIT,
            )
            .await
        else {
            return;
        };
        store::change(root, |s| {
            if s.account != account {
                return (false, ());
            }
            for (key, rank, _) in &batch {
                remember_sent(s, key, *rank);
            }
            (true, ())
        });
    }
}

/// Badges shown by the nick at most (the service's limit too).
pub const MAX_BADGES: usize = 3;

/// Whether ids may be shown by the nick: at most [`MAX_BADGES`], distinct, each
/// an id of the book that this device knows the account holds.
pub(super) fn showable(store: &Store, book: &super::book::Book, ids: &[String]) -> bool {
    ids.len() <= MAX_BADGES
        && ids.iter().enumerate().all(|(n, id)| !ids[..n].contains(id))
        && ids
            .iter()
            .all(|id| book.items().any(|i| &i.id == id) && store.held(id).is_some())
}

/// Shows these achievements to the account's friends by the nick, and reads
/// the friends' lists again so the launcher shows them too.
pub async fn show<R: Runtime>(
    friends: &Friends,
    app: &AppHandle<R>,
    root: &DataRoot,
    ids: Vec<String>,
) -> Result<(), FriendsProblem> {
    let book = super::book::current();
    if !showable(&store::read(root), &book, &ids) {
        return Err(FriendsProblem::Invalid);
    }
    // The service checks against what the account holds: what this device
    // earned goes there first.
    push(friends, app, root).await;
    match friends
        .call_waiting(
            app,
            reqwest::Method::POST,
            "/v1/achievements/nick",
            Some(json!({ "ids": ids })),
            WAIT,
        )
        .await?
    {
        Ok(_) => {}
        Err((status, body)) => return Err(show_refused(status, &body)),
    }
    friends.refresh(app).await
}

/// Why the friends service did not show the achievements by the nick.
pub(super) fn show_refused(status: u16, body: &Value) -> FriendsProblem {
    match (status, body["error"].as_str().unwrap_or_default()) {
        (429, _) => FriendsProblem::TooMany,
        (409 | 400, _) => FriendsProblem::Invalid,
        (401, _) => FriendsProblem::SignedOut,
        (403, "email_not_confirmed") => FriendsProblem::EmailNotConfirmed,
        _ => FriendsProblem::Server,
    }
}

/// Items in sends of at most [`SEND_ITEMS`] and about [`SEND_BYTES`].
pub(super) fn batches(items: &[(String, i64, Value)]) -> Vec<Vec<(String, i64, Value)>> {
    let mut out: Vec<Vec<(String, i64, Value)>> = Vec::new();
    let mut size = 0;
    for item in items {
        let bytes = item.0.len() + item.2.to_string().len() + 24;
        match out.last_mut() {
            Some(last) if last.len() < SEND_ITEMS && size + bytes <= SEND_BYTES => {
                size += bytes;
                last.push(item.clone());
            }
            _ => {
                size = bytes;
                out.push(vec![item.clone()]);
            }
        }
    }
    out
}
