//! Servers a friend can be invited to: which one the game joined, read
//! from its own log line, and the arguments that start the game straight into
//! one. Addresses come from other players' invites, so they are checked here
//! before they reach a command line: a host name, an IPv4 address or a
//! bracketed IPv6 address, and a port.
//!
//! From Minecraft 26.4 an address may carry a connection code and parameters
//! `code@play.example.com:25565?key=value&flag`. The game reads the
//! part after the last `?` as URI-escaped pairs, then a code before the first
//! `@` (the same as `?_id=code`), and sends both to the server, which may let in
//! only those with a code of its `allowed-connection-ids`. Checked against the
//! game's own `ServerAddress.parseString` of 26.4-snapshot-8. Older games get only
//! the host and port. The code is the player's: it never goes into logs,
//! statistics or Discord, and its `Debug` form leaves it out.

use crate::loader::LoaderKind;

/// The game's own default port.
const DEFAULT_PORT: u16 = 25565;
/// The longest whole address taken, with its code and parameters.
const MAX_FULL: usize = 512;
/// The longest host and port, as before 26.4.
const MAX_PLAIN: usize = 270;
const MAX_CODE: usize = 64;
const MAX_PARAMS: usize = 8;
const MAX_KEY: usize = 32;
const MAX_VALUE: usize = 128;
/// The game's key for the connection code; the other keys from `_` are its own.
const CODE_KEY: &str = "_id";

/// A server address: host and port, and on 26.4 and later a connection code and
/// parameters.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    /// Lower case, IPv6 in brackets.
    host: String,
    port: u16,
    code: Option<String>,
    /// As written, still escaped; a key without `=` has no value.
    params: Vec<(String, Option<String>)>,
}

impl std::fmt::Debug for Address {
    /// Host and port only: the code and parameters stay out of every log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Address({}", self.host_port())?;
        if !self.is_plain() {
            f.write_str(" with a code or parameters")?;
        }
        f.write_str(")")
    }
}

impl Address {
    /// A plain address the launcher made itself (a world with friends on loopback).
    pub fn plain(host: &str, port: u16) -> Self {
        Self {
            host: host.to_owned(),
            port,
            code: None,
            params: Vec::new(),
        }
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// `host:port`: what the game logs, Discord shows and old games join.
    pub fn host_port(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// No code and no parameters.
    pub fn is_plain(&self) -> bool {
        self.code.is_none() && self.params.is_empty()
    }

    /// The whole address, `code@host:port?k=v&flag`: for 26.4 and later, an
    /// invite and the server list. A plain one is [`Self::host_port`].
    pub fn full(&self) -> String {
        let mut out = String::new();
        if let Some(code) = &self.code {
            out.push_str(code);
            out.push('@');
        }
        out.push_str(&self.host_port());
        for (n, (key, value)) in self.params.iter().enumerate() {
            out.push(if n == 0 { '?' } else { '&' });
            out.push_str(key);
            if let Some(value) = value {
                out.push('=');
                out.push_str(value);
            }
        }
        out
    }

    /// What a game of `version_id` joins: the whole address from 26.4, host and
    /// port before (to an older game `code@host` would be a name that is not there).
    pub fn for_game(&self, version_id: &str) -> String {
        if takes_params(version_id) {
            self.full()
        } else {
            self.host_port()
        }
    }

    /// The host a status request names in its handshake: from 26.4 the code
    /// and parameters follow it, as the game sends them, so a server that lets in
    /// only its codes answers.
    pub fn handshake_host(&self) -> String {
        let mut out = self
            .host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let mut first = true;
        let mut put = |out: &mut String, part: &str| {
            out.push(if first { '?' } else { '&' });
            first = false;
            out.push_str(part);
        };
        if let Some(code) = &self.code {
            put(&mut out, &format!("{CODE_KEY}={code}"));
        }
        for (key, value) in &self.params {
            match value {
                Some(value) => put(&mut out, &format!("{key}={value}")),
                None => put(&mut out, key),
            }
        }
        out
    }

    /// The same server, whatever code or parameters either has.
    pub fn same_server(&self, other: &Self) -> bool {
        self.host == other.host && self.port == other.port
    }

    /// The same code and parameters.
    fn same_extras(&self, other: &Self) -> bool {
        self.code == other.code && self.params == other.params
    }
}

/// `play.example.com:25565`, `192.0.2.7:25565` or `[2001:db8::1]:25565`, with
/// the port optional (25565), and before them a code (`code@`) and after them
/// parameters (`?key=value&flag`). `None` for anything else: nothing is cleaned,
/// an address with anything odd is refused whole.
pub fn parse(text: &str) -> Option<Address> {
    let text = text.trim();
    if text.is_empty()
        || text.len() > MAX_FULL
        || text.starts_with('-')
        || !text
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'#' | b'\\' | b'"'))
    {
        return None;
    }
    let (rest, query) = match text.split_once('?') {
        Some((rest, query)) => (rest, Some(query)),
        None => (text, None),
    };
    let (code, rest) = match rest.split_once('@') {
        Some((code, rest)) => (Some(code), rest),
        None => (None, rest),
    };
    if code.is_some_and(|c| !valid_code(c)) {
        return None;
    }
    let (host, port) = parse_plain(rest)?;
    let mut code = code.map(str::to_owned);
    let mut params: Vec<(String, Option<String>)> = Vec::new();
    if let Some(query) = query {
        if query.is_empty() {
            return None;
        }
        for pair in query.split('&') {
            let (key, value) = match pair.split_once('=') {
                Some((key, value)) => (key, Some(value)),
                None => (pair, None),
            };
            if !valid_key(key) || params.iter().any(|(k, _)| k == key) {
                return None;
            }
            if key == CODE_KEY {
                // Only one code, and only the game's own characters.
                match value {
                    Some(value) if code.is_none() && valid_code(value) => {
                        code = Some(value.to_owned());
                    }
                    _ => return None,
                }
                params.push((key.to_owned(), None));
                continue;
            }
            if key.starts_with('_') || value.is_some_and(|v| !valid_value(v)) {
                return None;
            }
            params.push((key.to_owned(), value.map(str::to_owned)));
        }
        params.retain(|(k, _)| k != CODE_KEY);
        if params.len() > MAX_PARAMS {
            return None;
        }
    }
    Some(Address {
        host,
        port,
        code,
        params,
    })
}

