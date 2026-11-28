//! The launcher's NSIS package, put inside the installer at build time (`build.rs`).

/// The package's bytes; empty in a build without `SETUP_PAYLOAD`.
#[cfg(payload)]
pub static PACKAGE: &[u8] = include_bytes!(env!("SETUP_PAYLOAD_FILE"));

/// The package's bytes; empty in a build without `SETUP_PAYLOAD`.
#[cfg(not(payload))]
pub static PACKAGE: &[u8] = &[];
