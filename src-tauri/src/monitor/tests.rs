use serde_json::{Value, json};
use url::Url;

use super::*;

fn good() -> Value {
    json!({
        "id": "7",
        "name": "Block Town",
        "address": "play.example.net",
        "oldest": "1.20.1",
        "newest": "1.21.11",
        "langs": ["ru", "en"],
        "tags": ["survival", "economy"],
        "modded": false,
        "verified": true,
        "icon": "a".repeat(64),
        "banner": "b".repeat(64),
        "up": true,
        "online": 37,
        "max": 200,
        "licensed": false,
        "votes": 12,
        "uptime": 98,
        "added": 1_800_000_000,
    })
}

fn with(key: &str, value: Value) -> Value {
    let mut line = good();
    line[key] = value;
    line
}

#[test]
fn a_good_line_is_read() {
    let (s, pictures) = server(&good()).unwrap();
    assert_eq!(s.address, "play.example.net");
    assert_eq!(s.langs, ["ru", "en"]);
    assert_eq!(
        (s.online, s.max, s.votes, s.uptime),
        (Some(37), Some(200), 12, Some(98))
    );
    assert_eq!(pictures.icon.unwrap(), "a".repeat(64));
    assert_eq!(s.icon, None, "pictures come after");
    // Keys the launcher does not know yet are left out, the line stays.
    let newer = with(
        "tags",
        json!(["space", "pvp", "pvp", "rpg", "quests", "skyblock"]),
    );
    assert_eq!(server(&newer).unwrap().0.tags, ["pvp", "rpg", "quests"]);
    let quiet = with("online", Value::Null);
    assert_eq!(server(&quiet).unwrap().0.online, None);
    let unknown = with("licensed", Value::Null);
    assert_eq!(server(&unknown).unwrap().0.licensed, None);
}

#[test]
fn a_line_that_breaks_a_rule_is_left_out() {
    for (key, value) in [
        ("id", json!("../1")),
        ("id", json!(7)),
        ("id", json!("0")),
        ("id", json!("1234567890123")),
        ("name", json!("")),
        ("name", json!("x".repeat(41))),
        ("name", json!("a\u{202E}b")),
        ("name", json!(" padded")),
        ("address", json!("--server evil")),
        ("address", json!("evil.example; rm -rf /")),
        ("address", json!(" play.example.net")),
        ("address", json!("play.example.net:0")),
        ("oldest", json!("../../x")),
        ("newest", json!("bad id")),
        ("langs", json!("ru")),
        ("langs", json!([1])),
        ("tags", json!({ "a": 1 })),
        ("modded", json!("no")),
        ("verified", json!(1)),
        ("icon", json!("../x")),
        ("icon", json!("A".repeat(64))),
        ("banner", json!(1)),
        ("up", json!("yes")),
        ("up", Value::Null),
        ("online", json!(-1)),
        ("max", json!(1e12)),
        ("licensed", json!("yes")),
        ("votes", json!(-3)),
        ("uptime", json!(101)),
        ("added", json!(0)),
        ("added", json!("today")),
    ] {
        assert!(
            server(&with(key, value.clone())).is_none(),
            "{key}: {value}"
        );
    }
}

#[test]
fn a_page_is_bounded_and_each_server_comes_once() {
    let lines: Vec<Value> = (1..80).map(|i| with("id", json!(i.to_string()))).collect();
    let answer = json!({ "servers": lines, "total": 79, "page": 1, "pages": 3 });
    let (servers, total, number, pages) = page(&answer).unwrap();
    assert_eq!((servers.len(), total, number, pages), (PER_PAGE, 79, 1, 3));
    let twice = json!({ "servers": [good(), good(), with("id", json!("x"))], "total": 3, "page": 1, "pages": 1 });
    assert_eq!(page(&twice).unwrap().0.len(), 1);
    for junk in [
        json!({}),
        json!({ "servers": "x", "total": 1, "page": 1, "pages": 1 }),
        json!({ "servers": [], "total": -1, "page": 1, "pages": 1 }),
        json!({ "servers": [], "total": 1, "page": 0, "pages": 1 }),
        json!({ "servers": [], "total": 1, "page": 51, "pages": 1 }),
    ] {
        assert!(page(&junk).is_none(), "{junk}");
    }
}