/// A plain address only (`host:port`), as monitoring, server ads and the
/// catalog take it: one with a code or parameters is `None`.
pub fn parse_address(text: &str) -> Option<(String, u16)> {
    let address = parse(text)?;
    address.is_plain().then_some((address.host, address.port))
}

/// Host and port: what was the whole of an address before 26.4.
fn parse_plain(text: &str) -> Option<(String, u16)> {
    if text.is_empty() || text.len() > MAX_PLAIN {
        return None;
    }
    let (host, port) = if let Some(rest) = text.strip_prefix('[') {
        let (inner, after) = rest.split_once(']')?;
        let port = match after {
            "" => DEFAULT_PORT,
            _ => after.strip_prefix(':')?.parse().ok()?,
        };
        inner.parse::<std::net::Ipv6Addr>().ok()?;
        (format!("[{inner}]"), port)
    } else {
        let (host, port) = match text.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (text, DEFAULT_PORT),
        };
        if !valid_host(host) {
            return None;
        }
        (host.to_ascii_lowercase(), port)
    };
    (port != 0).then_some((host, port))
}

/// A connection code: 1 to 64 of the characters URIs leave unescaped.
fn valid_code(code: &str) -> bool {
    (1..=MAX_CODE).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-'))
}

/// A parameter's key: 1 to 32 letters, digits, `.`, `_` and `-`; of the game's
/// own keys (from `_`) only the code's.
fn valid_key(key: &str) -> bool {
    (1..=MAX_KEY).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && (!key.starts_with('_') || key == CODE_KEY)
}

/// A value: up to 128 letters, digits, `.`, `_`, `-` and `%XX` escapes. A `+`
/// (a space to the game) and anything else is refused.
fn valid_value(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() > MAX_VALUE {
        return false;
    }
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                if !bytes
                    .get(at + 1..at + 3)
                    .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit))
                {
                    return false;
                }
                at += 3;
            }
            b if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-') => at += 1,
            _ => return false,
        }
    }
    true
}

