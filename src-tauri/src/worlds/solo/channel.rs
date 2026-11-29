//! The link between the launcher and the launcher mod for "Invite friends to a
//! single-player world": two small JSON files in the run's `share/` folder.
//!
//! The mod writes `game.json` (who plays which world, the port of its second
//! listener, which requests it carried out); the launcher writes `request.json`
//! (save, hold autosave, open or close, the nicks let in). Each side writes a
//! file whole through a temporary sibling and a rename, neither follows links, and a
//! file that is larger than 4 KiB, not JSON of version 1, or breaks a rule is
//! ignored whole.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{LauncherError, LauncherResult};
use crate::worlds::identity::Nick;

/// The folder in the run's folder.
pub const FOLDER: &str = "share";
/// Written by the mod.
pub const GAME: &str = "game.json";
/// Written by the launcher.
pub const REQUEST: &str = "request.json";
/// The system property that gives the mod the folder.
pub const PROPERTY: &str = "fenekskins.share";
const MAX_BYTES: u64 = 4096;
/// Guests through the second listener.
pub const MAX_PLAYERS: usize = 8;
/// Nicks let in by one request.
pub const MAX_NICKS: usize = 32;
const MAX_FOLDER_CHARS: usize = 128;
const MAX_NAME_CHARS: usize = 64;
/// A `game.json` older than this means the game is gone.
pub const FRESH_MS: i64 = 30_000;

/// The world this client runs as its own integrated server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    /// The save's folder name under `saves/`, one path segment.
    pub folder: String,
    /// The level's name as the player sees it.
    pub name: String,
}

/// What the mod could not do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModError {
    /// The second listener could not listen.
    Bind,
    /// The request named another world.
    WorldChanged,
    /// Opening next to "Open to LAN" is not possible on this version.
    Lan,
    Unsupported,
}

impl ModError {
    fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "bind" => Self::Bind,
            "world_changed" => Self::WorldChanged,
            "lan" => Self::Lan,
            "unsupported" => Self::Unsupported,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bind => "bind",
            Self::WorldChanged => "world_changed",
            Self::Lan => "lan",
            Self::Unsupported => "unsupported",
        }
    }
}

/// The mod's report, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// When the mod wrote it, in milliseconds since 1970.
    pub at: i64,
    /// The player's own nick; `None` outside a world, or when it is one the
    /// rooms cannot take ([`Game::host_unfit`]).
    pub host: Option<Nick>,
    /// The game named a player whose name is not a room's nick (1 or 2
    /// letters, other characters): the world cannot be opened for friends.
    pub host_unfit: bool,
    pub world: Option<World>,
    /// The second listener's port on 127.0.0.1, while it listens.
    pub port: Option<u16>,
    /// Guests that came in through the second listener.
    pub players: Vec<Nick>,
    /// The `seq` of the last request the mod acted on.
    pub done: u64,
    /// The `seq` of the last request whose save finished.
    pub saved: u64,
    pub error: Option<ModError>,
}

impl Game {
    /// Whether the game still runs: the mod rewrites the file at least every 10 s.
    pub fn fresh(&self, now_ms: i64) -> bool {
        (now_ms - FRESH_MS..=now_ms + FRESH_MS).contains(&self.at)
    }
}