#[test]
fn the_menu_holds_the_known_categories_only() {
    let answer = json!({ "categories": [
        { "key": "all", "count": 40 },
        { "key": "pvp", "count": 7 },
        { "key": "<script>", "count": 9 },
        { "key": "survival", "count": -1 },
    ] });
    let menu = categories(&answer).unwrap();
    assert_eq!(menu.len(), CATEGORIES.len());
    assert_eq!(menu[0].key, "all");
    assert_eq!(menu[0].count, 40);
    assert!(menu.iter().any(|c| c.key == "pvp" && c.count == 7));
    assert!(menu.iter().all(|c| c.key != "<script>"));
    assert!(menu.iter().any(|c| c.key == "survival" && c.count == 0));
    assert!(categories(&json!({ "categories": "x" })).is_none());
}

#[test]
fn a_server_in_full_is_read() {
    let mut value = good();
    value["text"] = json!("Survival.\nEvents on weekends.");
    value["hours"] = json!([{ "at": 1_800_000_000, "up": true, "online": 30 }, { "at": 1_800_003_600, "up": false, "online": null }]);
    value["versions"] = json!(["1.21.11", "1.21.4", "1.20.1"]);
    value["rank"] = json!({ "category": "survival", "place": 3 });
    let (d, _) = details(&value).unwrap();
    assert_eq!(d.hours.len(), 2);
    assert_eq!((d.category.as_str(), d.place), ("survival", 3));
    for (key, junk) in [
        ("text", json!("see https://evil.example")),
        ("text", json!("a\nb\nc\nd")),
        ("hours", json!([{ "at": 1, "up": "yes" }])),
        ("versions", json!(["1.21.4", "1.21.4"])),
        ("versions", json!(["bad id"])),
        ("rank", json!({ "category": "space", "place": 1 })),
        ("rank", json!({ "category": "pvp", "place": -1 })),
    ] {
        let mut bad = value.clone();
        bad[key] = junk.clone();
        assert!(details(&bad).is_none(), "{key}: {junk}");
    }
}

#[test]
fn the_query_is_checked_before_it_is_sent() {
    let q = MonitorQuery {
        category: "pvp".into(),
        version: "1.21.4".into(),
        lang: "ru".into(),
        licensed: Some(false),
        online: true,
        verified: false,
        search: "  block   town&x=1 ".into(),
        sort: "votes".into(),
        page: 2,
        // For this launcher alone: not in the query below.
        keep: Some("1".into()),
    };
    assert_eq!(
        q.to_query().unwrap(),
        "cat=pvp&version=1.21.4&lang=ru&licensed=no&online=1&verified=0&q=block%20town%26x%3D1&sort=votes&page=2"
    );
    assert!(
        MonitorQuery::default()
            .to_query()
            .unwrap()
            .starts_with("cat=all&")
    );
    assert!(
        MonitorQuery {
            lang: "pt-BR".into(),
            ..Default::default()
        }
        .to_query()
        .unwrap()
        .contains("lang=pt-BR")
    );
    for bad in [
        MonitorQuery {
            category: "space".into(),
            ..Default::default()
        },
        MonitorQuery {
            version: "../x".into(),
            ..Default::default()
        },
        MonitorQuery {
            lang: "xx".into(),
            ..Default::default()
        },
        MonitorQuery {
            sort: "random".into(),
            ..Default::default()
        },
        MonitorQuery {
            page: 51,
            ..Default::default()
        },
        MonitorQuery {
            search: "x".repeat(65),
            ..Default::default()
        },
        MonitorQuery {
            search: "a\u{202E}b".into(),
            ..Default::default()
        },
        MonitorQuery {
            search: "a\u{0}b".into(),
            ..Default::default()
        },
    ] {
        assert!(bad.to_query().is_err(), "{bad:?}");
    }
    // The interface sends nothing else.
    assert!(
        serde_json::from_value::<MonitorQuery>(json!({ "category": "pvp", "url": "x" })).is_err()
    );
}

fn ad(id: &str, address: &str, tags: &[&str]) -> ServerAd {
    ServerAd {
        id: id.into(),
        name: format!("Ad {id}"),
        address: address.into(),
        text: "An ad.".into(),
        version: "1.21.4".into(),
        versions: vec!["1.21.4".into(), "1.20.1".into()],
        icon: None,
        up: Some(true),
        online: Some(5),
        max: Some(50),
        starts_at: None,
        ends_at: i64::MAX,
        weight: 10,
        erid: None,
        banner: None,
        licensed: Some(false),
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        vetted: false,
    }
}