/// Whether the game takes a code and parameters in its address: Minecraft 26.4
/// and later (26.4 Snapshot 1 was the first, on 22 September 2026), by the
/// version's id. Every id of these has the form `26.4`, `26.4-snapshot-1`,
/// `26.4-pre-1`, `27.1`; anything else (older releases, week snapshots such as
/// `25w14a`, April Fools versions) is an older game.
pub fn takes_params(version_id: &str) -> bool {
    let mut parts = version_id.splitn(3, '.');
    let year = parts.next().and_then(|y| y.parse::<u32>().ok());
    let drop = parts.next().and_then(|d| {
        let digits: String = d.chars().take_while(char::is_ascii_digit).collect();
        let rest = &d[digits.len()..];
        // `26.4`, `26.4.1`, `26.4-snapshot-1`: nothing but a suffix after the digits.
        (!digits.is_empty() && (rest.is_empty() || rest.starts_with('-')))
            .then(|| digits.parse::<u32>().ok())
            .flatten()
    });
    match (year, drop) {
        (Some(year), Some(drop)) => year > 26 && year < 100 || year == 26 && drop >= 4,
        _ => false,
    }
}

/// The whole address of the server the game reported (`host:port`, from its log)
/// for an invite: the address the launcher started it with, when it is that
/// server; else the one entry of the installation's server list (`servers.dat`)
/// for that server. With none, or entries with other codes, the invite goes
/// without a code: the launcher does not guess.
pub fn invite_address<'a>(
    seen: &str,
    joined: Option<&Address>,
    listed: impl IntoIterator<Item = &'a str>,
) -> String {
    let Some(seen) = parse(seen) else {
        return seen.to_owned();
    };
    if let Some(joined) = joined.filter(|j| j.same_server(&seen)) {
        return joined.full();
    }
    let mut found: Option<Address> = None;
    for entry in listed.into_iter().filter_map(parse) {
        if !entry.same_server(&seen) {
            continue;
        }
        match &found {
            None => found = Some(entry),
            Some(one) if one.same_extras(&entry) => {}
            Some(_) => return seen.host_port(),
        }
    }
    found.map_or_else(|| seen.host_port(), |one| one.full())
}

/// A DNS name (letters, digits, hyphens, dots; labels of 1 to 63) or an IPv4
/// address.
fn valid_host(host: &str) -> bool {
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        // A name ends in letters; all digits would be a bad IPv4 address.
        && host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.bytes().any(|b| b.is_ascii_alphabetic()))
}

/// The server in the game's own line "Connecting to play.example.com, 25565"
/// (in plain or XML log output), as `host:port`. The game writes the host and
/// port only, never a code (26.4 too), and an IPv6 address without brackets.
///
/// The words must start the game's own message, so chat that repeats them names no
/// server; `bare` takes them at the start of a line too ([`prints_bare`]).
pub fn connecting_to(line: &str, bare: bool) -> Option<String> {
    const MARK: &str = "Connecting to ";
    let at = line.find(MARK)?;
    let before = &line[..at];
    let once = |end: &str| before.ends_with(end) && before.matches(end).count() == 1;
    let starts_message = before.trim() == "<log4j:Message><![CDATA["
        || once("]: ")
        || once("[INFO] ")
        || (bare && before.is_empty());
    if !starts_message || before.contains("[CHAT]") {
        return None;
    }
    let rest = &line[at + MARK.len()..];
    let (host, rest) = rest.split_once(", ")?;
    let port: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let host = if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    let (host, port) = parse_address(&format!("{host}:{port}"))?;
    Some(format!("{host}:{port}"))
}

/// Whether a version writes its own messages to the output as they are, without a log's
/// prefix: before 1.3. Those versions never write the chat there.
pub fn prints_bare(version_id: &str) -> bool {
    version_id.starts_with(['a', 'b', 'c', 'r'])
        || version_id
            .strip_prefix("1.")
            .and_then(|rest| rest.split('.').next())
            .is_some_and(|minor| matches!(minor, "0" | "1" | "2"))
}

/// Arguments that start the game straight into the server: quick play for
/// 1.20 and later (and snapshots), with the whole address from 26.4;
/// `--server`/`--port` before. Minecraft ignores options it does not know.
pub fn join_arguments(version_id: &str, address: &Address) -> Vec<String> {
    if quick_play(version_id) {
        vec![
            "--quickPlayMultiplayer".into(),
            address.for_game(version_id),
        ]
    } else {
        vec![
            "--server".into(),
            address
                .host()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned(),
            "--port".into(),
            address.port().to_string(),
        ]
    }
}

/// Arguments that open a single-player world of the saves at once: where
/// [`opens_worlds`] says so; elsewhere the game starts at its menu.
pub fn world_arguments(version_id: &str, loader: Option<LoaderKind>, world: &str) -> Vec<String> {
    if opens_worlds(version_id, loader) {
        vec!["--quickPlaySingleplayer".into(), world.to_owned()]
    } else {
        Vec::new()
    }
}

