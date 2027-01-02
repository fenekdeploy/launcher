use chrono::FixedOffset;
use serde_json::json;

use super::book::{self, Rule};
use super::facts::{self, Known, Played};
use super::store::{Store, Taken};

#[test]
fn the_built_in_book_reads() {
    let book = book::built_in();
    assert!(book.items().count() >= 10);
    assert!(book.heard("world", "hosted"));
    assert!(!book.heard("world", "created"));
    assert!(book.items().all(|i| book::plain(&i.icon)));
}

#[test]
fn the_built_in_book_names_only_emotes_that_exist() {
    let emotes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../public/emotes");
    for item in book::built_in().items() {
        assert!(
            emotes.join(format!("{}.webp", item.icon)).is_file(),
            "{}",
            item.icon
        );
    }
}

#[test]
fn a_book_that_breaks_a_rule_is_refused_whole() {
    let one = |rule: serde_json::Value| json!({"groups": [{"id": "g", "items": [{"id": "a", "icon": "fenek_hi", "rule": rule}]}]});
    assert_eq!(
        book::read(&one(
            json!({"kind": "mod_hours", "mod": "create", "count": 10})
        ))
        .unwrap()
        .groups[0]
            .items[0]
            .rule,
        Rule::ModHours("create".to_owned(), 10)
    );
    for bad in [
        json!(null),
        json!({"groups": []}),
        json!({"groups": [{"id": "g", "items": []}]}),
        json!({"groups": [], "more": 1}),
        one(json!({"kind": "games", "count": 0})),
        one(json!({"kind": "games", "count": 2_000_000})),
        one(json!({"kind": "games", "count": 1, "x": 1})),
        one(json!({"kind": "unknown"})),
        one(json!({"kind": "mod_hours", "mod": "../create", "count": 1})),
        one(json!({"kind": "event", "area": "world", "words": [], "count": 1})),
        one(json!({"kind": "event", "area": "World", "words": ["hosted"], "count": 1})),
        json!({"groups": [{"id": "g", "items": [
            {"id": "a", "icon": "fenek_hi", "rule": {"kind": "account"}},
            {"id": "a", "icon": "fenek_hi", "rule": {"kind": "account"}}]}]}),
        json!({"groups": [{"id": "g", "items": [
            {"id": "a b", "icon": "fenek_hi", "rule": {"kind": "account"}}]}]}),
        json!({"groups": [{"id": "g", "items": [
            {"id": "a", "icon": "../x", "rule": {"kind": "account"}}]}]}),
    ] {
        assert!(book::read(&bad).is_none(), "{bad}");
    }
}

#[test]
fn a_shipped_achievement_brings_its_words_and_drawings() {
    use base64::Engine as _;
    let webp = |len: usize| {
        let mut bytes = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
        bytes.resize(len, 7);
        base64::engine::general_purpose::STANDARD.encode(bytes)
    };
    let one = |extra: serde_json::Value| {
        let mut item = json!({"id": "fish", "icon": "fenek_hi", "rule": {"kind": "account"}});
        for (k, v) in extra.as_object().unwrap() {
            item[k] = v.clone();
        }
        json!({"groups": [{"id": "g", "items": [item]}]})
    };
    let read = book::read(&one(json!({
        "ship": true,
        "words": {
            "en": {"name": "Fisher", "how": "Catch {count, plural, one {# fish} other {# fish}}"},
            "pt-BR": {"name": "Pescador", "how": "Pegue peixes"},
        },
        "picture": webp(400),
        "moving": webp(9000),
        "trophy": "minecraft:cake",
    })))
    .unwrap();
    let item = &read.groups[0].items[0];
    assert_eq!(item.trophy.as_deref(), Some("minecraft:cake"));
    assert_eq!(item.words_in("pt-BR").unwrap().0, "Pescador");
    assert_eq!(item.words_in("pt").map(|w| w.0.as_str()), Some("Fisher"));
    assert_eq!(item.words_in("ru").unwrap().0, "Fisher");
    assert_eq!(item.picture.as_ref().map(Vec::len), Some(400));
    assert_eq!(item.moving.as_ref().map(Vec::len), Some(9000));
    // None of it is needed.
    assert!(
        book::read(&one(json!({}))).unwrap().groups[0].items[0]
            .words
            .is_empty()
    );
    for bad in [
        json!({"ship": "yes"}),
        json!({"words": {"EN": {"name": "a", "how": "b"}}}),
        json!({"words": {"en": {"name": "a"}}}),
        json!({"words": {"en": {"name": "a", "how": "b", "x": 1}}}),
        json!({"words": {"en": {"name": "<b>a</b>", "how": "b"}}}),
        json!({"words": {"en": {"name": "a\u{0007}", "how": "b"}}}),
        json!({"words": {"en": {"name": "a".repeat(81), "how": "b"}}}),
        json!({"picture": "not base64!"}),
        json!({"picture": base64::engine::general_purpose::STANDARD.encode(b"GIF89a....")}),
        json!({"picture": webp(64 * 1024 + 1)}),
        json!({"moving": webp(256 * 1024 + 1)}),
        json!({"trophy": "cake"}),
        json!({"trophy": "minecraft:../cake"}),
        json!({"trophy": "a:b:c"}),
        json!({"trophy": "Minecraft:Cake"}),
        json!({"trophy": format!("m:{}", "a".repeat(63))}),
        json!({"trophy": 7}),
    ] {
        assert!(book::read(&one(bad.clone())).is_none(), "{bad}");
    }
}

