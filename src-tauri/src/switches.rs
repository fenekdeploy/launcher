//! Switches on our server that turn a launcher feature off for everyone,
//! without a new release.
//!
//! `https://upd.lapi.sh/v1/switches.json`, as the update server writes it
//! (the "Launcher switch" workflow), names the features that are off:
//!
//! ```json
//! { "off": ["minecraftFriends"] }
//! ```
//!
//! A switch can only turn a feature off, so the file is not signed: whoever
//! could change it could only stop a feature. Names the launcher does not know
//! are ignored. The last answer is kept, so a feature that is off stays off
//! after a restart without the internet; a missing file (404) means nothing
//! is off. The launcher asks with the routes list and, while a feature that
//! has a switch is in use, at most every [`EVERY`].

use std::io::Read as _;
use std::sync::RwLock;

use serde_json::Value;

use crate::download::resolve_managed_path;
use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;

pub const PATH: &str = "/v1/switches.json";
const KEPT: &str = "shared/switches.json";
pub const MAX_BYTES: u64 = 4096;
/// The longest a feature in use goes without asking again, in seconds.
pub const EVERY: i64 = 15 * 60;
/// Names one file holds at most.
const MAX_NAMES: usize = 64;

/// A feature that has a switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// Minecraft's own friends in the Friends panel.
    MinecraftFriends,
}

impl Switch {
    pub const ALL: [Self; 1] = [Self::MinecraftFriends];

    pub fn name(self) -> &'static str {
        match self {
            Self::MinecraftFriends => "minecraftFriends",
        }
    }

    fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

struct Held {
    off: u32,
    /// When the server was last asked, in seconds; 0 before.
    asked: i64,
}

static HELD: RwLock<Held> = RwLock::new(Held { off: 0, asked: 0 });

/// The switches that are off in a served file; `None` when it is not one.
pub fn parse(bytes: &[u8]) -> Option<u32> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let names = root.get("off")?.as_array()?;
    if names.len() > MAX_NAMES {
        return None;
    }
    let mut off = 0;
    for name in names {
        let name = name.as_str()?;
        if let Some(switch) = Switch::ALL.into_iter().find(|s| s.name() == name) {
            off |= switch.bit();
        }
    }
    Some(off)
}

/// Whether `switch` turned its feature off.
pub fn is_off(switch: Switch) -> bool {
    HELD.read().is_ok_and(|h| h.off & switch.bit() != 0)
}

/// Whether the server was asked less than [`EVERY`] ago.
pub fn fresh(now: i64) -> bool {
    HELD.read()
        .is_ok_and(|h| h.asked != 0 && now - h.asked < EVERY)
}

fn hold(off: u32, asked: Option<i64>) {
    if let Ok(mut held) = HELD.write() {
        held.off = off;
        if let Some(asked) = asked {
            held.asked = asked;
        }
    }
}

/// Reads the answer kept from before.
pub fn load_kept(root: &DataRoot) {
    let Ok(path) = resolve_managed_path(root, KEPT) else {
        return;
    };
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .is_ok();
    if read && let Some(off) = parse(&bytes) {
        hold(off, None);
    }
}

fn keep(root: &DataRoot, bytes: &[u8]) {
    if let Ok(path) = resolve_managed_path(root, KEPT) {
        let _ = path
            .parent()
            .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && crate::storage::atomic::write(&path, bytes).is_ok();
    }
}

static SWITCHES_ETAG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Asks the update server, on the way in use, which switches are off, and
/// keeps the answer. Nothing changes when it could not be asked or the answer
/// is not a switches file.
pub async fn refresh(root: Option<&DataRoot>, client: &PublicClient, now: i64) {
    let Ok(url) = SourcePolicy::Routes.check(&format!(
        "{}{PATH}",
        crate::routes::base(crate::routes::Service::Upd)
    )) else {
        return;
    };
    let cached_etag = SWITCHES_ETAG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Ok((status, headers, body)) = client
        .fetch_document(
            &url,
            |mut req| {
                req = req.timeout(std::time::Duration::from_secs(20));
                if let Some(etag) = cached_etag.as_deref() {
                    req = req.header(reqwest::header::IF_NONE_MATCH, etag);
                }
                req
            },
            usize::try_from(MAX_BYTES).unwrap_or(usize::MAX),
        )
        .await
    else {
        return;
    };
    if status == reqwest::StatusCode::NOT_MODIFIED {
        if let Ok(mut held) = HELD.write() {
            held.asked = now;
        }
        return;
    }
    let bytes: Vec<u8> = match status {
        reqwest::StatusCode::NOT_FOUND => br#"{"off":[]}"#.to_vec(),
        reqwest::StatusCode::OK => body,
        _ => return,
    };
    let Some(off) = parse(&bytes) else {
        return;
    };
    if status == reqwest::StatusCode::OK
        && let Some(etag) = PublicClient::etag_header(&headers)
    {
        *SWITCHES_ETAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(etag);
    }
    hold(off, Some(now));
    if let Some(root) = root {
        keep(root, &bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_turns_off_only_known_features() {
        assert_eq!(parse(br#"{"off":[]}"#), Some(0));
        assert_eq!(
            parse(br#"{"off":["minecraftFriends"]}"#),
            Some(Switch::MinecraftFriends.bit())
        );
        // An unknown name is ignored, the known one still counts.
        assert_eq!(
            parse(br#"{"off":["somethingNew","minecraftFriends"]}"#),
            Some(Switch::MinecraftFriends.bit())
        );
        assert_eq!(parse(br#"{"off":["MINECRAFTFRIENDS"]}"#), Some(0));
    }

    #[test]
    fn junk_is_not_a_switches_file() {
        for junk in [
            &b""[..],
            b"[]",
            b"null",
            b"{}",
            br#"{"off":"minecraftFriends"}"#,
            br#"{"off":[1]}"#,
            br#"{"off":["minecraftFriends""#,
        ] {
            assert_eq!(parse(junk), None, "{}", String::from_utf8_lossy(junk));
        }
        let long = format!(r#"{{"off":["{}"]}}"#, "a".repeat(MAX_BYTES as usize));
        assert_eq!(parse(long.as_bytes()), None);
        let many = format!(r#"{{"off":[{}]}}"#, vec!["\"x\""; MAX_NAMES + 1].join(","));
        assert_eq!(parse(many.as_bytes()), None);
    }
}
