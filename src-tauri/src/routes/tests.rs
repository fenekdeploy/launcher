use base64::Engine as _;

use super::*;

struct Keys {
    pk: minisign::PublicKey,
    sk: minisign::SecretKey,
}

fn b64(text: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(text)
}

fn keys() -> Keys {
    let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    Keys {
        pk: pair.pk,
        sk: pair.sk,
    }
}

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

fn list_json(serial: u64, expires: u64) -> String {
    serde_json::json!({
        "kind": "routes",
        "serial": serial,
        "expires": expires,
        "edges": [
            {"id": "eu", "label": "europe", "services": ["oauth", "friends", "upd"]},
            {"id": "cn", "label": "asia", "services": ["mirror", "upd"]},
        ],
    })
    .to_string()
}

impl Keys {
    fn public(&self) -> String {
        b64(&self.pk.to_box().unwrap().to_string())
    }

    /// An envelope as the update service's `routes-list` makes it; `comment` is the
    /// trusted comment.
    fn envelope(&self, list: &str, comment: &str) -> Vec<u8> {
        let signature = minisign::sign(
            Some(&self.pk),
            &self.sk,
            list.as_bytes(),
            Some(comment),
            None,
        )
        .unwrap();
        serde_json::to_vec(&serde_json::json!({
            "list": list,
            "signature": b64(&signature.to_string()),
        }))
        .unwrap()
    }

    fn signed(&self, serial: u64, expires: u64) -> Vec<u8> {
        self.envelope(
            &list_json(serial, expires),
            &format!("timestamp:{serial}\tfile:routes.json\tkind:routes\tserial:{serial}"),
        )
    }
}

fn state(list: List) -> State {
    State::new(list)
}

fn two_edges() -> List {
    let keys = keys();
    verify(&keys.public(), &keys.signed(NOW, NOW + 120 * DAY), NOW + 1).unwrap()
}

#[test]
fn the_built_in_list_is_valid() {
    let data: ListData = serde_json::from_str(include_str!("../../../shared/routes.json")).unwrap();
    assert!(data.kind.is_none() && data.serial == 0 && data.expires.is_none());
    assert!(data.check().is_some());
    assert_eq!(built_in().serial, 0);
}

#[test]
fn a_signed_list_verifies() {
    let list = two_edges();
    assert_eq!(list.serial, NOW);
    assert_eq!(list.edges.len(), 2);
    assert_eq!(
        list.edges[0].services,
        [Service::Oauth, Service::Friends, Service::Upd]
    );
    assert_eq!(list.edges[1].label, "asia");
}

#[test]
fn nothing_else_passes_as_a_list() {
    let keys = keys();
    let good = keys.signed(NOW, NOW + 120 * DAY);
    // Another key, expired, too long, a changed list.
    assert!(verify(&self::keys().public(), &good, NOW + 1).is_none());
    assert!(verify(&keys.public(), &good, NOW + 120 * DAY).is_none());
    assert!(verify(&keys.public(), &keys.signed(NOW, NOW + 121 * DAY), NOW + 1).is_none());
    assert!(verify(&keys.public(), &keys.signed(NOW, NOW), NOW - 1).is_none());
    let mut changed: serde_json::Value = serde_json::from_slice(&good).unwrap();
    changed["list"] = list_json(NOW, NOW + 120 * DAY)
        .replace("\"eu\"", "\"ev\"")
        .into();
    assert!(
        verify(
            &keys.public(),
            &serde_json::to_vec(&changed).unwrap(),
            NOW + 1
        )
        .is_none()
    );
    // Other files the update key signs, and comments that do not name it.
    for comment in [
        format!("timestamp:1\tfile:routes.json\tkind:skins-mod\tserial:{NOW}"),
        format!(
            "timestamp:1\tfile:routes.json\tkind:routes\tserial:{}",
            NOW + 1
        ),
        "timestamp:1\tfile:launcher.tar.gz\tversion:1.0.0".to_owned(),
        String::new(),
    ] {
        let bytes = keys.envelope(&list_json(NOW, NOW + 120 * DAY), &comment);
        assert!(
            verify(&keys.public(), &bytes, NOW + 1).is_none(),
            "{comment}"
        );
    }
    // The list itself says another kind, or no time to hold.
    let other = list_json(NOW, NOW + DAY).replace("\"routes\"", "\"skins-mod\"");
    let comment = format!("timestamp:1\tfile:routes.json\tkind:routes\tserial:{NOW}");
    assert!(verify(&keys.public(), &keys.envelope(&other, &comment), NOW + 1).is_none());
    let built = include_str!("../../../shared/routes.json");
    assert!(
        verify(
            &keys.public(),
            &keys.envelope(built, "kind:routes\tserial:0"),
            1
        )
        .is_none()
    );
    // Junk.
    for junk in [&b""[..], b"{}", b"null", b"[]", &[b'{'; 20_000][..]] {
        assert!(verify(&keys.public(), junk, NOW + 1).is_none());
    }
}

