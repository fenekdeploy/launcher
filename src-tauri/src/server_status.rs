//! The live status of a server of the player's own list (stage 3): what the
//! game's "Multiplayer" menu shows, asked the same way (Server List Ping) from the
//! player's computer. Only servers of the shared list are asked, at most
//! [`AT_ONCE`] at a time and each at most once a [`FRESH`], with [`TIMEOUT`] for
//! the whole exchange and an answer no larger than the game takes. The answer is
//! kept in memory only; nothing of it, nor the address, is logged or sent.
//!
//! An address without a port goes to 25565: the launcher has no SRV resolver yet,
//! so a server reached through an SRV record may not answer there, and its status
//! is then unknown rather than offline.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::launch::server::Address;
use crate::worlds::protocol::{
    decode_varint, read_string, write_packet, write_string, write_varint,
};

/// How long one server may take: name lookup, connection, answer and ping.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// A status asked again within this is the one kept.
pub const FRESH: Duration = Duration::from_secs(60);
/// Servers asked at once.
pub const AT_ONCE: usize = 4;
/// Statuses kept in memory.
const KEPT: usize = 1000;
/// The game's own cap on the status JSON: 32767 characters of up to 4 bytes, and
/// the packet's id and length.
const MAX_PACKET: usize = 4 * 32_767 + 16;
/// The protocol number sent: any works for a status, the game's own differs.
const PROTOCOL: i32 = 767;
const MAX_VERSION: usize = 64;
const MAX_MOTD: usize = 256;
/// How deep a chat component of the description is read.
const MAX_DEPTH: usize = 8;
/// More players than any server has: a larger number is not believed.
const MAX_PLAYERS: i64 = 10_000_000;

/// What the server said, as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Status {
    /// It answered.
    Up {
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        online: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ping_ms: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        motd: Option<String>,
    },
    /// No answer at an address with its port.
    Down,
    /// No answer, and the address has no port: it may live behind an SRV record.
    Unknown,
}

/// Statuses asked lately, by the whole address in lower case.
#[derive(Clone)]
pub struct Statuses {
    kept: Arc<Mutex<HashMap<String, (Instant, Status)>>>,
    gate: Arc<tokio::sync::Semaphore>,
}

/// The launcher's one set of statuses.
pub fn statuses() -> &'static Statuses {
    static ALL: std::sync::OnceLock<Statuses> = std::sync::OnceLock::new();
    ALL.get_or_init(Statuses::new)
}

impl Default for Statuses {
    fn default() -> Self {
        Self::new()
    }
}

impl Statuses {
    pub fn new() -> Self {
        Self {
            kept: Arc::default(),
            gate: Arc::new(tokio::sync::Semaphore::new(AT_ONCE)),
        }
    }

    /// The server's status, asked now unless one is fresh.
    pub async fn of(&self, address: &str) -> Status {
        let key = address.trim().to_ascii_lowercase();
        if let Some((at, status)) = crate::sync::lock(&self.kept).get(&key)
            && at.elapsed() < FRESH
        {
            return status.clone();
        }
        let Ok(_turn) = self.gate.acquire().await else {
            return Status::Unknown;
        };
        // Another ask may have filled it while this one waited.
        if let Some((at, status)) = crate::sync::lock(&self.kept).get(&key)
            && at.elapsed() < FRESH
        {
            return status.clone();
        }
        let status = ask(address).await;
        let mut kept = crate::sync::lock(&self.kept);
        if kept.len() >= KEPT {
            kept.retain(|_, (at, _)| at.elapsed() < FRESH);
            if kept.len() >= KEPT {
                kept.clear();
            }
        }
        kept.insert(key, (Instant::now(), status.clone()));
        status
    }
}

/// Whether the address names its port; without one the game looks for an SRV record.
fn has_port(text: &str) -> bool {
    let text = text.trim();
    let rest = text.split_once('@').map_or(text, |(_, rest)| rest);
    let rest = rest.rsplit_once('?').map_or(rest, |(rest, _)| rest);
    if rest.starts_with('[') {
        rest.contains("]:")
    } else {
        rest.contains(':')
    }
}

/// Asks the server at `text`. Anything unexpected is no answer.
pub async fn ask(text: &str) -> Status {
    let Some(address) = crate::launch::server::parse(text) else {
        return Status::Unknown;
    };
    let silent = if has_port(text) {
        Status::Down
    } else {
        Status::Unknown
    };
    let Ok(Some((mut stream, mut status))) =
        tokio::time::timeout(TIMEOUT, exchange(&address)).await
    else {
        return silent;
    };
    // The ping has its own wait: a server (or a proxy before it) that does not
    // answer it still answered the status.
    if let Ok(Some(ms)) = tokio::time::timeout(PING_WAIT, ping(&mut stream)).await
        && let Status::Up { ping_ms, .. } = &mut status
    {
        *ping_ms = Some(ms);
    }
    status
}

