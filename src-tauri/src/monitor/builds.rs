//! A server's builds (`shared/server-builds.md`) as its owners write
//! them in "My servers": up to four packs of the mods catalog or codes of
//! shared packs, and the rules for all of them. What the owner typed is
//! checked here by the service's own rules before it goes; what the service
//! sends back is read through the same rules.

use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::write::{WriteProblem, WriteResult};
use crate::feed::ads;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    max_builds: usize,
    name_max: usize,
    kinds: Vec<String>,
    loaders: Vec<String>,
    max_banned: usize,
}

fn limits_of(value: &Value) -> Option<Limits> {
    let object = value.as_object()?;
    let allowed = [
        "about",
        "maxBuilds",
        "nameMax",
        "kinds",
        "loaders",
        "maxBanned",
        "froms",
    ];
    if object.keys().any(|k| !allowed.contains(&k.as_str())) {
        return None;
    }
    let max_builds = object
        .get("maxBuilds")?
        .as_u64()
        .filter(|v| (1..=16).contains(v))? as usize;
    let name_max = object
        .get("nameMax")?
        .as_u64()
        .filter(|v| (8..=64).contains(v))? as usize;
    let max_banned = object
        .get("maxBanned")?
        .as_u64()
        .filter(|v| (0..=500).contains(v))? as usize;
    let unique = |field: &str, max: usize, ok: &dyn Fn(&str) -> bool| -> Option<Vec<String>> {
        let items = object.get(field)?.as_array()?;
        if items.is_empty() || items.len() > max {
            return None;
        }
        let mut out = Vec::with_capacity(items.len());
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            let text = item.as_str().filter(|s| ok(s))?;
            if !seen.insert(text) {
                return None;
            }
            out.push(text.to_owned());
        }
        Some(out)
    };
    let kinds = unique("kinds", 8, &|k| matches!(k, "pack" | "code"))?;
    let loaders = unique("loaders", 16, &|l| {
        (1..=24).contains(&l.len())
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    })?;
    let _froms = unique("froms", 32, &|f| {
        (1..=24).contains(&f.len())
            && f.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            && !f.starts_with('-')
            && !f.ends_with('-')
    })?;
    Some(Limits {
        max_builds,
        name_max,
        kinds,
        loaders,
        max_banned,
    })
}

/// The built-in limits the monitor service and the site share (`shared/server-builds.json`).
static BUILT_IN_LIMITS: LazyLock<Arc<Limits>> = LazyLock::new(|| {
    Arc::new(
        serde_json::from_str(include_str!("../../../shared/server-builds.json"))
            .expect("shared/server-builds.json"),
    )
});

/// Active limits: signed `server-builds` when valid and current, else built-in.
fn limits() -> Arc<Limits> {
    crate::signed_data::current(crate::signed_data::SERVER_BUILDS)
        .and_then(|v| limits_of(&v))
        .map(Arc::new)
        .unwrap_or_else(|| Arc::clone(&BUILT_IN_LIMITS))
}

/// The longest project reference of the mods catalog (its slug or ID).
const MAX_PROJECT: usize = 64;
/// A share code: eight symbols of this alphabet.
const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
const CODE_LENGTH: usize = 8;

/// A project of the mods catalog as its API names one: a slug or an ID.
pub fn project(text: &str) -> bool {
    (1..=MAX_PROJECT).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && text
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
}

/// A share code as typed (with dashes or spaces, in any case), as the
/// catalog keeps it: eight symbols, upper case, no dash.
pub fn code(typed: &str) -> Option<String> {
    if typed.chars().count() > 32 {
        return None;
    }
    let code: String = typed
        .chars()
        .filter(|c| *c != '-' && *c != ' ')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == CODE_LENGTH && code.bytes().all(|b| CODE_ALPHABET.contains(&b))).then_some(code)
}