#[test]
fn versions_are_told_apart() {
    for v in [
        "24w14a",
        "1.21-pre1",
        "1.20.5-rc2",
        "26.1-snapshot-2",
        "1.14 Pre-Release 1",
    ] {
        assert!(facts::snapshot(v), "{v}");
    }
    for v in ["1.21.1", "1.8.9", "b1.7.3", "26.1"] {
        assert!(!facts::snapshot(v), "{v}");
    }
    for v in [
        "1.7.10",
        "1.0",
        "b1.7.3",
        "a1.2.6",
        "c0.30_01c",
        "rd-132211",
        "inf-20100618",
    ] {
        assert!(facts::older(v, 8), "{v}");
    }
    for v in ["1.8", "1.8.9", "1.12.2", "26.1", "24w14a", "1."] {
        assert!(!facts::older(v, 8), "{v}");
    }
}

#[test]
fn days_in_a_row_are_counted_in_the_players_time() {
    let day = 86_400;
    let utc = FixedOffset::east_opt(0).unwrap();
    // Three days, a gap, then two games on one day.
    let games = [0, day, 2 * day + 100, 5 * day, 5 * day + 10];
    assert_eq!(facts::streak(&games, utc), 3);
    assert_eq!(facts::streak(&[], utc), 0);
    // 23:30 and 00:30 UTC are one day three hours east of UTC.
    let east = FixedOffset::east_opt(3 * 3600).unwrap();
    assert_eq!(facts::streak(&[day - 1800, day + 1800], utc), 2);
    assert_eq!(facts::streak(&[day - 1800, day + 1800], east), 1);
}

fn played(version: &str, loader: Option<&str>, hours: u64, mods: &[&str]) -> Played {
    Played {
        id: format!("{version} {loader:?}"),
        version: version.to_owned(),
        loader: loader.map(str::to_owned),
        seconds: hours * 3600,
        mods: mods.iter().map(|m| (*m).to_owned()).collect(),
    }
}

#[test]
fn facts_only_grow() {
    let book = book::built_in();
    let mut store = Store::default();
    let known = Known {
        played: vec![
            played("1.21.1", Some("fabric"), 8, &["create"]),
            played("1.7.10", Some("forge"), 4, &["create"]),
            played("24w14a", None, 0, &[]),
        ],
        games: vec![0, 86_400],
        most_mods: 60,
        account: true,
        friends: Some(2),
        offset: FixedOffset::east_opt(0).unwrap(),
    };
    let values = facts::values(&book, &known, &mut store);
    assert_eq!(values["hours"], 12);
    assert_eq!(values["mod_hours:create"], 12);
    assert_eq!(values["versions"], 3);
    assert_eq!(values["loaders"], 2);
    assert_eq!(values["old_version:8"], 1);
    assert_eq!(values["snapshot"], 1);
    assert_eq!(values["streak"], 2);
    assert_eq!(values["friends"], 2);
    // An installation deleted takes nothing back.
    let less = Known {
        played: vec![played("1.21.1", Some("fabric"), 8, &[])],
        friends: None,
        ..known
    };
    let values = facts::values(&book, &less, &mut store);
    assert_eq!(values["hours"], 12);
    assert_eq!(values["mod_hours:create"], 12);
    assert_eq!(values["versions"], 3);
    assert_eq!(values["loaders"], 2);
    assert_eq!(values["friends"], 2); // Hours in another installation after one was deleted add to what it had.
    let more = Known {
        played: vec![
            played("1.21.1", Some("fabric"), 8, &[]),
            played("1.20.1", Some("forge"), 5, &["create"]),
        ],
        friends: None,
        ..less.clone()
    };
    let values = facts::values(&book, &more, &mut store);
    assert_eq!(values["hours"], 17);
    assert_eq!(values["mod_hours:create"], 17);
}