/// How long the ping after a status is waited for.
const PING_WAIT: Duration = Duration::from_secs(2);

/// The ping: the time the server takes to send back a number.
async fn ping(stream: &mut TcpStream) -> Option<u32> {
    let started = Instant::now();
    let mut ping = Vec::with_capacity(16);
    write_packet(&mut ping, 0x01, &0x0120_i64.to_be_bytes()).ok()?;
    stream.write_all(&ping).await.ok()?;
    match read_packet(stream).await {
        Some((0x01, back)) if back == 0x0120_i64.to_be_bytes() => {
            u32::try_from(started.elapsed().as_millis()).ok()
        }
        _ => None,
    }
}

async fn exchange(address: &Address) -> Option<(TcpStream, Status)> {
    let host = address.host().trim_start_matches('[').trim_end_matches(']');
    let mut stream = TcpStream::connect((host, address.port())).await.ok()?;
    let mut handshake = Vec::with_capacity(64);
    write_varint(&mut handshake, PROTOCOL);
    write_string(&mut handshake, &address.handshake_host());
    handshake.extend_from_slice(&address.port().to_be_bytes());
    write_varint(&mut handshake, 1);
    let mut out = Vec::with_capacity(96);
    write_packet(&mut out, 0x00, &handshake).ok()?;
    write_packet(&mut out, 0x00, &[]).ok()?;
    stream.write_all(&out).await.ok()?;
    let (id, body) = read_packet(&mut stream).await?;
    if id != 0x00 {
        return None;
    }
    let (json, _) = read_string(&body, MAX_PACKET).ok()?;
    let status = parse(&json)?;
    Some((stream, status))
}

async fn read_packet(stream: &mut TcpStream) -> Option<(i32, Vec<u8>)> {
    let mut head = Vec::with_capacity(5);
    let length = loop {
        let byte = stream.read_u8().await.ok()?;
        head.push(byte);
        if let Some((length, _)) = decode_varint(&head).ok()? {
            break usize::try_from(length).ok()?;
        }
    };
    if length == 0 || length > MAX_PACKET {
        return None;
    }
    let mut payload = vec![0u8; length];
    stream.read_exact(&mut payload).await.ok()?;
    let (id, used) = decode_varint(&payload).ok()??;
    Some((id, payload.split_off(used)))
}

/// Text as shown: without `§` codes, control characters and marks that turn text,
/// cut to `max` characters.
fn shown(text: &str, max: usize) -> Option<String> {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
            continue;
        }
        if c.is_control() && c != '\n'
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            continue;
        }
        out.push(if c == '\n' { ' ' } else { c });
    }
    let out: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let out: String = out.chars().take(max).collect();
    (!out.is_empty()).then_some(out)
}

/// The plain text of a description: a string, or a chat component with `text` and
/// `extra` (and older `translate`, shown as its key is not).
fn description(value: &serde_json::Value, depth: usize, out: &mut String) {
    if depth > MAX_DEPTH || out.len() > 4 * MAX_MOTD {
        return;
    }
    match value {
        serde_json::Value::String(text) => out.push_str(text),
        serde_json::Value::Array(items) => {
            for item in items.iter().take(64) {
                description(item, depth + 1, out);
            }
        }
        serde_json::Value::Object(fields) => {
            if let Some(serde_json::Value::String(text)) = fields.get("text") {
                out.push_str(text);
            }
            if let Some(extra) = fields.get("extra") {
                description(extra, depth + 1, out);
            }
        }
        _ => {}
    }
}

fn count(value: Option<&serde_json::Value>) -> Option<u32> {
    let n = value?.as_i64()?;
    if (0..=MAX_PLAYERS).contains(&n) {
        u32::try_from(n).ok()
    } else {
        None
    }
}

