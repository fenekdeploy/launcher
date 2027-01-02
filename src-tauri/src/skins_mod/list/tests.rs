use super::*;
use crate::loader::LoaderKind;
use crate::skins_mod::{JARS, MOD_VERSION, OPTIFINE_FROM, choose};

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

const H: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn list_json(channel: &str, serial: u64, version: &str, replaces: Option<&str>) -> String {
    serde_json::json!({
        "kind": "skins-mod",
        "channel": channel,
        "serial": serial,
        "version": version,
        "replaces": replaces,
        "jars": [{
            "target": "fabric",
            "games": ["26.3", "99.1"],
            "file": format!("fenekskins-fabric-26.1-26.3-{version}.jar"),
            "sha256": H,
            "size": 100,
        }, {
            "target": "agent",
            "games": ["1.20.1"],
            "file": format!("fenekskins-agent-1.20.1-{version}.jar"),
            "sha256": H,
            "size": 100,
        }],
    })
    .to_string()
}

impl Keys {
    fn public(&self) -> String {
        b64(&self.pk.to_box().unwrap().to_string())
    }

    /// An envelope as CI makes it; `comment` is the trusted comment.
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

    fn signed(&self, channel: &str, serial: u64, version: &str, replaces: Option<&str>) -> Vec<u8> {
        self.envelope(
            &list_json(channel, serial, version, replaces),
            &format!(
                "timestamp:1\tfile:{FILE}\tkind:skins-mod\tchannel:{channel}\tserial:{serial}"
            ),
        )
    }
}

#[test]
fn a_list_signed_for_this_channel_verifies() {
    let k = keys();
    let signed = k.signed("beta", 5, "0.7.0", None);
    let list = verify(&k.public(), &signed, UpdateChannel::Beta).unwrap();
    assert_eq!(list.serial, 5);
    assert_eq!(list.version, "0.7.0");
    let jar = list.find("26.3", Target::Fabric).unwrap();
    assert_eq!(
        list.url(jar),
        "https://upd.lapi.sh/skins-mod/0.7.0/fenekskins-fabric-26.1-26.3-0.7.0.jar"
    );
    assert!(list.find("26.3", Target::Forge).is_none());
    assert!(list.find("26.2", Target::Fabric).is_none());
}

#[test]
fn other_lists_signatures_and_junk_are_refused() {
    let k = keys();
    let key = k.public();
    let beta = UpdateChannel::Beta;
    // Another channel's list, or a list the comment does not name.
    assert!(verify(&key, &k.signed("stable", 5, "0.7.0", None), beta).is_none());
    let list = list_json("beta", 5, "0.7.0", None);
    for comment in [
        "timestamp:1\tfile:x\tversion:0.7.0",
        "timestamp:1\tkind:skins-mod\tchannel:stable\tserial:5",
        "timestamp:1\tkind:skins-mod\tchannel:beta\tserial:6",
        "timestamp:1\tkind:launcher\tchannel:beta\tserial:5",
    ] {
        assert!(
            verify(&key, &k.envelope(&list, comment), beta).is_none(),
            "{comment}"
        );
    }
    // Another key.
    assert!(verify(&keys().public(), &k.signed("beta", 5, "0.7.0", None), beta).is_none());
    // Changed after signing.
    let mut envelope: serde_json::Value =
        serde_json::from_slice(&k.signed("beta", 5, "0.7.0", None)).unwrap();
    envelope["list"] = list_json("beta", 5, "0.7.1", None).into();
    assert!(verify(&key, &serde_json::to_vec(&envelope).unwrap(), beta).is_none());
    // Entries out of shape, though signed.
    let comment = "timestamp:1\tkind:skins-mod\tchannel:beta\tserial:5";
    for (from, to) in [
        ("\"0.7.0\"", "\"../../x\""),
        ("\"file\":\"fenekskins-", "\"file\":\"../fenekskins-"),
        ("\"target\":\"fabric\"", "\"target\":\"optifine\""),
        ("\"size\":100", "\"size\":999999999"),
        ("\"size\":100", "\"size\":0"),
        (H, "PLACEHOLDER"),
        ("\"26.3\"", "\"26.3; rm -rf\""),
        ("\"kind\":\"skins-mod\"", "\"kind\":\"launcher\""),
    ] {
        let bad = list.replace(from, to);
        assert_ne!(bad, list, "{from}");
        assert!(
            verify(&key, &k.envelope(&bad, comment), beta).is_none(),
            "{to}"
        );
    }
    // Junk, and a key that is not one.
    for junk in [
        &b""[..],
        b"{}",
        b"[]",
        b"{\"list\":\"{}\",\"signature\":\"\"}",
    ] {
        assert!(verify(&key, junk, beta).is_none());
    }
    assert!(verify("not a key", &k.signed("beta", 5, "0.7.0", None), beta).is_none());
    let huge = vec![b' '; MAX_BYTES as usize + 1];
    assert!(verify(&key, &huge, beta).is_none());
}