#[test]
fn event_words_count_toward_their_rule() {
    let book = book::built_in();
    let mut store = Store::default();
    store.heard("world:hosted");
    store.heard("world:solo_opened");
    let values = facts::values(&book, &Known::default(), &mut store);
    assert_eq!(values["event:world:hosted,solo_opened"], 2);
    assert_eq!(values["event:screenshot:sent_gallery,sent_game"], 0);
}

#[test]
fn the_store_stays_bounded_and_counts_what_is_new() {
    let mut store = Store::default();
    let at = |at| Taken {
        at,
        instance: "x".repeat(500),
        world: "World".to_owned(),
    };
    assert!(store.take("minecraft:story/root", at(10)));
    // The first time stays.
    assert!(!store.take("minecraft:story/root", at(20)));
    assert_eq!(store.taken["minecraft:story/root"].at, 10);
    assert_eq!(
        store.taken["minecraft:story/root"].instance.chars().count(),
        100
    );
    store.earned.insert("first_game".to_owned(), 30);
    store.seen_until = 15;
    assert_eq!(store.unseen(), 1);
    store.seen_until = 5;
    assert_eq!(store.unseen(), 2);
    for i in 0..(super::store::MAX_TAKEN + 10) {
        store.take(&format!("m:{i}"), at(1));
    }
    assert_eq!(store.taken.len(), super::store::MAX_TAKEN);
}

#[test]
fn a_broken_store_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
    std::fs::write(dir.path().join("achievements.json"), b"{junk").unwrap();
    assert_eq!(super::store::read(&root), Store::default());
    super::store::change(&root, |s| {
        s.earned.insert("first_game".to_owned(), 1);
        (true, ())
    });
    assert_eq!(super::store::read(&root).earned["first_game"], 1);
    let too_many: serde_json::Map<String, serde_json::Value> =
        (0..1_100).map(|i| (format!("a{i}"), json!(1))).collect();
    std::fs::write(
        dir.path().join("achievements.json"),
        serde_json::to_vec(&json!({ "earned": too_many })).unwrap(),
    )
    .unwrap();
    assert_eq!(super::store::read(&root), Store::default());
}

#[test]
fn the_collection_shows_the_games_tabs_once_and_each_mods_tab_once() {
    let dir = tempfile::tempdir().unwrap();
    let inputs = crate::advancements::tests::inputs(dir.path(), "en");
    let mut store = Store::default();
    for id in [
        "minecraft:story/root",
        "minecraft:story/mine_stone",
        "farmersdelight:main/root",
    ] {
        store.take(
            id,
            Taken {
                at: 1,
                instance: "Survival".to_owned(),
                world: "Island".to_owned(),
            },
        );
    }
    // The same installation twice: its tabs are not doubled.
    let view = super::collection::merge(&[inputs.clone(), inputs], &store);
    assert!(
        view.game
            .tabs
            .iter()
            .all(|t| t.origin == crate::advancements::sources::Origin::Game)
    );
    assert_eq!(view.game.done, 2);
    assert!(view.game.total >= 7);
    assert_eq!(view.mods.tabs.len(), 1);
    assert_eq!(view.mods.done, 1);
    assert!(!view.icons.is_empty());
    // Nothing taken: all there, nothing done.
    let empty = super::collection::merge(
        &[crate::advancements::tests::inputs(dir.path(), "en")],
        &Store::default(),
    );
    assert_eq!((empty.game.done, empty.mods.done), (0, 0));
    assert_eq!(empty.game.total, view.game.total);
}

