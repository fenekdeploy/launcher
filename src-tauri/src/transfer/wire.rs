//! The frames of `launcher/transfer/1`: a 4-byte unsigned big-endian
//! length, then UTF-8 JSON. Unknown fields and repeated keys are refused.
//!
//! The phone opens the first stream and sends [`Hello`]; the computer answers
//! with [`Answer`], the installation's list in it once the player agreed. On
//! that stream the phone then says how much it takes ([`Taking`]) and at the
//! end that it has everything ([`Done`]). Each file comes on a stream of its
//! own: the phone sends [`Get`], the computer [`Sending`] and then exactly
//! the bytes from the offset to the end of the file.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::manifest::Manifest;
use super::pair::PairOffer;

/// A small frame: everything but the list.
pub const MAX_SMALL: usize = 4 * 1024;
/// The answer with the list of at most 20 000 files.
pub const MAX_ANSWER: usize = 8 * 1024 * 1024;
/// A phone's name, in characters, as it is shown.
pub const MAX_PHONE_NAME: usize = 64;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hello {
    pub protocol_version: u32,
    /// The secret from the link, base64url.
    pub secret: String,
    /// The phone's name, for "Give to the phone …?".
    pub phone: String,
}

impl std::fmt::Debug for Hello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hello")
    }
}

/// Why the computer said no.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The secret is not this code's.
    Secret,
    /// The player pressed "Not now" or did not answer in time.
    Declined,
    /// Another phone is taking it already.
    Busy,
    /// A frame that does not parse.
    BadFrame,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Answer {
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Refusal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<Manifest>,
    /// Where the computer listens at home, for a phone of protocol 2 that the
    /// player gave to (stage 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<PairOffer>,
}

/// What a remembered phone wants of its computer at home (stage 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum Want {
    /// The installation's list and then its files: an update, or worlds
    /// that waited for the home network.
    Files,
    /// To give a world back to the computer; the computer asks its player.
    #[serde(rename_all = "camelCase")]
    Back { world: String, bytes: u64 },
}

/// The first frame at home: the phone's token instead of a QR code's secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HomeHello {
    pub protocol_version: u32,
    /// The token the computer gave with the pair, base64url.
    pub token: String,
    pub phone: String,
    pub want: Want,
}

impl std::fmt::Debug for HomeHello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HomeHello")
    }
}

/// What the phone takes, so both screens show the same bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Taking {
    pub bytes: u64,
    pub files: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Done {
    pub done: bool,
}

/// What the phone says on the first stream after the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Control {
    Taking(Taking),
    Done(Done),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Get {
    pub sha256: String,
    pub offset: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sending {
    pub found: bool,
    /// The whole file's size; the bytes from the offset follow.
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    Io,
    Length,
    Json,
}

pub async fn write_frame<T: Serialize>(
    writer: &mut (impl AsyncWrite + Unpin),
    value: &T,
    max: usize,
) -> Result<(), FrameError> {
    let json = serde_json::to_vec(value).map_err(|_| FrameError::Json)?;
    if json.is_empty() || json.len() > max {
        return Err(FrameError::Length);
    }
    let length = u32::try_from(json.len()).map_err(|_| FrameError::Length)?;
    writer
        .write_all(&length.to_be_bytes())
        .await
        .map_err(|_| FrameError::Io)?;
    writer.write_all(&json).await.map_err(|_| FrameError::Io)?;
    writer.flush().await.map_err(|_| FrameError::Io)
}

/// Reads one frame of at most `max` bytes. Serde's derived structs refuse a
/// repeated key, and `deny_unknown_fields` any other.
pub async fn read_frame<T: for<'de> Deserialize<'de>>(
    reader: &mut (impl AsyncRead + Unpin),
    max: usize,
) -> Result<T, FrameError> {
    let mut header = [0u8; 4];
    reader
        .read_exact(&mut header)
        .await
        .map_err(|_| FrameError::Io)?;
    let length = usize::try_from(u32::from_be_bytes(header)).map_err(|_| FrameError::Length)?;
    if length == 0 || length > max {
        return Err(FrameError::Length);
    }
    let mut body = vec![0u8; length];
    reader
        .read_exact(&mut body)
        .await
        .map_err(|_| FrameError::Io)?;
    serde_json::from_slice(&body).map_err(|_| FrameError::Json)
}

/// A SHA-256 as the list writes it: 64 lowercase hex digits.
pub fn sha256_text(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A name for the screen: no control characters or direction marks (they
/// could turn the words around them), spaces trimmed, cut to `max`
/// characters. `None` when nothing is left.
pub fn clean_name(raw: &str, max: usize) -> Option<String> {
    let clean: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| {
            !matches!(
                c,
                '\u{061c}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{feff}'
            )
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return None;
    }
    Some(clean.chars().take(max).collect())
}