#[test]
fn only_a_list_as_new_or_newer_is_kept() {
    let k = keys();
    let key = k.public();
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let beta = UpdateChannel::Beta;
    assert!(kept(&root, &key, beta).is_none());
    assert_eq!(
        take(&root, &key, beta, &k.signed("beta", 5, "0.7.0", None)),
        Taken::New("0.7.0".into())
    );
    assert_eq!(kept(&root, &key, beta).unwrap().serial, 5);
    assert_eq!(
        take(&root, &key, beta, &k.signed("beta", 5, "0.7.0", None)),
        Taken::Same
    );
    // An old list served again does not go back.
    assert_eq!(
        take(&root, &key, beta, &k.signed("beta", 4, "0.6.9", None)),
        Taken::Older
    );
    assert_eq!(kept(&root, &key, beta).unwrap().version, "0.7.0");
    assert_eq!(take(&root, &key, beta, b"junk"), Taken::Refused);
    // A rollback is a newer list of an older version.
    assert_eq!(
        take(
            &root,
            &key,
            beta,
            &k.signed("beta", 6, "0.6.9", Some("0.7.0"))
        ),
        Taken::New("0.6.9".into())
    );
    // Stable keeps its own list.
    assert!(kept(&root, &key, UpdateChannel::Stable).is_none());
    // A damaged kept list is no list.
    let path = kept_path(&root, beta).unwrap();
    std::fs::write(&path, b"{").unwrap();
    assert!(kept(&root, &key, beta).is_none());
}

#[test]
fn the_list_is_asked_of_the_update_server_only() {
    assert_eq!(
        address("https://upd.lapi.sh", UpdateChannel::Stable)
            .unwrap()
            .as_str(),
        "https://upd.lapi.sh/v1/stable/skins-mod-list.json"
    );
    assert_eq!(
        address("https://upd.lapi.sh/", UpdateChannel::Beta)
            .unwrap()
            .as_str(),
        "https://upd.lapi.sh/v1/beta/skins-mod-list.json"
    );
    assert!(address("http://127.0.0.1:8080", UpdateChannel::Beta).is_none());
    assert!(address("https://upd.lapi.sh.evil.example", UpdateChannel::Beta).is_none());
}

/// A list of `version` with one Fabric jar for 26.3 and the unreleased 99.1.
fn listed(version: &str, replaces: Option<&str>) -> List {
    let k = keys();
    let signed = k.signed("stable", 1, version, replaces);
    verify(&k.public(), &signed, UpdateChannel::Stable).unwrap()
}