/// Our ID of a pack's version: a UUID in lower case.
fn version(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(at, b)| match at {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// A build's name: as a server's name, at most `nameMax`, no link.
fn name(text: &str) -> Option<String> {
    let limits = limits();
    let name = ads::name(text)?;
    let lower = name.to_lowercase();
    (name.chars().count() <= limits.name_max && !lower.contains("://") && !lower.contains("www."))
        .then_some(name)
}

/// One build as the owner writes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BuildForm {
    pub n: i64,
    pub name: String,
    /// `pack` or `code`.
    pub kind: String,
    /// The project's slug or ID, or the share code.
    pub source: String,
    /// None for the newest version, or our ID of the version kept.
    pub version: Option<String>,
    pub game: String,
    pub loader: String,
    pub weak: bool,
    pub main: bool,
}

/// What holds for all of a server's builds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct JoinRules {
    /// After the download the game goes straight onto the server.
    pub now: bool,
    /// The service compares a Forge or NeoForge server's mods with the build.
    pub check: bool,
    /// Projects of the catalog the launcher does not turn on there.
    pub banned: Vec<String>,
}

impl Default for JoinRules {
    fn default() -> Self {
        Self {
            now: true,
            check: true,
            banned: Vec::new(),
        }
    }
}

/// One build, checked: the name trimmed, a code as the catalog keeps it.
fn build(given: &BuildForm) -> WriteResult<BuildForm> {
    let limits = limits();
    if !(1..=limits.max_builds as i64).contains(&given.n) || !limits.kinds.contains(&given.kind) {
        return Err(WriteProblem::Build);
    }
    let source = if given.kind == "code" {
        code(&given.source).ok_or(WriteProblem::Source)?
    } else if project(&given.source) {
        given.source.clone()
    } else {
        return Err(WriteProblem::Source);
    };
    if given.version.as_deref().is_some_and(|v| !version(v)) {
        return Err(WriteProblem::Version);
    }
    if !ads::version_id(&given.game) {
        return Err(WriteProblem::Game);
    }
    if !limits.loaders.contains(&given.loader) {
        return Err(WriteProblem::Loader);
    }
    Ok(BuildForm {
        name: name(given.name.trim()).ok_or(WriteProblem::BuildName)?,
        source,
        ..given.clone()
    })
}

/// The builds and the rules as the service takes them: numbers 1 to `maxBuilds` once
/// each, one main at most (the service makes the first one main when none
/// is), all on one game version and loader; banned projects at most
/// `maxBanned`, each once.
pub fn checked(
    builds: &[BuildForm],
    rules: &JoinRules,
) -> WriteResult<(Vec<BuildForm>, JoinRules)> {
    let limits = limits();
    if builds.len() > limits.max_builds {
        return Err(WriteProblem::Build);
    }
    let mut out: Vec<BuildForm> = Vec::with_capacity(builds.len());
    for given in builds {
        let b = build(given)?;
        if out.iter().any(|o| o.n == b.n) {
            return Err(WriteProblem::Build);
        }
        if out
            .first()
            .is_some_and(|first| first.game != b.game || first.loader != b.loader)
        {
            return Err(WriteProblem::Game);
        }
        out.push(b);
    }
    if out.iter().filter(|b| b.main).count() > 1 {
        return Err(WriteProblem::Build);
    }
    out.sort_by_key(|b| b.n);
    Ok((out, banned(rules)?))
}

fn banned(rules: &JoinRules) -> WriteResult<JoinRules> {
    let limits = limits();
    if rules.banned.len() > limits.max_banned || rules.banned.iter().any(|p| !project(p)) {
        return Err(WriteProblem::Banned);
    }
    let mut banned: Vec<String> = Vec::with_capacity(rules.banned.len());
    for p in &rules.banned {
        if !banned.contains(p) {
            banned.push(p.clone());
        }
    }
    Ok(JoinRules {
        banned,
        ..rules.clone()
    })
}