#[test]
fn junk_edges_are_refused() {
    let keys = keys();
    let comment = format!("timestamp:1\tfile:routes.json\tkind:routes\tserial:{NOW}");
    let edge = |edge: serde_json::Value| {
        serde_json::json!({"kind": "routes", "serial": NOW, "expires": NOW + DAY, "edges": [edge]})
            .to_string()
    };
    for bad in [
        serde_json::json!({"id": "EU", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "e", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "europeasia", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "e.u", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "evil.com", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "admin", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "cache", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "mods", "label": "europe", "services": ["upd"]}),
        serde_json::json!({"id": "eu", "label": "Europe", "services": ["upd"]}),
        serde_json::json!({"id": "eu", "label": "europe<b>", "services": ["upd"]}),
        serde_json::json!({"id": "eu", "label": "europe", "services": []}),
        serde_json::json!({"id": "eu", "label": "europe", "services": ["admin"]}),
        serde_json::json!({"id": "eu", "label": "europe", "services": ["upd", "upd"]}),
        serde_json::json!({"id": "eu", "label": "europe", "services": ["upd.evil.com"]}),
        serde_json::json!({"id": "eu", "label": "europe", "services": ["upd"], "host": "evil.com"}),
    ] {
        let bytes = keys.envelope(&edge(bad.clone()), &comment);
        assert!(verify(&keys.public(), &bytes, NOW + 1).is_none(), "{bad}");
    }
    let twice =
        serde_json::json!({"kind": "routes", "serial": NOW, "expires": NOW + DAY, "edges": [
            {"id": "eu", "label": "europe", "services": ["upd"]},
            {"id": "eu", "label": "asia", "services": ["upd"]},
        ]})
        .to_string();
    assert!(verify(&keys.public(), &keys.envelope(&twice, &comment), NOW + 1).is_none());
}

#[test]
fn hosts_are_built_from_the_id_and_the_service_only() {
    let mut state = state(two_edges());
    assert_eq!(state.host(Service::Oauth), "oauth.lapi.sh");
    assert!(state.choose(Some("eu")));
    assert_eq!(state.host(Service::Oauth), "oauth.eu.lapi.sh");
    assert_eq!(state.host(Service::Upd), "upd.eu.lapi.sh");
    // A service the edge does not pass stays on Cloudflare.
    assert_eq!(state.host(Service::Earn), "earn.lapi.sh");
    // An edge the list does not name is not taken.
    assert!(!state.choose(Some("xx")));
    assert_eq!(state.current.as_deref(), Some("eu"));
    assert!(state.choose(None));
    assert_eq!(state.host(Service::Oauth), "oauth.lapi.sh");
}