#[test]
fn a_newer_list_wins_and_the_built_in_jars_fill_its_gaps() {
    let newer = listed("99.0.0", None);
    let fabric = Some(LoaderKind::Fabric);
    let pick = choose(JARS, Some(&newer), "26.3", fabric).unwrap();
    assert_eq!(pick.file, "fenekskins-fabric-26.1-26.3-99.0.0.jar");
    assert!(pick.url.contains("/skins-mod/99.0.0/"));
    // A version only the list knows.
    assert!(choose(JARS, Some(&newer), "99.1", fabric).is_some());
    assert!(choose(JARS, None, "99.1", fabric).is_none());
    // The list has no Forge jar: the built-in one.
    let forge = choose(JARS, Some(&newer), "26.3", Some(LoaderKind::Forge)).unwrap();
    let built_in = |game, loader| crate::skins_mod::find_in(JARS, game, loader).map(|j| j.file);
    assert_eq!(
        Some(forge.file.as_str()),
        built_in("26.3", Some(LoaderKind::Forge))
    );
}

#[test]
fn an_older_list_gives_way_unless_it_goes_back_on_purpose() {
    let fabric = Some(LoaderKind::Fabric);
    let older = listed("0.0.1", None);
    let pick = choose(JARS, Some(&older), "26.3", fabric).unwrap();
    assert_eq!(
        Some(pick.file.as_str()),
        crate::skins_mod::find_in(JARS, "26.3", fabric).map(|j| j.file),
        "{}",
        pick.file
    );
    let floor = crate::skins_mod::rollback_floor().to_string();
    let back = listed(&floor, Some("99.0.0"));
    let pick = choose(JARS, Some(&back), "26.3", fabric).unwrap();
    assert_eq!(
        pick.file,
        format!("fenekskins-fabric-26.1-26.3-{floor}.jar")
    );
    // Going back gives only its own jars.
    assert!(choose(JARS, Some(&back), "26.3", Some(LoaderKind::Forge)).is_none());
    // A rollback of a version older than the built-in one (an old rollback served
    // again after the fix shipped) is set aside.
    let mut fixed_since = semver::Version::parse(&floor).unwrap();
    fixed_since.patch += 1;
    assert!(fixed_since < semver::Version::parse(MOD_VERSION).unwrap());
    let replayed = listed(&floor, Some(&fixed_since.to_string()));
    let pick = choose(JARS, Some(&replayed), "26.3", fabric).unwrap();
    assert_eq!(
        Some(pick.file.as_str()),
        crate::skins_mod::find_in(JARS, "26.3", fabric).map(|j| j.file),
        "{}",
        pick.file
    );
    // Rolling back the very version built in is taken.
    let same = listed(&floor, Some(MOD_VERSION));
    assert_eq!(
        choose(JARS, Some(&same), "26.3", fabric).unwrap().file,
        format!("fenekskins-fabric-26.1-26.3-{floor}.jar")
    );
    // A rollback names a newer version than its own, or it is no list at all.
    let k = keys();
    for bad in [floor.as_str(), "0.0.1", "1.0", "x"] {
        let signed = k.signed("stable", 1, &floor, Some(bad));
        assert!(
            verify(&k.public(), &signed, UpdateChannel::Stable).is_none(),
            "{bad}"
        );
    }
    // Not past the newest feature the launcher turns on by the built-in
    // version: such a list (or an old one served again) is set aside.
    let too_far = listed("0.0.1", Some("99.0.0"));
    let pick = choose(JARS, Some(&too_far), "26.3", fabric).unwrap();
    assert_eq!(
        Some(pick.file.as_str()),
        crate::skins_mod::find_in(JARS, "26.3", fabric).map(|j| j.file),
        "{}",
        pick.file
    );
    assert!(
        semver::Version::parse(MOD_VERSION).unwrap() >= crate::skins_mod::rollback_floor(),
        "the built-in mod has every feature"
    );
    assert!(
        crate::skins_mod::rollback_floor()
            >= semver::Version::parse(crate::skins_mod::PARENTAL_OLD_FROM.unwrap()).unwrap()
    );
}