/// Whether the game of `version_id` opens a single-player world at once
/// (`--quickPlaySingleplayer`): 1.20 and later, and snapshots since 23w14a. Not Forge of
/// 1.20.2 to 1.21.5: it opens the world before it starts its events, so the world has no
/// loot data, and the game crashes once a block drops something, with no mod at all. Seen
/// on 1.20.4, 1.21.1 and 1.21.5; 1.20.1 and 1.21.8 play on (2026-12-25).
pub fn opens_worlds(version_id: &str, loader: Option<LoaderKind>) -> bool {
    quick_play(version_id)
        && !(loader == Some(LoaderKind::Forge) && forge_opens_worlds_too_early(version_id))
}

fn forge_opens_worlds_too_early(version_id: &str) -> bool {
    let mut parts = version_id.split('.').map(str::parse::<u32>);
    let (Some(Ok(1)), Some(Ok(minor))) = (parts.next(), parts.next()) else {
        return false;
    };
    let patch = match parts.next() {
        Some(patch) => patch.unwrap_or(0),
        None => 0,
    };
    (minor == 20 && patch >= 2) || (minor == 21 && patch <= 5)
}

/// Quick play came with 1.20 (snapshot 23w14a).
pub(crate) fn quick_play(version_id: &str) -> bool {
    if let Some(week) = super::onboarding::weekly(version_id) {
        return week >= (23, 14);
    }
    let mut parts = version_id.split(['.', '-', ' ']);
    match (parts.next(), parts.next()) {
        (Some("1"), Some(minor)) => minor.parse::<u32>().is_ok_and(|m| m >= 20),
        // A version named by its year (26.1); an April Fools' game names none.
        (Some(year), _) => year.len() == 2 && year.parse::<u32>().is_ok_and(|y| y >= 26),
        _ => false,
    }
}