#[test]
fn only_our_names_are_allowed() {
    let state = state(two_edges());
    for host in ["upd.lapi.sh", "upd.eu.lapi.sh", "upd.cn.lapi.sh"] {
        assert!(state.allows(Service::Upd, host), "{host}");
    }
    for host in [
        "oauth.cn.lapi.sh",
        "upd.xx.lapi.sh",
        "upd.eu.lapi.sh.evil.com",
        "upd.eu.evil.com",
        "evil.upd.eu.lapi.sh",
        "upd.eu.eu.lapi.sh",
        "updx.eu.lapi.sh",
        "upd..lapi.sh",
        "upd.lapi.sh.x",
        "upd.",
        "upd",
        "",
        "cache.eu.lapi.sh",
    ] {
        assert!(!state.allows(Service::Upd, host), "{host}");
    }
    assert!(state.allows(Service::Oauth, "oauth.eu.lapi.sh"));
    assert!(state.is_edge_host("cache.eu.lapi.sh"));
    assert!(state.is_edge_host("mirror.cn.lapi.sh"));
    for host in [
        "cache.xx.lapi.sh",
        "earn.eu.lapi.sh",
        "upd.lapi.sh",
        "cache.eu.lapi.sh.evil.com",
        "x.cache.eu.lapi.sh",
    ] {
        assert!(!state.is_edge_host(host), "{host}");
    }
    // The built-in list holds only the edges of shared/routes.json.
    let plain = self::state(built_in());
    assert!(plain.allows(Service::Upd, "upd.lapi.sh"));
    assert!(!plain.allows(Service::Upd, "upd.na.lapi.sh"));
}

#[test]
fn a_newer_list_is_taken_and_an_expired_one_dropped() {
    let mut state = state(two_edges());
    assert!(state.choose(Some("cn")));
    // The same serial, or an older one.
    assert!(!state.take(two_edges()));
    let keys = keys();
    let newer_json = serde_json::json!({"kind": "routes", "serial": NOW + 10, "expires": NOW + DAY,
        "edges": [{"id": "na", "label": "europe", "services": ["upd"]}]})
    .to_string();
    let comment = format!(
        "timestamp:1\tfile:routes.json\tkind:routes\tserial:{}",
        NOW + 10
    );
    let newer = verify(
        &keys.public(),
        &keys.envelope(&newer_json, &comment),
        NOW + 11,
    )
    .unwrap();
    assert!(state.take(newer));
    // cn is gone from the list: back to Cloudflare.
    assert_eq!(state.current, None);
    assert!(state.choose(Some("na")));
    state.expire(NOW + DAY - 1);
    assert_eq!(state.list.serial, NOW + 10);
    state.expire(NOW + DAY);
    assert_eq!(state.list, built_in());
    assert_eq!(state.host(Service::Upd), "upd.lapi.sh");
}

#[test]
fn a_fetched_list_is_kept_and_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let keys = keys();
    assert_eq!(take(&root, &keys.public(), b"junk", NOW), Taken::Refused);
    let bytes = keys.signed(NOW, NOW + 120 * DAY);
    assert_eq!(take(&root, &keys.public(), &bytes, NOW + 1), Taken::New);
    assert_eq!(take(&root, &keys.public(), &bytes, NOW + 1), Taken::Same);
    assert_eq!(edges().len(), 2);
    let kept = std::fs::read(kept_path(&root).unwrap()).unwrap();
    assert_eq!(kept, bytes);
    // A list of another key never replaces it.
    let newer = self::keys().signed(NOW + 5, NOW + DAY);
    assert_eq!(take(&root, &keys.public(), &newer, NOW + 6), Taken::Refused);
    assert_eq!(std::fs::read(kept_path(&root).unwrap()).unwrap(), bytes);
}