#[test]
fn optifine_gets_the_agent_only_from_a_mod_that_reaches_launchwrapper() {
    let optifine = Some(LoaderKind::OptiFine);
    // The built-in jars reach LaunchWrapper: OptiFine gets their agent.
    assert!(
        semver::Version::parse(MOD_VERSION).unwrap()
            >= semver::Version::parse(OPTIFINE_FROM).unwrap()
    );
    assert_eq!(
        choose(JARS, None, "1.20.1", optifine).unwrap().file,
        crate::skins_mod::find_in(JARS, "1.20.1", None)
            .unwrap()
            .file
    );
    assert!(choose(JARS, None, "1.20.1", None).is_some());
    // A newer list's agent wins, as for any loader.
    let reaching = listed("99.0.0", None);
    let pick = choose(JARS, Some(&reaching), "1.20.1", optifine).unwrap();
    assert_eq!(pick.file, "fenekskins-agent-1.20.1-99.0.0.jar");
    // A list from before it, even one going back on purpose, is set aside
    // (older than every feature): OptiFine keeps the built-in agent.
    assert!(crate::skins_mod::rollback_floor() >= semver::Version::parse(OPTIFINE_FROM).unwrap());
    let back = listed("0.7.0", Some("99.0.0"));
    assert_eq!(
        choose(JARS, Some(&back), "1.20.1", optifine).unwrap().file,
        crate::skins_mod::find_in(JARS, "1.20.1", None)
            .unwrap()
            .file
    );
}