/// A build of the owner's as "My servers" shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyBuild {
    #[serde(flatten)]
    pub build: BuildForm,
    /// True while a moderator has not looked at it; players see the build as
    /// it was, if there was one.
    pub waiting: bool,
    /// The picture players see, once fetched (`data:image/png;base64,…`).
    pub picture: Option<String>,
    /// A picture waiting on a moderator, once fetched.
    pub picture_waiting: Option<String>,
}

/// A build's picture and the one waiting, by SHA-256, before they are fetched.
pub type BuildPictures = (Option<String>, Option<String>);

fn sha(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) => Some(Some(v.as_str().filter(|s| ads::icon_name(s))?.to_owned())),
    }
}

fn one(value: &Value) -> Option<(MyBuild, BuildPictures)> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let given = BuildForm {
        n: value.get("n")?.as_i64()?,
        name: text("name")?,
        kind: text("kind")?,
        source: text("source")?,
        version: match value.get("version") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_str()?.to_owned()),
        },
        game: text("game")?,
        loader: text("loader")?,
        weak: value.get("weak")?.as_bool()?,
        main: value.get("main")?.as_bool()?,
    };
    let build = self::build(&given).ok().filter(|b| *b == given)?;
    Some((
        MyBuild {
            build,
            waiting: value.get("waiting")?.as_bool()?,
            picture: None,
            picture_waiting: None,
        },
        (
            sha(value.get("picture"))?,
            sha(value.get("pictureWaiting"))?,
        ),
    ))
}

/// A server's builds as the service sent them in `mine`; none from a service
/// that has no builds yet, and None when any breaks a rule.
pub fn mine(value: Option<&Value>) -> Option<(Vec<MyBuild>, Vec<BuildPictures>)> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Some((Vec::new(), Vec::new()));
    };
    let limits = limits();
    let items = value.as_array().filter(|i| i.len() <= limits.max_builds)?;
    let mut builds: Vec<MyBuild> = Vec::with_capacity(items.len());
    let mut pictures = Vec::with_capacity(items.len());
    for item in items {
        let (b, p) = one(item)?;
        if builds.iter().any(|o| o.build.n == b.build.n) {
            return None;
        }
        builds.push(b);
        pictures.push(p);
    }
    Some((builds, pictures))
}

/// The rules as the service sent them; the defaults from a service that has
/// none yet, and None when they break a rule.
pub fn rules(value: Option<&Value>) -> Option<JoinRules> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Some(JoinRules::default());
    };
    let banned = value
        .get("banned")?
        .as_array()?
        .iter()
        .map(|p| p.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let given = JoinRules {
        now: value.get("now")?.as_bool()?,
        check: value.get("check")?.as_bool()?,
        banned,
    };
    self::banned(&given).ok().filter(|r| *r == given)
}

/// Mods of a server's list read at most, as the service bounds them.
pub const MAX_SERVER_MODS: usize = 1000;
/// A mod's version as a server gives it, at most this long.
const MAX_MOD_VERSION: usize = 64;

/// One mod a Forge or NeoForge server listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerMod {
    pub id: String,
    /// Empty for a mod the server needs alone.
    pub version: String,
}

/// What a server listed when the service last asked it (stage 5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerMods {
    /// Unix seconds.
    pub at: i64,
    /// None: the server lists no mods in a shape the service knows.
    pub mods: Option<Vec<ServerMod>>,
    /// The server or the service left some out.
    pub truncated: bool,
}