/// The launcher's bounds and names are the server's (`services/upd/src/routes.rs`).
#[cfg(dev_tree)]
#[test]
fn the_names_are_the_servers() {
    let server = include_str!("../../../services/upd/src/routes.rs");
    let services: Vec<&str> = Service::ALL.iter().map(|s| s.name()).collect();
    for name in &services {
        assert!(server.contains(&format!("\"{name}\"")), "{name}");
    }
    for name in RESERVED {
        assert!(server.contains(&format!("\"{name}\"")), "{name}");
    }
    assert!(server.contains("pub const MAX_BYTES: u64 = 16 * 1024;"));
    assert!(server.contains("const MAX_EDGES: usize = 16;"));
    assert!(server.contains("pub const VALID_SECONDS: u64 = 120 * 24 * 60 * 60;"));
}

#[cfg(dev_tree)]
fn probe_bytes() -> Vec<u8> {
    use sha2::Digest as _;
    let mut bytes = Vec::with_capacity(262_144);
    for i in 0u64..8192 {
        let mut hash = sha2::Sha256::new();
        hash.update(b"probe");
        hash.update(i.to_le_bytes());
        bytes.extend_from_slice(&hash.finalize());
    }
    bytes
}

#[cfg(dev_tree)] // its shared/ file stays in the development repository
#[test]
fn the_probe_is_the_one_the_format_names() {
    let bytes = probe_bytes();
    assert!(probe::probe_ok(&bytes));
    let mut changed = bytes.clone();
    changed[1000] ^= 1;
    assert!(!probe::probe_ok(&changed));
    assert!(!probe::probe_ok(&bytes[..bytes.len() - 1]));
    assert!(!probe::probe_ok(b""));
    let doc = include_str!("../../../shared/routes.md");
    let sum = {
        use sha2::Digest as _;
        hex::encode(sha2::Sha256::digest(&bytes))
    };
    assert!(doc.contains(&format!("`{sum}`")));
}

#[test]
fn the_probe_is_asked_of_upd_on_every_way_only() {
    for way in [None, Some("cn")] {
        let url = url::Url::parse(&probe::probe_url(way)).unwrap();
        assert_eq!(url.path(), probe::PROBE_PATH);
        assert!(url.host_str().unwrap().starts_with("upd."));
    }
    assert_eq!(
        probe::probe_url(Some("cn")),
        format!("https://upd.cn.{DOMAIN}/probe/256k.bin")
    );
    assert_eq!(
        probe::probe_url(None),
        format!("https://upd.{DOMAIN}/probe/256k.bin")
    );
    // The Routes policy takes the list and the probe, nothing else of upd.
    let policy = SourcePolicy::Routes;
    assert!(policy.allows(&url::Url::parse(&probe::probe_url(None)).unwrap()));
    assert!(policy.allows(&url::Url::parse(&format!("https://upd.{DOMAIN}{PATH}")).unwrap()));
    for other in [
        format!("https://upd.{DOMAIN}/probe/1m.bin"),
        format!("https://upd.{DOMAIN}/releases/x"),
        format!("http://upd.{DOMAIN}/probe/256k.bin"),
        format!("https://upd.{DOMAIN}:8443/probe/256k.bin"),
        "https://upd.evil.com/probe/256k.bin".to_owned(),
        format!("https://upd.zz.{DOMAIN}/probe/256k.bin"),
    ] {
        assert!(!policy.allows(&url::Url::parse(&other).unwrap()), "{other}");
    }
}

#[test]
fn cloudflare_stays_unless_an_edge_is_twice_as_fast_or_it_fails() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let cf = |t: Option<u64>| (None, t.map(ms));
    let edge = |id: &str, t: Option<u64>| (Some(id.to_owned()), t.map(ms));
    // Cloudflare works and no edge is twice as fast.
    assert_eq!(
        probe::decide(&[cf(Some(800)), edge("eu", Some(401)), edge("cn", None)]),
        Some((None, Why::CloudflareWorks))
    );
    // An edge at least twice as fast.
    assert_eq!(
        probe::decide(&[cf(Some(800)), edge("eu", Some(400)), edge("cn", Some(300))]),
        Some((Some("cn".to_owned()), Why::EdgeFaster))
    );
    // Cloudflare cut: the fastest edge that brought the probe.
    assert_eq!(
        probe::decide(&[cf(None), edge("eu", Some(5000)), edge("cn", Some(900))]),
        Some((Some("cn".to_owned()), Why::CloudflareFailed))
    );
    // Nothing answered: the way in use stays.
    assert_eq!(probe::decide(&[cf(None), edge("eu", None)]), None);
    assert_eq!(
        probe::decide(&[cf(Some(10))]),
        Some((None, Why::CloudflareWorks))
    );
    assert_eq!(probe::decide(&[]), None);
}