#[test]
fn signed_list_features_drive_capabilities_and_allow_remote_overrides() {
    let k = keys();
    let key = k.public();
    let comment =
        "timestamp:1\tfile:skins-mod-list.json\tkind:skins-mod\tchannel:stable\tserial:10";
    let raw = serde_json::json!({
        "kind": "skins-mod",
        "channel": "stable",
        "serial": 10,
        "version": "99.0.0",
        "jars": [
            {
                "target": "fabric",
                "games": ["26.9"],
                "file": "fenekskins-fabric-26.9-99.0.0.jar",
                "sha256": H,
                "size": 100,
                "features": ["probe", "touch", "guard", "world-probe", "parental"]
            },
            {
                "target": "neoforge",
                "games": ["26.9"],
                "file": "fenekskins-neoforge-26.9-99.0.0.jar",
                "sha256": H,
                "size": 100,
                "features": ["probe", "touch", "parental"]
            },
            {
                "target": "fabric",
                "games": ["1.15.2", "1.16.5", "1.20.1"],
                "file": "fenekskins-fabric-1.15.2-1.20.1-99.0.0.jar",
                "sha256": H,
                "size": 100,
                "features": ["probe", "touch", "guard", "world-probe", "parental"]
            },
            {
                "target": "agent",
                "games": ["26.9"],
                "file": "fenekskins-agent-26.9-99.0.0.jar",
                "sha256": H,
                "size": 100,
                "features": ["probe", "touch", "guard", "parental"]
            }
        ]
    })
    .to_string();
    let list = verify(&key, &k.envelope(&raw, comment), UpdateChannel::Stable).unwrap();

    // Unreleased 26.9 (absent from compiled-in BUILDS) gets full capabilities from the list.
    assert!(!crate::skins_mod::guards_with(
        None,
        "26.9",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::guards_with(
        Some(&list),
        "26.9",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::probes_worlds_with(
        Some(&list),
        "26.9",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::parental_in_game_with(
        Some(&list),
        "26.9",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::probes_with(Some(&list), "26.9"));
    assert!(crate::skins_mod::touches_with(Some(&list)));

    // Per-branch override: NeoForge 26.9 omits "guard" and "world-probe", keeps "parental".
    assert!(!crate::skins_mod::guards_with(
        Some(&list),
        "26.9",
        Some(LoaderKind::NeoForge)
    ));
    assert!(!crate::skins_mod::probes_worlds_with(
        Some(&list),
        "26.9",
        Some(LoaderKind::NeoForge)
    ));
    assert!(crate::skins_mod::parental_in_game_with(
        Some(&list),
        "26.9",
        Some(LoaderKind::NeoForge)
    ));

    // Shared Fabric 1.15.2-1.20.1 jar keeps 1.15.2 unguarded before 1.0.81, from which the
    // mod also opens the world itself before 1.20.
    let mut before = list.clone();
    before.version = "1.0.80".to_owned();
    for (game, there) in [("1.15.2", false), ("1.16.5", false), ("1.20.1", true)] {
        assert_eq!(
            crate::skins_mod::probes_worlds_with(Some(&before), game, Some(LoaderKind::Fabric)),
            there,
            "{game}"
        );
    }
    for (from, there) in [(&before, false), (&list, true)] {
        assert_eq!(
            crate::skins_mod::guards_with(Some(from), "1.15.2", Some(LoaderKind::Fabric)),
            there,
            "{}",
            from.version
        );
    }
    assert!(crate::skins_mod::probes_worlds_with(
        Some(&list),
        "1.15.2",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::guards_with(
        Some(&list),
        "1.16.5",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::probes_worlds_with(
        Some(&list),
        "1.16.5",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::guards_with(
        Some(&list),
        "1.20.1",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::probes_worlds_with(
        Some(&list),
        "1.20.1",
        Some(LoaderKind::Fabric)
    ));

    // Agent jar guards vanilla (loader = None) but never under OptiFine.
    assert!(crate::skins_mod::guards_with(Some(&list), "26.9", None));
    assert!(!crate::skins_mod::guards_with(
        Some(&list),
        "26.9",
        Some(LoaderKind::OptiFine)
    ));

    // Older signed list without `features` field still derives capabilities from list.version.
    let legacy = listed("99.0.0", None);
    assert!(legacy.jars[0].features.is_none());
    assert!(crate::skins_mod::guards_with(
        Some(&legacy),
        "99.1",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::probes_worlds_with(
        Some(&legacy),
        "99.1",
        Some(LoaderKind::Fabric)
    ));
    assert!(crate::skins_mod::parental_in_game_with(
        Some(&legacy),
        "99.1",
        Some(LoaderKind::Fabric)
    ));

    // Invalid or duplicate feature names are refused even when signed.
    for bad in [
        "[\"probe\",\"unknown\"]",
        "[\"guard\",\"guard\"]",
        "[\"PROBE\"]",
    ] {
        let broken = raw.replace("[\"probe\",\"touch\",\"parental\"]", bad);
        assert_ne!(broken, raw);
        assert!(verify(&key, &k.envelope(&broken, comment), UpdateChannel::Stable).is_none());
    }
}

#[test]
fn load_kept_populates_active_cache_per_channel() {
    let k = keys();
    let key = k.public();
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    // Version 0.7.0 is below MOD_VERSION and rollback_floor so usable_list ignores it
    // for other tests running in parallel while still verifying ACTIVE cache loading.
    let signed = k.signed("beta", 42, "0.7.0", None);
    assert_eq!(
        take(&root, &key, UpdateChannel::Beta, &signed),
        Taken::New("0.7.0".into())
    );
    load_kept(&root, &key, UpdateChannel::Beta);
    let loaded = active(Some(UpdateChannel::Beta)).expect("beta list loaded");
    assert_eq!(loaded.serial, 42);
    assert!(active(Some(UpdateChannel::Stable)).is_none());
}

#[cfg(dev_tree)]
#[test]
fn skins_mod_features_match_the_update_service() {
    let server = include_str!("../../../../services/upd/src/skins_mod.rs");
    for feature in FEATURES {
        assert!(server.contains(&format!("\"{feature}\"")), "{feature}");
    }
}

#[test]
fn only_an_accepted_list_keeps_its_etag() {
    assert!(Taken::New("0.7.0".into()).accepted());
    assert!(Taken::Same.accepted());
    // An old list or a refused one is asked again, never answered "not modified".
    assert!(!Taken::Older.accepted());
    assert!(!Taken::Refused.accepted());
}