#[test]
fn fitting_ads_head_the_first_page_and_their_servers_are_not_repeated() {
    let (line, _) = server(&with("address", json!("Ads.Example.net"))).unwrap();
    let (other, _) = server(&with("id", json!("8"))).unwrap();
    let first = MonitorPage {
        servers: vec![line, other],
        ads: Vec::new(),
        total: 2,
        page: 1,
        pages: 1,
        moved: 0,
    };
    let ads = [
        ad("1", "ads.example.net", &["survival"]),
        ad("2", "two.example.net", &["pvp"]),
        ad("3", "three.example.net", &["smp"]),
        ad("4", "four.example.net", &["survival"]),
    ];
    let survival = MonitorQuery {
        category: "survival".into(),
        ..Default::default()
    };
    let shown = with_ads(first.clone(), &ads, &survival);
    assert_eq!(
        shown.ads.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["1", "3"]
    );
    assert_eq!(
        shown.servers.len(),
        1,
        "the advertised address is not repeated"
    );
    assert_eq!(
        shown.moved, 1,
        "the count still covers the advertised server"
    );
    // A server a link opens keeps its row beside its ad.
    let linked = MonitorQuery {
        keep: Some(first.servers[0].id.clone()),
        ..survival
    };
    let shown = with_ads(first.clone(), &ads, &linked);
    assert_eq!((shown.servers.len(), shown.moved), (2, 0));
    assert_eq!(shown.ads.len(), 2);
    let newer = MonitorQuery {
        version: "1.21.11".into(),
        ..Default::default()
    };
    assert!(with_ads(first.clone(), &ads, &newer).ads.is_empty());
    let licensed = MonitorQuery {
        licensed: Some(true),
        ..Default::default()
    };
    assert!(with_ads(first.clone(), &ads, &licensed).ads.is_empty());
    let mut second = first;
    second.page = 2;
    assert!(
        with_ads(second, &ads, &MonitorQuery::default())
            .ads
            .is_empty()
    );
}

#[test]
fn only_our_service_is_asked() {
    let ok = |url: &str| SourcePolicy::Monitor.allows(&Url::parse(url).unwrap());
    assert!(ok("https://monitor.lapi.sh/v1/listings?cat=all"));
    assert!(!ok("https://play.example.net/"));
    assert!(!ok("https://servers.lapi.sh/v1/ads"));
    assert!(!ok("http://monitor.lapi.sh/v1/listings"));
    assert!(!ok("https://monitor.lapi.sh.evil.example/v1/listings"));
    assert!(!SourcePolicy::Monitor.mirrored());
}