#[test]
fn two_failures_within_the_window_ask_for_a_measurement() {
    let start = std::time::Instant::now();
    probe::test_hooks::forget();
    assert!(!probe::test_hooks::failing_at(start));
    probe::test_hooks::failed_at(start);
    assert!(!probe::test_hooks::failing_at(start));
    probe::test_hooks::failed_at(start + probe::FAILURE_WINDOW);
    // The first is too old by then.
    assert!(!probe::test_hooks::failing_at(
        start + probe::FAILURE_WINDOW
    ));
    probe::test_hooks::failed_at(start + probe::FAILURE_WINDOW * 3 / 2);
    assert!(probe::test_hooks::failing_at(
        start + probe::FAILURE_WINDOW * 3 / 2
    ));
    assert!(!probe::test_hooks::failing_at(
        start + probe::FAILURE_WINDOW * 3
    ));
    probe::test_hooks::forget();
}

#[test]
fn a_request_of_ours_is_asked_again_on_the_way_in_use() {
    let url = |s: &str| url::Url::parse(s).unwrap();
    let feed = url(&format!("https://friends.{DOMAIN}/v1/feed?lang=en"));
    let on_eu = url(&format!("https://friends.eu.{DOMAIN}/v1/feed?lang=en"));
    let mut state = state(two_edges());
    assert_eq!(state.rerouted(&feed), Some(feed.clone()));
    assert_eq!(state.rerouted(&on_eu), Some(feed.clone()));
    assert!(state.choose(Some("eu")));
    assert_eq!(state.rerouted(&feed), Some(on_eu.clone()));
    assert!(state.choose(None));
    assert_eq!(state.rerouted(&on_eu), Some(feed));
    // Not ours, or not a service of ours: left to the caller.
    for other in [
        "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json".to_owned(),
        format!("https://evil.com/feed.{DOMAIN}/x"),
        format!("https://admin.{DOMAIN}/x"),
        format!("https://cache.eu.{DOMAIN}/x"),
        format!("https://feed.{DOMAIN}.evil.com/x"),
    ] {
        assert_eq!(state.rerouted(&url(&other)), None, "{other}");
    }
}

#[test]
fn one_timeout_asks_for_a_measurement_at_once() {
    probe::timed_out();
    assert!(probe::asked());
    assert!(!probe::asked());
}

#[test]
fn the_choice_is_kept_and_junk_in_its_file_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    assert_eq!(probe::test_hooks::read(&root), None);
    assert!(!probe::recently_measured(&root));
    probe::test_hooks::keep(&root, Some("cn"));
    assert_eq!(probe::test_hooks::read(&root), Some("cn".to_owned()));
    assert!(probe::recently_measured(&root));
    probe::test_hooks::keep(&root, None);
    assert_eq!(probe::test_hooks::read(&root), None);
    assert!(probe::recently_measured(&root));
    let path = root.path().join("shared").join("route");
    for junk in [
        &b"CN"[..],
        b"upd",
        b"cache",
        b"../x",
        b"cn.evil.com",
        b"\xff\xfe",
        b"cncncncncncncncncn",
    ] {
        std::fs::write(&path, junk).unwrap();
        assert_eq!(probe::test_hooks::read(&root), None, "{junk:?}");
    }
}

#[test]
fn an_edge_is_never_named_as_the_domain() {
    let word = DOMAIN.split('.').next().unwrap();
    assert!(!id_ok(word));
    assert!(id_ok("cn"));
}