/// The server's mods as the service sent them; None when never asked or when
/// anything breaks a rule, which shows nothing rather than a wrong list.
pub fn server_mods(value: Option<&Value>) -> Option<ServerMods> {
    let value = value.filter(|v| v.is_object())?;
    let at = value.get("at")?.as_i64().filter(|at| *at > 0)?;
    let truncated = value.get("truncated")?.as_bool()?;
    let mods = match value.get("mods")? {
        Value::Null => None,
        list => {
            let list = list.as_array().filter(|l| l.len() <= MAX_SERVER_MODS)?;
            let mut mods: Vec<ServerMod> = Vec::with_capacity(list.len());
            for one in list {
                let id = one
                    .get("id")?
                    .as_str()
                    .filter(|id| crate::mods::content::mod_id(id))?;
                let version = one.get("version")?.as_str().filter(|v| {
                    v.len() <= MAX_MOD_VERSION
                        && v.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
                })?;
                if !mods.iter().any(|m| m.id == id) {
                    mods.push(ServerMod {
                        id: id.to_owned(),
                        version: version.trim().to_owned(),
                    });
                }
            }
            Some(mods)
        }
    };
    Some(ServerMods {
        at,
        mods,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pack() -> BuildForm {
        BuildForm {
            n: 1,
            name: " Полная ".into(),
            kind: "pack".into(),
            source: "fabulously-optimized".into(),
            version: None,
            game: "1.21.1".into(),
            loader: "neoforge".into(),
            weak: false,
            main: true,
        }
    }

    #[test]
    fn builds_are_checked_by_the_service_s_rules() {
        let shared = BuildForm {
            n: 3,
            name: "Лёгкая".into(),
            kind: "code".into(),
            source: "k7qm-3xrp".into(),
            version: Some("0f8fad5b-d9cb-469f-a165-70867728950e".into()),
            main: false,
            weak: true,
            ..pack()
        };
        let rules = JoinRules {
            banned: vec!["freecam".into(), "wurst".into(), "freecam".into()],
            ..JoinRules::default()
        };
        let (builds, rules) = checked(&[shared, pack()], &rules).unwrap();
        assert_eq!(builds[0].name, "Полная", "trimmed, and in the order of n");
        assert_eq!(builds[1].source, "K7QM3XRP");
        assert_eq!(rules.banned, ["freecam", "wurst"]);

        let junk: Vec<(BuildForm, WriteProblem)> = vec![
            (BuildForm { n: 0, ..pack() }, WriteProblem::Build),
            (BuildForm { n: 5, ..pack() }, WriteProblem::Build),
            (
                BuildForm {
                    kind: "mod".into(),
                    ..pack()
                },
                WriteProblem::Build,
            ),
            (
                BuildForm {
                    name: String::new(),
                    ..pack()
                },
                WriteProblem::BuildName,
            ),
            (
                BuildForm {
                    name: "x".repeat(25),
                    ..pack()
                },
                WriteProblem::BuildName,
            ),
            (
                BuildForm {
                    name: "a\u{202E}b".into(),
                    ..pack()
                },
                WriteProblem::BuildName,
            ),
            (
                BuildForm {
                    name: "see https://x".into(),
                    ..pack()
                },
                WriteProblem::BuildName,
            ),
            (
                BuildForm {
                    name: "www.evil".into(),
                    ..pack()
                },
                WriteProblem::BuildName,
            ),
            (
                BuildForm {
                    source: "../etc".into(),
                    ..pack()
                },
                WriteProblem::Source,
            ),
            (
                BuildForm {
                    source: "a b".into(),
                    ..pack()
                },
                WriteProblem::Source,
            ),
            (
                BuildForm {
                    source: "x".repeat(65),
                    ..pack()
                },
                WriteProblem::Source,
            ),
            (
                BuildForm {
                    kind: "code".into(),
                    source: "K7QM-3XR1".into(),
                    ..pack()
                },
                WriteProblem::Source,
            ),
            (
                BuildForm {
                    kind: "code".into(),
                    source: "K7QM3XRPP".into(),
                    ..pack()
                },
                WriteProblem::Source,
            ),
            (
                BuildForm {
                    version: Some("0F8FAD5B-D9CB-469F-A165-70867728950E".into()),
                    ..pack()
                },
                WriteProblem::Version,
            ),
            (
                BuildForm {
                    version: Some("latest".into()),
                    ..pack()
                },
                WriteProblem::Version,
            ),
            (
                BuildForm {
                    game: "--demo".into(),
                    ..pack()
                },
                WriteProblem::Game,
            ),
            (
                BuildForm {
                    game: String::new(),
                    ..pack()
                },
                WriteProblem::Game,
            ),
            (
                BuildForm {
                    loader: "liteloader".into(),
                    ..pack()
                },
                WriteProblem::Loader,
            ),
        ];
        for (bad, problem) in junk {
            assert_eq!(
                checked(std::slice::from_ref(&bad), &JoinRules::default()),
                Err(problem),
                "{bad:?}"
            );
        }
        let two = |b: BuildForm| checked(&[pack(), b], &JoinRules::default());
        assert_eq!(two(pack()), Err(WriteProblem::Build), "one number twice");
        assert_eq!(
            two(BuildForm { n: 2, ..pack() }),
            Err(WriteProblem::Build),
            "two main"
        );
        assert_eq!(
            two(BuildForm {
                n: 2,
                main: false,
                game: "1.20.1".into(),
                ..pack()
            }),
            Err(WriteProblem::Game)
        );
        assert_eq!(
            two(BuildForm {
                n: 2,
                main: false,
                loader: "fabric".into(),
                ..pack()
            }),
            Err(WriteProblem::Game)
        );
        let five: Vec<BuildForm> = (1..=5)
            .map(|n| BuildForm {
                n,
                main: n == 1,
                ..pack()
            })
            .collect();
        assert_eq!(
            checked(&five, &JoinRules::default()),
            Err(WriteProblem::Build)
        );
        for banned in [vec!["../x".to_owned()], vec!["x".to_owned(); 51]] {
            let rules = JoinRules {
                banned,
                ..JoinRules::default()
            };
            assert_eq!(checked(&[], &rules), Err(WriteProblem::Banned));
        }
    }

    fn sent() -> Value {
        json!({
            "n": 2, "name": "Лёгкая", "kind": "code", "source": "K7QM3XRP", "version": null,
            "game": "1.21.1", "loader": "neoforge", "weak": true, "main": false,
            "picture": null, "waiting": true, "pictureWaiting": "b".repeat(64),
        })
    }

    #[test]
    fn builds_from_the_service_are_read_through_the_rules() {
        let (builds, pictures) = mine(Some(&json!([sent()]))).unwrap();
        assert_eq!(builds[0].build.source, "K7QM3XRP");
        assert!(builds[0].waiting);
        assert_eq!(pictures[0], (None, Some("b".repeat(64))));
        let shown = serde_json::to_value(&builds[0]).unwrap();
        assert_eq!(shown["n"], 2, "the build's fields sit beside the rest");
        assert_eq!(shown["pictureWaiting"], Value::Null, "until fetched");

        assert_eq!(mine(None), Some((Vec::new(), Vec::new())));
        assert_eq!(rules(None), Some(JoinRules::default()));
        let r = rules(Some(
            &json!({ "now": false, "check": true, "banned": ["wurst"] }),
        ))
        .unwrap();
        assert_eq!(
            (r.now, r.banned.as_slice()),
            (false, ["wurst".to_owned()].as_slice())
        );

        for (key, junk) in [
            ("n", json!(9)),
            ("name", json!("a\u{0}b")),
            ("name", json!(" Лёгкая")),
            ("kind", json!("exe")),
            ("source", json!("k7qm-3xrp")),
            ("version", json!("../x")),
            ("game", json!("1.21.1 --demo")),
            ("loader", json!("x")),
            ("weak", json!("yes")),
            ("waiting", json!(null)),
            ("picture", json!("../icon")),
            ("pictureWaiting", json!(7)),
        ] {
            let mut bad = sent();
            bad[key] = junk.clone();
            assert!(mine(Some(&json!([bad]))).is_none(), "{key}: {junk}");
        }
        assert!(
            mine(Some(&json!([sent(), sent()]))).is_none(),
            "one number twice"
        );
        assert!(mine(Some(&json!(vec![sent(); 5]))).is_none());
        assert!(mine(Some(&json!("many"))).is_none());
        for junk in [
            json!({ "now": true, "check": true }),
            json!({ "now": 1, "check": true, "banned": [] }),
            json!({ "now": true, "check": true, "banned": ["a b"] }),
            json!({ "now": true, "check": true, "banned": vec!["x"; 51] }),
            json!({ "now": true, "check": true, "banned": ["x", "x"] }),
        ] {
            assert!(rules(Some(&junk)).is_none(), "{junk}");
        }
    }

    #[test]
    fn a_servers_mods_are_read_bounded() {
        let read = server_mods(Some(&json!({
            "at": 1_762_000_000,
            "mods": [
                { "id": "create", "version": " 0.5.1 " },
                { "id": "spark", "version": "" },
                { "id": "create", "version": "9" },
            ],
            "truncated": false,
        })))
        .unwrap();
        assert_eq!(read.mods.as_ref().unwrap().len(), 2, "each ID once");
        assert_eq!(read.mods.as_ref().unwrap()[0].version, "0.5.1");
        let none = server_mods(Some(&json!({ "at": 5, "mods": null, "truncated": false })));
        assert_eq!(none.unwrap().mods, None);
        // Never asked, or anything odd: nothing shown.
        assert_eq!(server_mods(None), None);
        assert_eq!(server_mods(Some(&Value::Null)), None);
        let one = |m: Value| json!({ "at": 5, "mods": [m], "truncated": false });
        for junk in [
            json!({ "at": 0, "mods": null, "truncated": false }),
            json!({ "at": 5, "mods": null }),
            json!({ "at": 5, "mods": "create", "truncated": false }),
            one(json!({ "id": "Create", "version": "1" })),
            one(json!({ "id": "a b", "version": "1" })),
            one(json!({ "id": "create", "version": "1\n2" })),
            one(json!({ "id": "create", "version": "\u{202e}1" })),
            one(json!({ "id": "create", "version": "1".repeat(65) })),
            one(json!({ "id": "create" })),
            json!({ "at": 5, "mods": vec![json!({ "id": "a", "version": "" }); 1001], "truncated": true }),
        ] {
            assert_eq!(server_mods(Some(&junk)), None, "{junk}");
        }
    }

    #[test]
    fn signed_server_builds_limits_are_bounded() {
        let built_in: Value =
            serde_json::from_str(include_str!("../../../shared/server-builds.json")).unwrap();
        let parsed = limits_of(&built_in).expect("built-in server-builds.json");
        assert_eq!(parsed, **BUILT_IN_LIMITS);
        for bad in [
            json!({}),
            json!({ "maxBuilds": 0, "nameMax": 24, "kinds": ["pack"], "loaders": ["fabric"], "maxBanned": 50, "froms": ["site"] }),
            json!({ "maxBuilds": 17, "nameMax": 24, "kinds": ["pack"], "loaders": ["fabric"], "maxBanned": 50, "froms": ["site"] }),
            json!({ "maxBuilds": 4, "nameMax": 24, "kinds": ["exec"], "loaders": ["fabric"], "maxBanned": 50, "froms": ["site"] }),
            json!({ "maxBuilds": 4, "nameMax": 24, "kinds": ["pack"], "loaders": ["Fabric"], "maxBanned": 50, "froms": ["site"] }),
            json!({ "maxBuilds": 4, "nameMax": 24, "kinds": ["pack"], "loaders": ["fabric"], "maxBanned": 501, "froms": ["site"] }),
            json!({ "maxBuilds": 4, "nameMax": 24, "kinds": ["pack"], "loaders": ["fabric"], "maxBanned": 50, "froms": ["site"], "extra": 1 }),
        ] {
            assert!(limits_of(&bad).is_none(), "{bad}");
        }
    }
}