/// The arguments without those that join a server or open a world straight
/// away (`--server`, `--port`, `--quickPlay…`) and their values.
pub fn without_joins(arguments: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(arguments.len());
    let mut skip = false;
    for arg in arguments {
        if std::mem::take(&mut skip) && !arg.starts_with("--") {
            continue;
        }
        let name = arg.split('=').next().unwrap_or_default();
        if matches!(name, "--server" | "--port") || name.starts_with("--quickPlay") {
            skip = !arg.contains('=');
            continue;
        }
        out.push(arg);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_opens_at_once_only_with_quick_play() {
        assert_eq!(
            world_arguments("1.21.4", None, "My World"),
            ["--quickPlaySingleplayer", "My World"]
        );
        assert!(world_arguments("1.19.4", None, "My World").is_empty());
        assert!(world_arguments("b1.7.3", None, "My World").is_empty());
    }

    #[test]
    fn a_world_does_not_open_at_once_on_the_forge_that_crashes_there() {
        use LoaderKind::{Fabric, Forge, NeoForge};
        for game in [
            "1.20.2", "1.20.4", "1.20.6", "1.21", "1.21.1", "1.21.4", "1.21.5",
        ] {
            assert!(!opens_worlds(game, Some(Forge)), "{game}");
            assert!(
                world_arguments(game, Some(Forge), "World").is_empty(),
                "{game}"
            );
            for loader in [None, Some(Fabric), Some(NeoForge)] {
                assert!(opens_worlds(game, loader), "{game} {loader:?}");
            }
        }
        for game in ["1.20", "1.20.1", "1.21.6", "1.21.8", "1.21.11", "26.4.1"] {
            assert!(opens_worlds(game, Some(Forge)), "{game}");
        }
        assert!(!opens_worlds("1.19.4", Some(Forge)));
    }

    /// The set the interface's check reads too (`src/lib/serverAddress.test.ts`).
    const CASES: &str = include_str!("../../../tests/fixtures/server-addresses.json");

    #[test]
    fn addresses_are_checked_as_the_shared_set_says() {
        let cases: serde_json::Value = serde_json::from_str(CASES).unwrap();
        for case in cases["valid"].as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            let address = parse(text).unwrap_or_else(|| panic!("{text:?} is an address"));
            assert_eq!(
                address.host_port(),
                case["hostPort"].as_str().unwrap(),
                "{text}"
            );
            assert_eq!(address.full(), case["full"].as_str().unwrap(), "{text}");
            // The whole address reads back as itself.
            assert_eq!(parse(&address.full()).as_ref(), Some(&address), "{text}");
            assert_eq!(
                parse_address(text).is_some(),
                address.is_plain(),
                "only a plain address is plain: {text}"
            );
        }
        for case in cases["invalid"].as_array().unwrap() {
            let text = case.as_str().unwrap();
            assert_eq!(parse(text), None, "{text:?}");
            assert_eq!(parse_address(text), None, "{text:?}");
        }
    }

    #[test]
    fn plain_addresses_are_names_or_ip_addresses_with_a_port() {
        for (text, host, port) in [
            ("play.example.com:25565", "play.example.com", 25565),
            ("Play.Example.COM", "play.example.com", 25565),
            ("192.0.2.7:25570", "192.0.2.7", 25570),
            ("[2001:db8::1]:25565", "[2001:db8::1]", 25565),
        ] {
            assert_eq!(parse_address(text), Some((host.to_owned(), port)), "{text}");
        }
        // Monitoring, ads and the catalog take no code (variant B).
        assert_eq!(parse_address("abc@play.example.com"), None);
        assert_eq!(parse_address("play.example.com?k=v"), None);
    }

    #[test]
    fn the_code_stays_out_of_the_debug_form() {
        let address = parse("s3cr3t@play.example.com:25570?room=r1ddle").unwrap();
        let shown = format!("{address:?}");
        assert!(
            !shown.contains("s3cr3t") && !shown.contains("r1ddle"),
            "{shown}"
        );
        assert!(shown.contains("play.example.com:25570"), "{shown}");
    }

    #[test]
    fn only_26_4_and_later_take_a_code() {
        for id in [
            "26.4",
            "26.4-snapshot-1",
            "26.4-snapshot-8",
            "26.4-pre-1",
            "26.4-rc-2",
            "26.4.1",
            "26.5",
            "27.1",
        ] {
            assert!(takes_params(id), "{id}");
        }
        for id in [
            "26.3",
            "26.3-rc-3",
            "26.3.1",
            "26.1",
            "1.21.11",
            "1.26.4",
            "1.20",
            "25w14a",
            "26w14a",
            "b1.7.3",
            "3D Shareware v1.34",
            "26",
            "26.x",
            "26.4x",
            "",
        ] {
            assert!(!takes_params(id), "{id}");
        }
    }

    #[test]
    fn an_older_game_gets_only_host_and_port() {
        let address = parse("abc@play.example.com:25570?k=v").unwrap();
        assert_eq!(
            join_arguments("26.4-snapshot-8", &address),
            ["--quickPlayMultiplayer", "abc@play.example.com:25570?k=v"]
        );
        assert_eq!(
            join_arguments("1.21.11", &address),
            ["--quickPlayMultiplayer", "play.example.com:25570"]
        );
        assert_eq!(
            join_arguments("1.12.2", &address),
            ["--server", "play.example.com", "--port", "25570"]
        );
    }

    #[test]
    fn an_invite_finds_the_code_where_it_is_sure() {
        let seen = "play.example.com:25570";
        let joined = parse("abc@play.example.com:25570").unwrap();
        // The launcher's own start into that server.
        assert_eq!(
            invite_address(seen, Some(&joined), ["xyz@play.example.com:25570"]),
            "abc@play.example.com:25570"
        );
        // Started into another server: the list decides.
        let other = parse("abc@other.example.com").unwrap();
        assert_eq!(
            invite_address(seen, Some(&other), ["xyz@Play.Example.com:25570?k=v"]),
            "xyz@play.example.com:25570?k=v"
        );
        // The same code twice is one entry.
        assert_eq!(
            invite_address(
                seen,
                None,
                [
                    "xyz@play.example.com:25570",
                    "play.example.com:25570?_id=xyz"
                ]
            ),
            "xyz@play.example.com:25570"
        );
        // Two codes, or a code and none: no guess.
        for listed in [
            &["a@play.example.com:25570", "b@play.example.com:25570"][..],
            &["a@play.example.com:25570", "play.example.com:25570"][..],
            &["a@play.example.com:25565", "junk@@"][..],
            &[][..],
        ] {
            assert_eq!(invite_address(seen, None, listed.iter().copied()), seen);
        }
        // Another port is another server.
        assert_eq!(
            invite_address(seen, None, ["a@play.example.com"]),
            "play.example.com:25570"
        );
    }

    #[test]
    fn the_server_comes_from_the_games_line() {
        assert_eq!(
            connecting_to(
                "[12:01:02] [Render thread/INFO]: Connecting to Play.Example.com, 25565",
                false
            )
            .as_deref(),
            Some("play.example.com:25565")
        );
        assert_eq!(
            connecting_to(
                "<log4j:Message><![CDATA[Connecting to 192.0.2.7, 25570]]></log4j:Message>",
                false
            )
            .as_deref(),
            Some("192.0.2.7:25570")
        );
        assert_eq!(
            connecting_to(
                "[12:01:02] [Render thread/INFO]: Connecting to 2001:db8::1, 25565",
                false
            )
            .as_deref(),
            Some("[2001:db8::1]:25565")
        );
        // 1.3 to 1.6, and the versions before with no prefix at all.
        assert_eq!(
            connecting_to(
                "2013-07-01 12:01:02 [CLIENT] [INFO] Connecting to play.example.com, 25565",
                false
            )
            .as_deref(),
            Some("play.example.com:25565")
        );
        let bare = "Connecting to play.example.com, 25565";
        assert_eq!(
            connecting_to(bare, prints_bare("b1.7.3")).as_deref(),
            Some("play.example.com:25565")
        );
        for version in ["1.3.2", "1.12.2", "1.20.1", "26.4.1", "24w14a"] {
            assert_eq!(connecting_to(bare, prints_bare(version)), None);
        }
        assert_eq!(connecting_to("Connecting to evil host, 1", true), None);
        assert_eq!(
            connecting_to("Connecting to abc@evil.example.com, 1", true),
            None
        );
        assert_eq!(connecting_to("Connected to the world", true), None);
        // Chat, a server's text on its own line and a title are not the game's line.
        for said in [
            "[12:01:02] [Render thread/INFO]: [CHAT] <Bob> Connecting to evil.example.com, 25565",
            "[12:01:02] [Render thread/INFO]: [System] [CHAT] ]: Connecting to evil.example.com, 1",
            "  <log4j:Message><![CDATA[[CHAT] Connecting to evil.example.com, 25565]]>",
            "2013-07-01 12:01:02 [CLIENT] [INFO] [CHAT] Connecting to evil.example.com, 25565",
            " Connecting to evil.example.com, 25565",
        ] {
            assert_eq!(connecting_to(said, true), None, "{said}");
        }
    }

    #[test]
    fn quick_play_is_told_by_the_versions_own_age() {
        for new in [
            "1.20",
            "1.21.11",
            "23w14a",
            "25w14craftmine",
            "26.1",
            "26.4-snapshot-1",
        ] {
            assert!(quick_play(new), "{new}");
        }
        for old in [
            "1.19.4",
            "1.7.10",
            "23w13a_or_b",
            "22w13oneblockatatime",
            "18w50a",
            "20w14infinite",
            "3D Shareware v1.34",
            "1_14_combat-212796",
            "b1.7.3",
            "rd-132211",
            "inf-20100618",
        ] {
            assert!(!quick_play(old), "{old}");
        }
    }

    #[test]
    fn new_versions_join_with_quick_play() {
        assert_eq!(
            join_arguments("1.21.1", &Address::plain("play.example.com", 25565)),
            ["--quickPlayMultiplayer", "play.example.com:25565"]
        );
        assert_eq!(
            join_arguments("1.20", &Address::plain("[2001:db8::1]", 25565)),
            ["--quickPlayMultiplayer", "[2001:db8::1]:25565"]
        );
        assert_eq!(
            join_arguments("24w14a", &Address::plain("a.example.com", 25565))[0],
            "--quickPlayMultiplayer"
        );
        assert_eq!(
            join_arguments("1.12.2", &Address::plain("play.example.com", 25566)),
            ["--server", "play.example.com", "--port", "25566"]
        );
        assert_eq!(
            join_arguments("b1.7.3", &Address::plain("a.example.com", 1))[0],
            "--server"
        );
    }

    #[test]
    fn a_probe_run_drops_every_join() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            without_joins(args(&[
                "--width",
                "800",
                "--server",
                "a.example.com",
                "--port",
                "25565",
                "--quickPlaySingleplayer",
                "My World",
                "--quickPlayMultiplayer=b.example.com",
                "--quickPlayPath",
                "x.json",
                "--fullscreen",
            ])),
            args(&["--width", "800", "--fullscreen"])
        );
        assert_eq!(without_joins(args(&["--server"])), Vec::<String>::new());
    }
}