#[test]
fn the_mirror_and_its_copies_move_to_the_edge_in_use_only() {
    let url = |s: &str| url::Url::parse(s).unwrap();
    let copy = url(&format!(
        "https://mirror.{DOMAIN}/piston-data.mojang.com/v1/objects/{}/client.jar",
        "a".repeat(40)
    ));
    let mut state = state(two_edges());
    // Cloudflare: as it is, and no cache.
    assert_eq!(state.on_way(Service::Mirror, &copy), copy);
    assert_eq!(state.cache_url(&copy), None);
    // eu does not pass the mirror: the copy stays on Cloudflare, but eu's
    // cache still has it.
    assert!(state.choose(Some("eu")));
    assert_eq!(state.on_way(Service::Mirror, &copy), copy);
    assert_eq!(
        state.cache_url(&copy).unwrap().as_str(),
        format!(
            "https://cache.eu.{DOMAIN}/mirror.{DOMAIN}/piston-data.mojang.com/v1/objects/{}/client.jar",
            "a".repeat(40)
        )
    );
    // cn passes it.
    assert!(state.choose(Some("cn")));
    assert_eq!(
        state.on_way(Service::Mirror, &copy).host_str(),
        Some(format!("mirror.cn.{DOMAIN}").as_str())
    );
    assert_eq!(state.on_way(Service::Mirror, &copy).path(), copy.path());
    // Only our own plain HTTPS names, never another host, a query or a port.
    for other in [
        format!("https://evil.com/mirror.{DOMAIN}/x"),
        format!("https://mirror.{DOMAIN}.evil.com/x"),
        format!("https://mirror.{DOMAIN}/x?y=1"),
        format!("https://mirror.{DOMAIN}:8443/x"),
        format!("https://user@mirror.{DOMAIN}/x"),
        format!("http://mirror.{DOMAIN}/x"),
        format!("https://cache.cn.{DOMAIN}/x"),
        format!("https://admin.{DOMAIN}/x"),
    ] {
        assert_eq!(state.cache_url(&url(&other)), None, "{other}");
    }
    // Another service's name is left alone.
    let skins = url(&format!("https://skins.{DOMAIN}/x"));
    assert_eq!(state.on_way(Service::Mirror, &skins), skins);
}

#[test]
fn the_catalogs_files_come_from_the_cache_of_the_edge_in_use_only() {
    let url = |s: &str| url::Url::parse(s).unwrap();
    let hash = "0123456789abcdef".repeat(4);
    let file = url(&format!(
        "https://files-mods.{DOMAIN}/f/{hash}/sodium-0.6.jar"
    ));
    let bare = url(&format!("https://files-mods.{DOMAIN}/f/{hash}"));
    let mut state = state(two_edges());
    assert_eq!(state.cache_url(&file), None);
    assert!(state.choose(Some("eu")));
    assert_eq!(
        state.cache_url(&file).unwrap().as_str(),
        format!("https://cache.eu.{DOMAIN}/files-mods.{DOMAIN}/f/{hash}/sodium-0.6.jar")
    );
    assert_eq!(
        state.cache_url(&bare).unwrap().as_str(),
        format!("https://cache.eu.{DOMAIN}/files-mods.{DOMAIN}/f/{hash}")
    );
    // The URL parser has already resolved dot segments: what is left is a
    // plain path under files-mods, which the edge checks against its own list.
    let dots = url(&format!("https://files-mods.{DOMAIN}/x/../f/{hash}"));
    assert_eq!(
        state.cache_url(&dots).unwrap().as_str(),
        format!("https://cache.eu.{DOMAIN}/files-mods.{DOMAIN}/f/{hash}")
    );
    // Never a passthrough name: files-mods is not a service an edge passes.
    assert!(!state.is_edge_host(&format!("files-mods.eu.{DOMAIN}")));
    for other in [
        format!("https://files-mods.{DOMAIN}:8443/f/{hash}"),
        format!("https://files-mods.{DOMAIN}/f/{hash}?x=1"),
        format!("https://files-mods.{DOMAIN}/f/{hash}?"),
        format!("https://files-mods.{DOMAIN}/f/{hash}#x"),
        format!("https://user@files-mods.{DOMAIN}/f/{hash}"),
        format!("https://user:pass@files-mods.{DOMAIN}/f/{hash}"),
        format!("http://files-mods.{DOMAIN}/f/{hash}"),
        format!("https://files-mods.eu.{DOMAIN}/f/{hash}"),
        format!("https://files-mods.{DOMAIN}.evil.com/f/{hash}"),
        format!("https://evil-files-mods.{DOMAIN}/f/{hash}"),
        format!("https://cdn-mods.{DOMAIN}/f/{hash}"),
        format!("https://files.{DOMAIN}/f/{hash}"),
        format!("https://evil.com/files-mods.{DOMAIN}/f/{hash}"),
        format!("https://cache.eu.{DOMAIN}/files-mods.{DOMAIN}/f/{hash}"),
    ] {
        assert_eq!(state.cache_url(&url(&other)), None, "{other}");
    }
    // Back on Cloudflare: none again.
    assert!(state.choose(None));
    assert_eq!(state.cache_url(&file), None);
}