const AT: i64 = 1_765_000_000;

fn taken(at: i64, world: &str) -> Taken {
    Taken {
        at,
        instance: "Pack".into(),
        world: world.into(),
    }
}

#[test]
fn two_devices_end_with_the_earliest_and_the_largest() {
    use super::account::{bind, take, to_send};
    let mut here = Store::default();
    here.earned.insert("first_game".into(), AT + 50);
    here.facts.insert("games".into(), 3);
    here.facts
        .insert("event:world:hosted,solo_opened".into(), 1);
    here.taken.insert(
        "minecraft:story/mine_stone".into(),
        taken(AT + 5, "Home\u{202E} \n world"),
    );
    here.seen_until = AT;
    assert!(bind(&mut here, "account"));
    assert!(!bind(&mut here, "account"));
    let sent = to_send(&here, &book::built_in(), AT + 100);
    let keys: Vec<&str> = sent.iter().map(|(k, _, _)| k.as_str()).collect();
    assert_eq!(
        keys,
        [
            "earned/first_game",
            "fact/event:world:hosted,solo_opened",
            "fact/games",
            "seen",
            "taken/minecraft:story/mine_stone",
        ]
    );
    // Names go as the service keeps them.
    assert_eq!(sent[4].2["world"], "Home world");
    // What the other device has comes in where it is earlier or larger.
    assert!(take(&mut here, "earned/first_game", &json!(AT)));
    assert!(!take(&mut here, "fact/games", &json!(2)));
    assert!(take(&mut here, "seen", &json!(AT + 9)));
    assert!(take(
        &mut here,
        "taken/create:root",
        &json!({ "at": AT, "instance": "Create", "world": "W" })
    ));
    assert!(!take(
        &mut here,
        "taken/../x",
        &json!({ "at": AT, "instance": "", "world": "" })
    ));
    assert!(!take(&mut here, "earned/x", &json!("soon")));
    assert_eq!(here.earned["first_game"], AT);
    assert_eq!(here.seen_until, AT + 9);
    // Only what the account does not have yet, or has worse, goes again.
    let again: Vec<String> = to_send(&here, &book::built_in(), AT + 100)
        .into_iter()
        .map(|i| i.0)
        .collect();
    assert_eq!(
        again,
        [
            "fact/event:world:hosted,solo_opened",
            "fact/games",
            "taken/minecraft:story/mine_stone"
        ]
    );
    // A whole tab goes as `tab/<root>`, and comes back where earlier.
    assert!(here.whole_tab("minecraft:end/root", AT + 7));
    assert!(!here.whole_tab("minecraft:end/root", AT + 8));
    assert!(
        to_send(&here, &book::built_in(), AT + 100)
            .iter()
            .any(|(k, rank, _)| k == "tab/minecraft:end/root" && *rank == AT + 7)
    );
    assert!(take(&mut here, "tab/minecraft:end/root", &json!(AT + 1)));
    assert!(!take(&mut here, "tab/minecraft:end/root", &json!(AT + 3)));
    assert!(!take(&mut here, "tab/../x", &json!(AT)));
    assert_eq!(here.tabs["minecraft:end/root"], AT + 1);
    // Another account starts over with this computer's own alone: what the
    // first account brought from its other devices goes back.
    assert!(bind(&mut here, "other"));
    assert_eq!(here.rev, 0);
    let again: Vec<String> = to_send(&here, &book::built_in(), AT + 100)
        .into_iter()
        .map(|i| i.0)
        .collect();
    assert_eq!(
        again,
        [
            "earned/first_game",
            "fact/event:world:hosted,solo_opened",
            "fact/games",
            "seen",
            "taken/minecraft:story/mine_stone",
        ]
    );
    assert_eq!(here.earned["first_game"], AT + 50);
    assert_eq!(here.seen_until, AT);
    assert!(!here.taken.contains_key("create:root"));
    assert!(here.tabs.is_empty() && here.pulled.is_empty());
}

