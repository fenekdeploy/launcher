//! Moving an installation from the computer to the phone by a QR code.
//!
//! The computer opens an iroh endpoint with a fresh key and the protocol
//! [`ALPN`], and shows [`link::Link`] as a QR code: the endpoint's key, its
//! addresses in the home network and a one-time secret. The phone's camera
//! opens the link in our launcher, which connects straight to that key (iroh
//! checks it, so nobody else in the network can stand in for the computer),
//! sends the secret and its name, and the player on the computer confirms.
//!
//! - The computer then sends the installation's list ([`manifest::Manifest`]):
//!   game version, loader, name, icon, content lock and every file with its
//!   path, size and SHA-256. It never reads a path from the phone: the phone
//!   asks for files by their sum only, and only listed files are served.
//! - The phone checks the list as it would a stranger's zip (the import's path
//!   rules, bounds in files, depth, names and bytes), asks for what it lacks
//!   by sum, keeps every file in its store by that sum and takes it only with
//!   the right sum. A file that stopped half way resumes from where it
//!   stopped, at the next scan as well.
//! - What the player chose is put together in `instances/.taking-<id>` and
//! becomes an installation in one rename, as a duplicate does.
//! - Game files, libraries, Java and the loader do not come: the phone
//!   installs its own. Neither do `options.txt` (render distance and keys of
//!   a computer do not suit a phone), logs, crash reports, screenshots,
//!   accounts or the launcher's skins mod.
//! - After the transfer the phone and the computer remember each other
//!   ([`pair`]): the phone takes changes and worlds at home and gives a world
//!   back over [`HOME_ALPN`] ([`home`]) without a new code.
//! - Nothing here logs an address, a key, the secret, a device's or a file's
//!   name: callers say fixed words and numbers.

pub mod app;
pub mod give;
pub mod home;
pub mod home_app;
pub mod link;
pub mod manifest;
pub mod pair;
pub mod take;
pub mod wire;

#[cfg(test)]
mod home_tests;
#[cfg(test)]
mod tests;

/// The protocol both ends speak over iroh.
pub const ALPN: &[u8] = b"launcher/transfer/1";
/// The protocol a remembered phone speaks with its computer at home (stage 7).
pub const HOME_ALPN: &[u8] = b"launcher/transfer-home/1";
/// The version in [`wire::Hello`]: 2 takes a pair with the list (stage 7).
pub const PROTOCOL_VERSION: u32 = 2;
/// The oldest version a computer still answers, without a pair.
pub const OLDEST_VERSION: u32 = 1;