#[derive(Deserialize)]
struct RawGame {
    v: u32,
    at: i64,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    world: Option<RawWorld>,
    #[serde(default)]
    open: Option<RawOpen>,
    #[serde(default)]
    players: Vec<String>,
    done: u64,
    saved: u64,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct RawWorld {
    folder: String,
    name: String,
}

#[derive(Deserialize)]
struct RawOpen {
    port: u32,
}

/// A save's folder name the mod may report and the launcher may name: one path
/// segment the backups accept, no control characters, at most 128 characters.
pub fn valid_folder(folder: &str) -> bool {
    crate::backup::store::valid_world_name(folder)
        && folder.chars().count() <= MAX_FOLDER_CHARS
        && !folder.chars().any(char::is_control)
}

/// The mod's report, or `None` for junk, another version or a broken rule.
pub fn parse_game(bytes: &[u8]) -> Option<Game> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let raw: RawGame = serde_json::from_slice(bytes).ok()?;
    if raw.v != 1 || raw.at <= 0 || raw.saved > raw.done {
        return None;
    }
    let (host, host_unfit) = match &raw.host {
        None => (None, false),
        Some(host) => match Nick::parse(host) {
            Ok(nick) => (Some(nick), false),
            Err(_) => (None, true),
        },
    };
    let world = match raw.world {
        None => None,
        Some(world) => {
            if !valid_folder(&world.folder)
                || world.name.chars().count() > MAX_NAME_CHARS
                || world.name.chars().any(char::is_control)
            {
                return None;
            }
            Some(World {
                folder: world.folder,
                name: world.name,
            })
        }
    };
    // A world is always played by someone.
    if world.is_some() && host.is_none() && !host_unfit {
        return None;
    }
    let port = match raw.open {
        None => None,
        // A listener belongs to a loaded world whose player the rooms know.
        Some(_) if world.is_none() || host.is_none() => return None,
        Some(open) => {
            let port = u16::try_from(open.port).ok().filter(|p| *p >= 1024)?;
            Some(port)
        }
    };
    if raw.players.len() > MAX_PLAYERS || (port.is_none() && !raw.players.is_empty()) {
        return None;
    }
    let mut players = Vec::with_capacity(raw.players.len());
    for nick in &raw.players {
        let nick = Nick::parse(nick).ok()?;
        if host.as_ref() == Some(&nick) || players.contains(&nick) {
            return None;
        }
        players.push(nick);
    }
    let error = match raw.error {
        None => None,
        Some(word) => Some(ModError::parse(&word)?),
    };
    Some(Game {
        at: raw.at,
        host,
        host_unfit,
        world,
        port,
        players,
        done: raw.done,
        saved: raw.saved,
        error,
    })
}

/// The folder in a run's folder, if it is a folder and not a link.
pub fn folder_of(run_dir: &Path) -> Option<PathBuf> {
    let share = run_dir.join(FOLDER);
    match std::fs::symlink_metadata(&share) {
        Ok(meta) if meta.is_dir() => Some(share),
        _ => None,
    }
}

/// Makes the folder in a run's folder before the game starts: open to this user
/// alone on Unix; on Windows it keeps its folder's entries, which the sandboxed game
/// needs to write its report, and the request in it is written private. `None` when
/// it cannot be made or something else is already there: the game then starts
/// without the feature.
pub fn make_folder(run_dir: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(run_dir).ok()?;
    let share = run_dir.join(FOLDER);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    match builder.create(&share) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }
    let share = folder_of(run_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&share, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    Some(share)
}

/// The mod's report in a share folder, if there is a good one.
pub fn read_game(share: &Path) -> Option<Game> {
    // Never through a link, never waiting on a pipe the game left.
    let bytes = crate::storage::plain::read_bytes(share, Path::new(GAME), MAX_BYTES)
        .ok()
        .flatten()?;
    parse_game(&bytes)
}

/// What the launcher asks of the mod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub seq: u64,
    pub folder: String,
    pub save: bool,
    pub hold: bool,
    pub open: bool,
    pub nicks: Vec<Nick>,
    /// The opening's key for the mark line (64 lowercase hex); sent only
    /// with `open`, which requires it.
    pub key: Option<String>,
}

fn valid_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Serialize)]
struct RawRequest<'a> {
    v: u32,
    seq: u64,
    folder: &'a str,
    save: bool,
    hold: bool,
    open: bool,
    nicks: Vec<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<&'a str>,
}