#[test]
fn what_this_computer_did_itself_stays_when_the_account_goes() {
    use super::account::{bind, take};
    let mut here = Store::default();
    here.facts.insert("games".into(), 3);
    here.taken
        .insert("minecraft:story/root".into(), taken(AT + 20, "Mine"));
    assert!(bind(&mut here, "account"));
    // The account's other devices played more and took it earlier.
    assert!(take(&mut here, "fact/games", &json!(100)));
    assert!(take(
        &mut here,
        "taken/minecraft:story/root",
        &json!({ "at": AT, "instance": "Theirs", "world": "Secret" })
    ));
    assert!(take(
        &mut here,
        "taken/minecraft:nether/root",
        &json!({ "at": AT, "instance": "Theirs", "world": "Secret" })
    ));
    assert!(take(&mut here, "earned/hours_100", &json!(AT)));
    assert_eq!(here.own_fact("games"), Some(3));
    // Then this computer played a little more and took one itself.
    assert_eq!(here.raise("games", 5), 100);
    assert_eq!(here.own_fact("games"), Some(5));
    assert!(!here.take("minecraft:nether/root", taken(AT + 40, "Mine")));
    // Signed out: this computer keeps its own, and nothing of the account's.
    here.forget_account();
    assert_eq!(here.facts["games"], 5);
    assert_eq!(here.taken["minecraft:story/root"], taken(AT + 20, "Mine"));
    assert_eq!(here.taken["minecraft:nether/root"], taken(AT + 40, "Mine"));
    assert!(!here.earned.contains_key("hours_100"));
    assert!(here.account.is_empty() && here.sent.is_empty());
    // Reached here on its own, a fact is this computer's again.
    assert!(take(&mut here, "fact/games", &json!(100)));
    assert_eq!(here.raise("games", 100), 100);
    assert_eq!(here.own_fact("games"), None);
}

#[test]
fn one_given_by_hand_is_never_sent_even_when_kept_as_earned() {
    use super::account::to_send;
    let mut here = Store::default();
    here.earned.insert("beta_tester".into(), AT);
    here.earned.insert("first_game".into(), AT);
    let keys: Vec<String> = to_send(&here, &book::built_in(), AT + 10)
        .into_iter()
        .map(|i| i.0)
        .collect();
    assert_eq!(keys, ["earned/first_game"]);
}

#[test]
fn what_the_service_refuses_never_goes() {
    use super::account::to_send;
    let mut here = Store::default();
    here.earned.insert("Bad".into(), AT);
    here.earned.insert("later".into(), AT + 10 * 86_400);
    here.earned.insert("old".into(), 1);
    here.taken.insert("no_colon".into(), taken(AT, ""));
    here.facts.insert("a::b".into(), 1);
    let sent = to_send(&here, &book::built_in(), AT);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "earned/old");
    assert_eq!(sent[0].1, 1_577_836_800);
}