#[test]
fn the_players_pick_is_read_strictly() {
    assert_eq!(Pick::parse("automatic"), Some(Pick::Automatic));
    assert_eq!(Pick::parse("cloudflare"), Some(Pick::Cloudflare));
    assert_eq!(Pick::parse("cn"), Some(Pick::Edge("cn".to_owned())));
    for junk in [
        "",
        "Automatic",
        "CN",
        "upd",
        "cache",
        "cn.evil.com",
        "../cn",
        "cn ",
        "cncncncncn",
        "\u{0441}\u{043d}",
        "auto<script>",
    ] {
        assert_eq!(Pick::parse(junk), None, "{junk:?}");
    }
    for pick in [
        Pick::Automatic,
        Pick::Cloudflare,
        Pick::Edge("eu".to_owned()),
    ] {
        assert_eq!(Pick::parse(pick.name()), Some(pick.clone()));
    }
}

#[test]
fn a_pick_sets_the_way_and_the_measurement_waits() {
    let mut state = state(two_edges());
    // The launcher's own choice.
    assert!(state.chosen(Some("eu"), Why::EdgeFaster));
    assert_eq!(state.view().why, Why::EdgeFaster);
    // Cloudflare picked: the measurement no longer moves it.
    assert!(!state.set_pick(Pick::Cloudflare));
    assert_eq!((state.current.as_deref(), state.why), (None, Why::Picked));
    assert!(!state.chosen(Some("cn"), Why::CloudflareFailed));
    assert_eq!(state.current, None);
    // An edge picked.
    assert!(!state.set_pick(Pick::Edge("cn".to_owned())));
    assert_eq!(state.host(Service::Mirror), "mirror.cn.lapi.sh");
    assert_eq!(state.why, Why::Picked);
    // Back to automatic: the way stays until measured, and a measurement is asked.
    assert!(state.set_pick(Pick::Automatic));
    assert_eq!(
        (state.current.as_deref(), state.why),
        (Some("cn"), Why::Kept)
    );
    assert!(!state.set_pick(Pick::Automatic));
    assert!(state.chosen(None, Why::CloudflareWorks));
    assert_eq!(
        (state.current.as_deref(), state.why),
        (None, Why::CloudflareWorks)
    );
}

