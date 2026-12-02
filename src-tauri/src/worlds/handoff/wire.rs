//! Wire frames for `wwf-handoff/1`, reusing the length-prefixed JSON framing
//! from [`crate::transfer::wire`].

use serde::{Deserialize, Serialize};

pub use crate::transfer::wire::{
    FrameError, MAX_ANSWER, MAX_SMALL, read_frame, sha256_text, write_frame,
};

use super::manifest::HandoffManifest;

/// First frame sent by the target on the control stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hello {
    pub protocol_version: u32,
    pub handoff_id: String,
    pub manifest_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Unauthorized,
    Mismatch,
    Busy,
    BadFrame,
}

/// First frame answered by the source on the control stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Answer {
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Refusal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<HandoffManifest>,
}

/// Target tells source how many bytes and files remain to download (for synced
/// progress bars on both ends).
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Control {
    Taking(Taking),
    Done(Done),
}

/// Request on a file stream: fetch blob by SHA-256 starting at `offset`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Get {
    pub sha256: String,
    pub offset: u64,
}

/// Source response header before raw file bytes on a file stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sending {
    pub found: bool,
    pub size: u64,
}
