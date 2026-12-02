//! Stopped-world host handoff (P16 v1): transfers world save, server configs,
//! and mod pack generation from the current room owner to another active member
//! over `iroh` (`wwf-handoff/1`), verified by SHA-256 and committed atomically
//! on `worlds.lapi.sh`.

pub mod give;
pub mod manifest;
pub mod take;
#[cfg(test)]
mod tests;
pub mod wire;

use serde::Serialize;

/// iroh ALPN for stopped-world host handoff.
pub const ALPN: &[u8] = b"wwf-handoff/1";
/// Wire protocol version.
pub const PROTOCOL_VERSION: u32 = 1;

/// Which side of a host handoff this computer is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffRole {
    Source,
    Target,
}

/// Current lifecycle phase of a local host handoff operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffPhase {
    Preparing,
    Waiting,
    Sending,
    Receiving,
    Committing,
    Done,
    Failed,
}

/// Local progress state of an active or recently finished handoff, exposed to
/// the UI via `WorldsView.handoff` and `worlds_handoff_state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffStatus {
    pub room: String,
    pub handoff_id: Option<String>,
    pub role: HandoffRole,
    pub phase: HandoffPhase,
    pub bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub total_files: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