#[test]
fn a_picked_edge_the_list_lacks_leaves_the_choice_to_the_launcher() {
    // The list the launcher was built with, without eu.
    let mut without = built_in();
    without.edges.retain(|edge| edge.id != "eu");
    let mut state = state(without);
    assert!(!state.set_pick(Pick::Edge("eu".to_owned())));
    assert_eq!(
        (state.current.as_deref(), state.why),
        (None, Why::PickedUnlisted)
    );
    // The launcher still chooses, and says the pick is not there.
    assert!(!state.chosen(Some("eu"), Why::EdgeFaster));
    assert!(state.chosen(None, Why::CloudflareWorks));
    assert_eq!(state.why, Why::PickedUnlisted);
    // A list that names it: the pick holds.
    assert!(state.take(two_edges()));
    assert_eq!(
        (state.current.as_deref(), state.why),
        (Some("eu"), Why::Picked)
    );
    // A list without it again: back to Cloudflare, chosen by the launcher.
    let keys = keys();
    let newer_json = serde_json::json!({"kind": "routes", "serial": NOW + 10, "expires": NOW + DAY,
        "edges": [{"id": "cn", "label": "asia", "services": ["upd"]}]})
    .to_string();
    let comment = format!(
        "timestamp:1\tfile:routes.json\tkind:routes\tserial:{}",
        NOW + 10
    );
    let newer = verify(
        &keys.public(),
        &keys.envelope(&newer_json, &comment),
        NOW + 11,
    )
    .unwrap();
    assert!(state.take(newer));
    assert_eq!(
        (state.current.as_deref(), state.why),
        (None, Why::PickedUnlisted)
    );
    assert!(state.chosen(Some("cn"), Why::CloudflareFailed));
    assert_eq!(state.current.as_deref(), Some("cn"));
}

#[test]
fn settings_see_the_edges_by_label_and_the_reason_by_name() {
    let mut state = state(two_edges());
    assert!(state.chosen(Some("cn"), Why::CloudflareFailed));
    assert_eq!(
        serde_json::to_value(state.view()).unwrap(),
        serde_json::json!({
            "current": "cn",
            "why": "cloudflare_failed",
            "edges": [{"id": "eu", "label": "europe"}, {"id": "cn", "label": "asia"}],
        })
    );
}

#[test]
fn worlds_and_crash_reports_move_to_an_edge_that_passes_them() {
    let mut state = state(List {
        serial: 1,
        expires: None,
        edges: vec![Edge {
            id: "cn".to_owned(),
            label: "asia".to_owned(),
            services: Service::ALL.to_vec(),
        }],
    });
    let url = |s: &str| url::Url::parse(s).unwrap();
    let live = url("wss://worlds.lapi.sh/v1/live");
    let report = url("https://crash.lapi.sh/v1/reports");
    assert_eq!(state.on_way(Service::Worlds, &live), live);
    assert!(state.choose(Some("cn")));
    assert_eq!(
        state.on_way(Service::Worlds, &live).as_str(),
        "wss://worlds.cn.lapi.sh/v1/live"
    );
    assert_eq!(
        state.on_way(Service::Crash, &report).as_str(),
        "https://crash.cn.lapi.sh/v1/reports"
    );
    // A test build's own server, or another service's name, stays.
    for other in [
        "https://worlds.test.example/v1/rooms",
        "https://crash.lapi.sh/v1/reports",
        "https://worlds.lapi.sh.evil.com/v1/live",
    ] {
        assert_eq!(state.on_way(Service::Worlds, &url(other)).as_str(), other);
    }
}

#[test]
fn a_list_that_could_not_be_kept_is_refused_so_its_etag_is_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    // The folder the list is kept in is a file: nothing can be written there.
    let shared = dir.path().join("data/shared");
    let _ = std::fs::remove_dir_all(&shared);
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    std::fs::write(&shared, b"in the way").unwrap();
    let keys = keys();
    let at = NOW + 50 * DAY;
    let bytes = keys.signed(at, at + 60 * DAY);
    let taken = take(&root, &keys.public(), &bytes, at + 1);
    assert_eq!(taken, Taken::Refused);
    assert!(!taken.accepted());
    assert!(Taken::New.accepted() && Taken::Same.accepted());
}