#[cfg(dev_tree)]
#[test]
fn the_categories_match_the_service() {
    let service = include_str!("../../../services/monitor/src/catalog.rs");
    for (key, tags) in CATEGORIES {
        let line = format!(
            "(\"{key}\", &[{}]),",
            tags.iter()
                .map(|t| format!("\"{t}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
        assert!(service.contains(&line), "{line}");
    }
}

fn uuid(n: u8) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn with_builds() -> Value {
    let mut value = good();
    value["text"] = json!("Survival.");
    value["hours"] = json!([]);
    value["versions"] = json!(["1.21.1"]);
    value["rank"] = json!({ "category": "survival", "place": 3 });
    value["buildCount"] = json!(2);
    value["builds"] = json!([
        { "n": 2, "name": "Lite", "kind": "code", "source": "k7qm-3xrp", "version": null,
          "game": "1.21.1", "loader": "neoforge", "weak": true, "main": false, "picture": null },
        { "n": 1, "name": "Full", "kind": "pack", "source": "all-the-mods", "version": uuid(3),
          "game": "1.21.1", "loader": "neoforge", "weak": false, "main": true,
          "picture": "c".repeat(64) },
    ]);
    value["join"] = json!({ "now": true, "check": false, "banned": ["freecam", uuid(9)] });
    value
}

#[test]
fn the_builds_of_a_verified_server_are_read_in_order() {
    let (d, pictures) = details(&with_builds()).unwrap();
    assert_eq!(d.server.build_count, 2);
    assert_eq!(d.builds.iter().map(|b| b.n).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(
        (d.builds[0].kind, d.builds[0].source.as_str()),
        (BuildKind::Pack, "all-the-mods")
    );
    assert_eq!(d.builds[0].version.as_deref(), Some(uuid(3).as_str()));
    // A code is read as the catalog takes it.
    assert_eq!(
        (d.builds[1].kind, d.builds[1].source.as_str()),
        (BuildKind::Code, "K7QM3XRP")
    );
    assert!(d.builds[1].weak && !d.builds[1].main && d.builds[0].main);
    assert_eq!(pictures.builds, [Some("c".repeat(64)), None]);
    assert_eq!(d.join.banned, ["freecam".to_owned(), uuid(9)]);
    assert!(d.join.now && !d.join.check);
    // An owner who has not proved the address theirs gives no builds.
    let mut unproved = with_builds();
    unproved["verified"] = json!(false);
    let (d, pictures) = details(&unproved).unwrap();
    assert!(d.builds.is_empty() && d.join.banned.is_empty() && pictures.builds.is_empty());
    // None given: none.
    let mut none = with_builds();
    none.as_object_mut().unwrap().remove("builds");
    none.as_object_mut().unwrap().remove("join");
    assert!(details(&none).unwrap().0.builds.is_empty());
}

#[test]
fn one_build_is_main_and_the_others_play_its_game() {
    let mut value = with_builds();
    value["builds"][1]["main"] = json!(false);
    let (d, _) = details(&value).unwrap();
    assert_eq!(
        d.builds.iter().map(|b| b.main).collect::<Vec<_>>(),
        [true, false]
    );
    value["builds"][0]["main"] = json!(true);
    value["builds"][1]["main"] = json!(true);
    let (d, _) = details(&value).unwrap();
    assert_eq!(d.builds.iter().filter(|b| b.main).count(), 1);
    // A build on another game is left out, the main one stays.
    let mut other = with_builds();
    other["builds"][0]["game"] = json!("1.21.4");
    let (d, pictures) = details(&other).unwrap();
    assert_eq!(d.builds.iter().map(|b| b.n).collect::<Vec<_>>(), [1]);
    assert_eq!(pictures.builds.len(), 1);
}

#[test]
fn builds_that_break_a_rule_are_left_out_together() {
    let build = |key: &str, junk: Value| {
        let mut value = with_builds();
        value["builds"][1][key] = junk;
        value
    };
    let mut cases = vec![
        build("n", json!(5)),
        build("n", json!(2)),
        build("n", json!("1")),
        build("name", json!("")),
        build("name", json!(" Full")),
        build("name", json!("x".repeat(25))),
        build("name", json!("Fu\u{202e}ll")),
        build("name", json!("Fu\nll")),
        build("kind", json!("file")),
        build("source", json!("../../etc")),
        build("source", json!("a b")),
        build("source", json!("x".repeat(65))),
        build("version", json!("<script>")),
        build("version", json!(3)),
        build("main", json!("yes")),
        build("weak", json!(1)),
        build("picture", json!("../icon")),
        build("game", json!("1.21 1")),
        build("loader", json!("optifine")),
        build("loader", json!("rift")),
    ];
    let mut code = with_builds();
    code["builds"][0]["source"] = json!("not a code");
    cases.push(code);
    let mut many = with_builds();
    many["builds"] = json!(
        (1..=5)
            .map(|n| {
                let mut b = with_builds()["builds"][1].clone();
                b["n"] = json!(n);
                b
            })
            .collect::<Vec<_>>()
    );
    cases.push(many);
    let mut list = with_builds();
    list["builds"] = json!({ "n": 1 });
    cases.push(list);
    for junk in [
        json!({ "banned": ["freecam", "freecam"] }),
        json!({ "banned": ["evil/../x"] }),
        json!({ "banned": (0..51).map(uuid).collect::<Vec<_>>() }),
        json!({ "banned": "freecam" }),
        json!({ "now": "yes" }),
    ] {
        let mut join = with_builds();
        join["join"] = junk;
        cases.push(join);
    }
    for case in cases {
        let (d, _) = details(&case).expect("the card stays");
        assert!(d.builds.is_empty() && d.join.banned.is_empty(), "{case}");
    }
    // A count that breaks the rules shows none; the line stays.
    for junk in [json!(5), json!(-1), json!("2")] {
        assert_eq!(server(&with("buildCount", junk)).unwrap().0.build_count, 0);
    }
}