/// The request as the mod reads it; refuses a request the contract does not allow.
pub fn request_bytes(request: &Request) -> LauncherResult<Vec<u8>> {
    let mut nicks: Vec<&str> = Vec::with_capacity(request.nicks.len());
    for nick in &request.nicks {
        if !nicks.contains(&nick.as_str()) {
            nicks.push(nick.as_str());
        }
    }
    let key = request.key.as_deref().filter(|_| request.open);
    if request.seq == 0
        || !valid_folder(&request.folder)
        || nicks.len() > MAX_NICKS
        || (request.open && !key.is_some_and(valid_key))
    {
        return Err(LauncherError::invalid_input(
            "The game can’t accept this request.",
        ));
    }
    let bytes = serde_json::to_vec(&RawRequest {
        v: 1,
        seq: request.seq,
        folder: &request.folder,
        save: request.save,
        hold: request.hold,
        open: request.open,
        nicks,
        key,
    })
    .map_err(|_| LauncherError::internal("Couldn’t write the request to the game."))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(LauncherError::invalid_input(
            "The request to the game is too long.",
        ));
    }
    Ok(bytes)
}

/// Writes a request whole and private: it holds the opening's key, which other
/// accounts of the computer must not read (mode 0600 on Unix, no entry for every
/// user on Windows: `atomic::write_private`).
pub fn write_request(share: &Path, request: &Request) -> LauncherResult<()> {
    let bytes = request_bytes(request)?;
    match std::fs::symlink_metadata(share) {
        Ok(meta) if meta.is_dir() => {}
        _ => {
            return Err(LauncherError::invalid_input(
                "The folder the launcher shares with the game is gone.",
            ));
        }
    }
    // Inside the folder as opened: never through a link the game swaps in.
    crate::storage::plain::replace(share, REQUEST, &bytes, true)
        .map_err(|e| LauncherError::from_io(&e, "Sending the request to the game"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"v":1,"at":1762560000000,"host":"HostNick",
        "world":{"folder":"New World","name":"Мой мир"},"open":{"port":51234},
        "players":["Friend1"],"done":3,"saved":3,"error":null,"later":"ignored"}"#;

    fn with(field: &str, value: &str) -> Vec<u8> {
        let mut json: serde_json::Value = serde_json::from_str(GOOD).unwrap();
        json[field] = serde_json::from_str(value).unwrap();
        serde_json::to_vec(&json).unwrap()
    }

    fn nick(text: &str) -> Nick {
        Nick::parse(text).unwrap()
    }

    #[test]
    fn a_good_report_reads_and_unknown_fields_are_left() {
        let game = parse_game(GOOD.as_bytes()).unwrap();
        assert_eq!(game.host, Some(nick("HostNick")));
        assert_eq!(
            game.world,
            Some(World {
                folder: "New World".into(),
                name: "Мой мир".into()
            })
        );
        assert_eq!(game.port, Some(51234));
        assert_eq!(game.players, vec![nick("Friend1")]);
        assert_eq!((game.done, game.saved, game.error), (3, 3, None));
        assert!(game.fresh(1_762_560_010_000));
        assert!(!game.fresh(1_762_560_031_000));
        assert!(!game.fresh(1_762_559_960_000));

        let menu = br#"{"v":1,"at":5,"host":"HostNick","world":null,"open":null,
            "players":[],"done":0,"saved":0,"error":"bind"}"#;
        let menu = parse_game(menu).unwrap();
        assert_eq!((menu.world, menu.port), (None, None));
        assert_eq!(menu.error, Some(ModError::Bind));
        // In the menu the mod may not know the nick yet.
        let nobody = br#"{"v":1,"at":5,"host":null,"world":null,"open":null,
            "players":[],"done":0,"saved":0,"error":null}"#;
        assert_eq!(parse_game(nobody).unwrap().host, None);
        // A name the rooms cannot take: the world is seen, but no door opens.
        let short = br#"{"v":1,"at":5,"host":"Al","world":{"folder":"w","name":"W"},
            "open":null,"players":[],"done":0,"saved":0,"error":null}"#;
        let short = parse_game(short).unwrap();
        assert_eq!((short.host, short.host_unfit), (None, true));
        assert!(short.world.is_some());
        let opened = br#"{"v":1,"at":5,"host":"Al","world":{"folder":"w","name":"W"},
            "open":{"port":40000},"players":[],"done":0,"saved":0,"error":null}"#;
        assert_eq!(parse_game(opened), None);
    }

    #[test]
    fn junk_and_broken_rules_are_ignored_whole() {
        let refused: &[(&str, &str)] = &[
            ("v", "2"),
            ("v", "\"1\""),
            ("at", "0"),
            ("at", "-5"),
            ("host", "\"no\""),
            ("host", "\"Host Nick\""),
            ("host", "\"Хозяин\""),
            ("host", "null"),
            ("world", r#"{"folder":"..","name":"x"}"#),
            ("world", r#"{"folder":"a/b","name":"x"}"#),
            ("world", r#"{"folder":"a\\b","name":"x"}"#),
            ("world", r#"{"folder":"C:","name":"x"}"#),
            ("world", r#"{"folder":"","name":"x"}"#),
            ("world", r#"{"folder":" pad","name":"x"}"#),
            ("world", r#"{"folder":"a\u0007b","name":"x"}"#),
            ("world", r#"{"folder":"a","name":"line\nbreak"}"#),
            ("world", r#"{"folder":"a"}"#),
            ("open", r#"{"port":80}"#),
            ("open", r#"{"port":1023}"#),
            ("open", r#"{"port":65536}"#),
            ("open", r#"{"port":-1}"#),
            ("open", r#"{"port":"51234"}"#),
            ("players", r#"["HostNick"]"#),
            ("players", r#"["Friend1","Friend1"]"#),
            ("players", r#"["bad nick"]"#),
            (
                "players",
                r#"["a1","b2","c3","d4","e5","f6","g7","h8","i9"]"#,
            ),
            ("players", r#""Friend1""#),
            ("saved", "4"),
            ("done", "-1"),
            ("error", r#""reboot""#),
            ("error", "1"),
        ];
        for (field, value) in refused {
            assert_eq!(parse_game(&with(field, value)), None, "{field} = {value}");
        }
        let long_folder = format!(r#"{{"folder":"{}","name":"x"}}"#, "a".repeat(129));
        assert_eq!(parse_game(&with("world", &long_folder)), None);
        let long_name = format!(r#"{{"folder":"a","name":"{}"}}"#, "я".repeat(65));
        assert_eq!(parse_game(&with("world", &long_name)), None);
        let ok_name = format!(r#"{{"folder":"a","name":"{}"}}"#, "я".repeat(64));
        assert!(parse_game(&with("world", &ok_name)).is_some());

        // A listener without a world, guests without a listener.
        let no_world = with("world", "null");
        assert_eq!(parse_game(&no_world), None);
        let mut json: serde_json::Value = serde_json::from_str(GOOD).unwrap();
        json["open"] = serde_json::Value::Null;
        assert_eq!(parse_game(&serde_json::to_vec(&json).unwrap()), None);

        for junk in [
            &b""[..],
            b"null",
            b"[]",
            b"{}",
            b"{\"v\":1",
            b"\xff\xfe{}",
            &[b' '; 5000][..],
        ] {
            assert_eq!(parse_game(junk), None);
        }
        let mut big = GOOD.as_bytes().to_vec();
        big.extend(std::iter::repeat_n(b' ', 4096));
        assert_eq!(parse_game(&big), None);
    }

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn a_request_is_written_whole_and_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let share = make_folder(dir.path()).unwrap();
        let request = Request {
            seq: 2,
            folder: "New World".into(),
            save: false,
            hold: false,
            open: true,
            nicks: vec![nick("Friend1"), nick("Friend2"), nick("Friend1")],
            key: Some(KEY.into()),
        };
        write_request(&share, &request).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(share.join(REQUEST)).unwrap()).unwrap();
        assert_eq!(
            written,
            serde_json::json!({"v":1,"seq":2,"folder":"New World","save":false,
                "hold":false,"open":true,"nicks":["Friend1","Friend2"],"key":KEY})
        );
        let names: Vec<_> = std::fs::read_dir(&share)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [REQUEST], "no temporary file is left");

        let too_many = Request {
            nicks: (0..33).map(|i| nick(&format!("Friend{i}"))).collect(),
            ..request.clone()
        };
        assert!(write_request(&share, &too_many).is_err());
        for folder in ["", "..", "a/b", "a\nb"] {
            let bad = Request {
                folder: folder.into(),
                ..request.clone()
            };
            assert!(write_request(&share, &bad).is_err(), "{folder:?}");
        }
        // Opening needs a well-formed key; closing never sends one.
        for key in [
            None,
            Some(""),
            Some("0123"),
            Some(&KEY.to_uppercase()[..]),
            Some(&format!("{}0", KEY)[..]),
            Some(&KEY.replace('a', "g")[..]),
        ] {
            let bad = Request {
                key: key.map(str::to_owned),
                ..request.clone()
            };
            assert!(write_request(&share, &bad).is_err(), "{key:?}");
        }
        let closing = Request {
            open: false,
            ..request.clone()
        };
        write_request(&share, &closing).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(share.join(REQUEST)).unwrap()).unwrap();
        assert_eq!(written.get("key"), None);
        let zero = Request { seq: 0, ..request };
        assert!(write_request(&share, &zero).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn the_request_is_the_players_alone() {
        use crate::storage::atomic::acl::{dacl_of, names_everybody, wide_folder};
        // A data folder in `C:\` passes read to every user of the computer.
        let dir = wide_folder();
        let share = make_folder(dir.path()).unwrap();
        let request = Request {
            seq: 1,
            folder: "New World".into(),
            save: false,
            hold: false,
            open: true,
            nicks: vec![nick("Friend1")],
            key: Some(KEY.into()),
        };
        write_request(&share, &request).unwrap();
        write_request(&share, &Request { seq: 2, ..request }).unwrap();
        let dacl = dacl_of(&share.join(REQUEST));
        assert!(
            dacl.starts_with("D:P"),
            "it takes nothing from its folder: {dacl}"
        );
        assert!(!names_everybody(&dacl), "no entry for every user: {dacl}");
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_followed() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();

        // The share folder is the player's alone.
        let share = make_folder(dir.path()).unwrap();
        let mode = std::fs::metadata(&share).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        // A report that is a link to another file is not read.
        let target = outside.path().join("game.json");
        std::fs::write(&target, GOOD).unwrap();
        symlink(&target, share.join(GAME)).unwrap();
        assert_eq!(read_game(&share), None);
        std::fs::remove_file(share.join(GAME)).unwrap();
        std::fs::write(share.join(GAME), GOOD).unwrap();
        assert!(read_game(&share).is_some());

        // A request is not written through a link left as the file.
        let victim = outside.path().join("victim");
        std::fs::write(&victim, "keep").unwrap();
        symlink(&victim, share.join(REQUEST)).unwrap();
        let request = Request {
            seq: 1,
            folder: "New World".into(),
            save: true,
            hold: true,
            open: false,
            nicks: vec![],
            key: None,
        };
        write_request(&share, &request).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        assert!(
            !std::fs::symlink_metadata(share.join(REQUEST))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        // It holds the opening's key: the player's alone.
        let mode = std::fs::metadata(share.join(REQUEST))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);

        // A share folder that is a link is refused.
        let other = tempfile::tempdir().unwrap();
        symlink(outside.path(), other.path().join(FOLDER)).unwrap();
        assert_eq!(make_folder(other.path()), None);
        assert_eq!(folder_of(other.path()), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pipe_as_the_report_is_not_waited_on() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let share = make_folder(dir.path()).unwrap();
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            share.join(GAME),
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        )
        .unwrap();
        assert_eq!(read_game(&share), None);
        // Nor is a share folder that is a link to a good report.
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join(GAME), GOOD).unwrap();
        let linked = dir.path().join("linked");
        symlink(outside.path(), &linked).unwrap();
        assert_eq!(read_game(&linked), None);
    }

    #[test]
    fn a_report_too_large_on_disk_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let share = make_folder(dir.path()).unwrap();
        let mut big = GOOD.as_bytes().to_vec();
        big.extend(std::iter::repeat_n(b' ', 5000));
        std::fs::write(share.join(GAME), big).unwrap();
        assert_eq!(read_game(&share), None);
        std::fs::write(share.join(GAME), b"\x00\x01junk").unwrap();
        assert_eq!(read_game(&share), None);
    }
}