fn parse(json: &str) -> Option<Status> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let value = value.as_object()?;
    let players = value.get("players");
    let mut motd = String::new();
    if let Some(about) = value.get("description") {
        description(about, 0, &mut motd);
    }
    Some(Status::Up {
        version: value
            .get("version")
            .and_then(|v| v.get("name"))
            .and_then(serde_json::Value::as_str)
            .and_then(|name| shown(name, MAX_VERSION)),
        online: count(players.and_then(|p| p.get("online"))),
        max: count(players.and_then(|p| p.get("max"))),
        ping_ms: None,
        motd: shown(&motd, MAX_MOTD),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worlds::protocol::{read_packet as read_sync, read_varint};
    use std::io::Write as _;
    use std::net::TcpListener;

    fn response(json: &str) -> Vec<u8> {
        let mut body = Vec::new();
        write_string(&mut body, json);
        let mut wire = Vec::new();
        write_packet(&mut wire, 0, &body).unwrap();
        wire
    }

    /// A server on loopback that answers `answer` and the ping; returns its port and
    /// the handshake host it was sent.
    fn serve(answer: Vec<u8>) -> (u16, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let (id, body) = read_sync(&mut stream, 1024).unwrap();
            assert_eq!(id, 0);
            let mut at = &body[..];
            assert_eq!(read_varint(&mut at).unwrap(), PROTOCOL);
            let (host, _) = read_string(at, 600).unwrap();
            let _ = tx.send(host);
            let (id, _) = read_sync(&mut stream, 1024).unwrap();
            assert_eq!(id, 0);
            stream.write_all(&answer).unwrap();
            if let Ok((1, number)) = read_sync(&mut stream, 1024) {
                let mut wire = Vec::new();
                write_packet(&mut wire, 1, &number).unwrap();
                let _ = stream.write_all(&wire);
            }
        });
        (port, rx)
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn a_status_is_read_as_the_menu_shows_it() {
        let json = serde_json::json!({
            "version": {"name": "§cPaper 1.21.10", "protocol": 773},
            "players": {"max": 20, "online": 3},
            "description": {"text": "§aДом, ", "extra": [{"text": "милый\nдом"}, {"text": "\u{202e}!"}]},
        });
        let (port, host) = serve(response(&json.to_string()));
        let status = runtime().block_on(ask(&format!("127.0.0.1:{port}")));
        let Status::Up {
            version,
            online,
            max,
            ping_ms,
            motd,
        } = status
        else {
            panic!("{status:?}");
        };
        assert_eq!(version.as_deref(), Some("Paper 1.21.10"));
        assert_eq!((online, max), (Some(3), Some(20)));
        assert!(ping_ms.is_some());
        assert_eq!(motd.as_deref(), Some("Дом, милый дом!"));
        assert_eq!(host.recv().unwrap(), "127.0.0.1");
    }

    #[test]
    fn a_coded_address_sends_its_code_in_the_handshake() {
        let (port, host) = serve(response(r#"{"players":{"max":1,"online":0}}"#));
        let status = runtime().block_on(ask(&format!("c0de@127.0.0.1:{port}?room=r1")));
        assert!(matches!(status, Status::Up { .. }));
        assert_eq!(host.recv().unwrap(), "127.0.0.1?_id=c0de&room=r1");
    }

    #[test]
    fn junk_answers_are_no_answer() {
        for answer in [
            b"\xff\xff\xff\xff\xff\xff".to_vec(),
            response("not json"),
            response("[1,2,3]"),
            {
                // Larger than the game takes.
                let mut wire = Vec::new();
                write_varint(&mut wire, i32::try_from(MAX_PACKET + 1).unwrap());
                wire
            },
        ] {
            let (port, _) = serve(answer);
            assert_eq!(
                runtime().block_on(ask(&format!("127.0.0.1:{port}"))),
                Status::Down
            );
        }
    }

    #[test]
    fn numbers_and_texts_are_bounded() {
        let long = "x".repeat(10_000);
        let Some(Status::Up {
            version,
            online,
            max,
            motd,
            ..
        }) = parse(&format!(
            r#"{{"version":{{"name":"{long}"}},"players":{{"max":-5,"online":99999999999}},"description":"{long}"}}"#
        ))
        else {
            panic!();
        };
        assert_eq!(version.map(|v| v.chars().count()), Some(MAX_VERSION));
        assert_eq!((online, max), (None, None));
        assert_eq!(motd.map(|m| m.chars().count()), Some(MAX_MOTD));
        // A deep component is read only so far.
        let deep = format!("{}\"a\"{}", r#"{"extra":["#.repeat(40), "]}".repeat(40));
        assert!(parse(&format!(r#"{{"description":{deep}}}"#)).is_some());
    }

    #[test]
    fn silence_is_offline_with_a_port_and_unknown_without() {
        // A port nobody listens on.
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let rt = runtime();
        assert_eq!(rt.block_on(ask(&format!("127.0.0.1:{port}"))), Status::Down);
        assert_eq!(rt.block_on(ask("not an address")), Status::Unknown);
        assert!(has_port("c0de@a.example:1?x=1"));
        assert!(!has_port("c0de@a.example?x=1"));
        assert!(has_port("[::1]:25565"));
        assert!(!has_port("[::1]"));
    }

    #[test]
    fn a_fresh_status_is_not_asked_again() {
        let (port, _) = serve(response(r#"{"players":{"max":1,"online":1}}"#));
        let statuses = Statuses::new();
        let rt = runtime();
        let address = format!("127.0.0.1:{port}");
        let first = rt.block_on(statuses.of(&address));
        assert!(matches!(first, Status::Up { .. }));
        // The server answered once and is gone; the kept status comes back.
        assert_eq!(rt.block_on(statuses.of(&address.to_uppercase())), first);
    }
}
