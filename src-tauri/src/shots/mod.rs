//! Screenshots to friends ("Screenshot to a friend", variant A). friends.lapi.sh
//! keeps only a shot's size, SHA-256, sides and the tunnel key its sender's
//! launcher serves it with; the picture goes straight from launcher to
//! launcher over iroh, or through relay.lapi.sh, end to end encrypted, and
//! never reaches a server.
//!
//! The sender's launcher rebuilds the screenshot (at most 2560 pixels a side,
//! nothing but the pixels) and keeps it for seven days in its outbox, or
//! until everyone it went to has it. A friend's launcher checks what arrives
//! against the message (PNG only, its size, sides and hash) and shows the
//! player a copy it made again itself, never the bytes it was sent. Nothing
//! received is saved anywhere but this launcher's cache unless the player
//! presses "Save".

pub mod outbox;
pub mod service;
pub mod wire;

#[cfg(test)]
mod tests;

use std::io::BufReader;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::gallery::{Rebuilt, rebuild_png};

/// Largest picture, as friends.lapi.sh takes it.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// Longest side, in pixels.
pub const MAX_SIDE: u32 = 2560;
/// How long the sender's launcher keeps a shot, as friends.lapi.sh lets it
/// be fetched.
pub const KEEP_SECONDS: i64 = 7 * 86_400;
/// Most memory a received picture may take decoded: its sides are checked
/// before, so 2560 × 2560 at 16 bits and four channels.
const MAX_DECODED: usize = (MAX_SIDE as usize) * (MAX_SIDE as usize) * 8;
/// Most memory a screenshot to send may take decoded (an 8K RGBA image is
/// 132 MiB).
const MAX_SOURCE_DECODED: usize = 256 * 1024 * 1024;

/// What a shot's message says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub size: u64,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    /// The tunnel key the sender's launcher serves it with.
    pub endpoint: String,
}

impl Shot {
    pub fn valid(&self) -> bool {
        (1..=MAX_BYTES).contains(&self.size)
            && hash_of(&self.sha256).is_some()
            && (1..=MAX_SIDE).contains(&self.width)
            && (1..=MAX_SIDE).contains(&self.height)
            && crate::voice::key_shape(&self.endpoint)
    }
}

/// A SHA-256 written as 64 lowercase hex digits, as bytes.
pub fn hash_of(text: &str) -> Option<[u8; 32]> {
    if !crate::voice::key_shape(text) {
        return None;
    }
    hex::decode(text).ok()?.try_into().ok()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The sides a picture of `width` × `height` is sent at: scaled down to fit
/// [`MAX_SIDE`] both ways, never up.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let longest = width.max(height);
    if longest <= MAX_SIDE {
        return (width, height);
    }
    let scale = |side: u32| {
        ((u64::from(side) * u64::from(MAX_SIDE)) / u64::from(longest)).clamp(1, u64::from(MAX_SIDE))
            as u32
    };
    (scale(width), scale(height))
}

/// Largest picture a report on a shot carries, as friends.lapi.sh takes it.
pub const REPORT_BYTES: usize = 8 * 1024 * 1024;

/// The copy a report on a shot carries: the picture as it is when it fits
/// [`REPORT_BYTES`] (then it is byte for byte what its sender sent), else
/// scaled down until it does.
pub fn report_copy(png: Vec<u8>) -> Option<Vec<u8>> {
    if png.len() <= REPORT_BYTES {
        return Some(png);
    }
    for side in [1920u32, 1280, 960] {
        let mut too_small = false;
        let rebuilt = rebuild_png(std::io::Cursor::new(&png), MAX_DECODED, |w, h| {
            let longest = w.max(h);
            if longest <= side {
                too_small = true;
                return None;
            }
            let scale =
                |n: u32| ((u64::from(n) * u64::from(side)) / u64::from(longest)).max(1) as u32;
            Some((scale(w), scale(h)))
        });
        // A picture that already fits a side goes on to the next, smaller one.
        let rebuilt = match rebuilt {
            Ok(rebuilt) => rebuilt,
            Err(_) if too_small => continue,
            Err(_) => return None,
        };
        if rebuilt.png.len() <= REPORT_BYTES {
            return Some(rebuilt.png);
        }
    }
    None
}

/// Why a shot could not be sent or taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ShotProblem {
    SignedOut,
    /// The account's email is not confirmed yet: the screen shows the confirm block.
    EmailNotConfirmed,
    Network,
    /// They are no longer friends, or one blocked the other.
    NotFriends,
    Muted,
    TooMany,
    /// The screenshot is not a PNG the launcher reads, or larger than it sends.
    Unreadable,
    /// The picture that came is not the one the message names.
    Mismatch,
    /// Seven days went by: its sender no longer keeps it.
    Expired,
    Invalid,
    Server,
}

impl From<crate::friends::FriendsProblem> for ShotProblem {
    fn from(problem: crate::friends::FriendsProblem) -> Self {
        use crate::friends::FriendsProblem as F;
        match problem {
            F::SignedOut => Self::SignedOut,
            F::EmailNotConfirmed => Self::EmailNotConfirmed,
            F::Network => Self::Network,
            F::NotFriends | F::YouBlocked => Self::NotFriends,
            F::Muted | F::Banned => Self::Muted,
            F::TooMany | F::Limit => Self::TooMany,
            F::Invalid | F::NoSuchNick | F::Yourself => Self::Invalid,
            _ => Self::Server,
        }
    }
}

/// A screenshot from the gallery made ready to send: rebuilt as a PNG of
/// nothing but its pixels, at most [`MAX_SIDE`] a side.
pub fn prepare(file: std::fs::File) -> Result<Rebuilt, ShotProblem> {
    let rebuilt = rebuild_png(BufReader::new(file), MAX_SOURCE_DECODED, |w, h| {
        Some(fit(w, h))
    })
    .map_err(|_| ShotProblem::Unreadable)?;
    if rebuilt.png.len() as u64 > MAX_BYTES {
        return Err(ShotProblem::Unreadable);
    }
    Ok(rebuilt)
}

/// A picture a friend's launcher sent, checked against its message: exactly
/// its size and hash, a PNG of exactly its sides. What the player sees is
/// the copy made here.
pub fn accept(bytes: &[u8], shot: &Shot) -> Result<Rebuilt, ShotProblem> {
    if !shot.valid() || bytes.len() as u64 != shot.size {
        return Err(ShotProblem::Mismatch);
    }
    if sha256_hex(bytes) != shot.sha256 {
        return Err(ShotProblem::Mismatch);
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(ShotProblem::Unreadable);
    }
    let (width, height) = (shot.width, shot.height);
    rebuild_png(std::io::Cursor::new(bytes), MAX_DECODED, |w, h| {
        (w == width && h == height && w <= MAX_SIDE && h <= MAX_SIDE).then_some((w, h))
    })
    .map_err(|_| ShotProblem::Unreadable)
}