#[test]
fn sends_stay_small() {
    use super::account::batches;
    let items: Vec<(String, i64, serde_json::Value)> = (0..1_000)
        .map(|n| {
            (
                format!("taken/mod:a/{n}"),
                AT,
                json!({ "at": AT, "instance": "i".repeat(100), "world": "w".repeat(100) }),
            )
        })
        .collect();
    let sends = batches(&items);
    assert_eq!(sends.iter().map(Vec::len).sum::<usize>(), 1_000);
    for send in &sends {
        let body = json!({ "items": send.iter().map(|(k, _, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>() });
        assert!(body.to_string().len() < 30 * 1024);
        assert!(send.len() <= 500);
    }
}

#[test]
fn a_refused_show_by_the_nick_names_why() {
    use super::account::show_refused;
    use crate::friends::FriendsProblem as F;
    let error = |word: &str| json!({ "error": word });
    assert_eq!(
        show_refused(403, &error("email_not_confirmed")),
        F::EmailNotConfirmed
    );
    assert_eq!(show_refused(429, &error("limit")), F::TooMany);
    assert_eq!(show_refused(409, &error("held")), F::Invalid);
    assert_eq!(show_refused(401, &json!(null)), F::SignedOut);
    for (status, body) in [(403, error("ban")), (403, json!("<b>")), (500, json!([]))] {
        assert_eq!(show_refused(status, &body), F::Server);
    }
}

#[test]
fn one_given_by_hand_comes_with_the_account_and_goes_when_taken_back() {
    use super::account::{bind, showable, take, to_send};
    let book = book::built_in();
    let hand: Vec<&str> = book
        .items()
        .filter(|i| i.rule == Rule::Hand)
        .map(|i| i.id.as_str())
        .collect();
    assert!(hand.contains(&"beta_tester"));
    let mut here = Store::default();
    bind(&mut here, "account");
    here.earned.insert("first_game".into(), AT);
    assert!(!showable(&here, &book, &["beta_tester".into()]));
    assert!(take(
        &mut here,
        "grant/beta_tester",
        &json!({ "at": AT + 5 })
    ));
    assert!(!take(
        &mut here,
        "grant/beta_tester",
        &json!({ "at": AT + 5 })
    ));
    assert!(!take(&mut here, "grant/Bad", &json!({ "at": AT })));
    assert_eq!(here.held("beta_tester"), Some(AT + 5));
    assert_eq!(here.unseen(), 2);
    // Never sent back: only the team gives it.
    assert!(
        to_send(&here, &book::built_in(), AT + 10)
            .iter()
            .all(|(k, _, _)| !k.starts_with("grant/"))
    );
    assert!(showable(
        &here,
        &book,
        &["beta_tester".into(), "first_game".into()]
    ));
    assert!(!showable(
        &here,
        &book,
        &["beta_tester".into(), "beta_tester".into()]
    ));
    assert!(!showable(&here, &book, &["hours_100".into()]));
    assert!(!showable(&here, &book, &["not_in_book".into()]));
    here.earned.insert("hours_10".into(), AT);
    here.earned.insert("friend".into(), AT);
    assert!(!showable(
        &here,
        &book,
        &[
            "beta_tester".into(),
            "first_game".into(),
            "hours_10".into(),
            "friend".into()
        ]
    ));
    assert!(showable(&here, &book, &[]));
    // Taken back.
    assert!(take(
        &mut here,
        "grant/beta_tester",
        &json!({ "revoked": true })
    ));
    assert_eq!(here.held("beta_tester"), None);
    // Another account brings its own.
    assert!(take(&mut here, "grant/blogger", &json!({ "at": AT })));
    bind(&mut here, "other");
    assert!(here.granted.is_empty());
}

#[test]
fn a_hand_rule_takes_nothing_else() {
    let book = book::read(&json!({
        "groups": [{ "id": "special", "items": [
            { "id": "beta_tester", "icon": "react_medal", "rule": { "kind": "hand" } }
        ]}]
    }))
    .unwrap();
    assert_eq!(book.items().next().unwrap().rule, Rule::Hand);
    assert!(
        book::read(&json!({
            "groups": [{ "id": "special", "items": [
                { "id": "x", "icon": "react_medal", "rule": { "kind": "hand", "count": 1 } }
            ]}]
        }))
        .is_none()
    );
}

#[test]
fn taking_past_the_caps_never_breaks_the_store() {
    use super::account::take;
    use super::store::{MAX_ENTRIES, MAX_SENT};

    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
    super::store::change(&root, |s| {
        for i in 0..=MAX_ENTRIES + 5 {
            take(s, &format!("earned/ach_{i}"), &json!(AT));
        }
        assert_eq!(s.earned.len(), MAX_ENTRIES);
        assert!(take(s, "earned/ach_0", &json!(AT - 10)));
        assert_eq!(s.earned["ach_0"], AT - 10);

        for i in 0..=MAX_SENT + 5 {
            take(s, &format!("fact/f_{i}"), &json!(1));
        }
        assert_eq!(s.sent.len(), MAX_SENT);
        assert!(take(s, "fact/f_0", &json!(2)));
        assert_eq!(s.sent["fact/f_0"], 2);
        (true, ())
    });

    let reloaded = super::store::read(&root);
    assert_eq!(reloaded.earned.len(), MAX_ENTRIES);
    assert_eq!(reloaded.earned["ach_0"], AT - 10);
    assert_eq!(reloaded.sent.len(), MAX_SENT);
    assert_eq!(reloaded.sent["fact/f_0"], 2);
}

#[test]
fn oversized_tabs_in_store_file_are_rejected_and_unsent_tabs_are_detected() {
    use super::store::MAX_ENTRIES;

    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();

    // 1. Writing MAX_ENTRIES + 1 tabs directly on disk must fail Store::sound() and reset to empty.
    let mut bad = Store::default();
    for i in 0..=MAX_ENTRIES {
        bad.tabs.insert(format!("minecraft:tab_{i}/root"), AT);
    }
    std::fs::write(
        root.path().join("achievements.json"),
        serde_json::to_vec(&bad).unwrap(),
    )
    .unwrap();
    assert!(super::store::read(&root).tabs.is_empty());

    // 2. A valid recorded tab is flagged as unsent until `sent` records `tab/<root>`.
    super::store::change(&root, |s| (s.whole_tab("minecraft:story/root", AT), ()));
    assert!(super::account::has_unsent_tabs(&root));
    super::store::change(&root, |s| {
        s.sent.insert("tab/minecraft:story/root".to_owned(), AT);
        (true, ())
    });
    assert!(!super::account::has_unsent_tabs(&root));
}

/// The signed copy says `hand` for them, since older launchers know no other word.
#[test]
fn an_invited_friends_rule_comes_back_from_the_built_in_book() {
    let signed: serde_json::Value = {
        let mut book: serde_json::Value =
            serde_json::from_str(include_str!("../../../shared/achievements.json")).unwrap();
        for group in book["groups"].as_array_mut().unwrap() {
            for item in group["items"].as_array_mut().unwrap() {
                if item["rule"]["kind"] == "invites" {
                    item["rule"] = json!({ "kind": "hand" });
                }
            }
        }
        book
    };
    let book = book::with_invites(book::read(&signed).unwrap());
    let rule = |id: &str| book.items().find(|i| i.id == id).unwrap().rule.clone();
    assert_eq!(rule("invite_friend"), Rule::Invites(1));
    assert_eq!(rule("invite_friends_3"), Rule::Invites(3));
    assert_eq!(rule("invite_friends_5"), Rule::Invites(5));
    assert_eq!(rule("beta_tester"), Rule::Hand);
    // Only the rule `invites` comes back: another one the server gives by hand stays so.
    let mut signed: serde_json::Value =
        serde_json::from_str(include_str!("../../../shared/achievements.json")).unwrap();
    let mut turned = None;
    for item in signed["groups"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|g| g["items"].as_array_mut().unwrap())
    {
        if turned.is_none()
            && !["hand", "invites"].contains(&item["rule"]["kind"].as_str().unwrap())
        {
            item["rule"] = json!({ "kind": "hand" });
            turned = item["id"].as_str().map(str::to_owned);
        }
    }
    let turned = turned.unwrap();
    let book = book::with_invites(book::read(&signed).unwrap());
    let item = book.items().find(|i| i.id == turned).unwrap();
    assert_eq!(item.rule, Rule::Hand);
}

#[test]
fn an_invited_friends_reward_is_news_once() {
    use super::account::{bind, take, to_send};
    let book = book::built_in();
    let mut here = Store::default();
    bind(&mut here, "account");
    assert!(super::news(&book, &mut here).is_empty());
    assert!(take(&mut here, "fact/invites", &json!(3)));
    assert!(
        super::news(&book, &mut here).is_empty(),
        "the number alone gives nothing"
    );
    assert!(take(&mut here, "grant/invite_friend", &json!({ "at": AT })));
    // One the team gives stays quiet, as before.
    assert!(take(&mut here, "grant/beta_tester", &json!({ "at": AT })));
    let news = super::news(&book, &mut here);
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].id, "invite_friend");
    assert!(super::news(&book, &mut here).is_empty());
    // Seen on another device of the account.
    assert!(take(
        &mut here,
        "grant/invite_friends_3",
        &json!({ "at": AT + 1 })
    ));
    here.seen_until = AT + 1;
    assert!(super::news(&book, &mut here).is_empty());
    // Never sent as earned here.
    here.earned.insert("invite_friends_5".into(), AT);
    assert!(
        to_send(&here, &book, AT + 10)
            .iter()
            .all(|(k, _, _)| !k.contains("invite_friend"))
    );
}
