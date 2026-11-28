//! The certificates Java trusts.
//!
//! Antivirus programs and school or parental filters that look into HTTPS put
//! their own root certificate into the system and sign other sites with it. The
//! launcher trusts the system, so its own requests pass; Java trusts only its
//! `cacerts`, so the game loses skins, server login, chat signing and 26.2's
//! friends (`PKIX path building failed` in its log).
//!
//! Before a game or a hosted world's server starts on a computer, the launcher
//! writes one JKS file in its data folder: Mozilla's roots, which the launcher
//! carries, and the roots of the system, each once. Java is pointed at it with
//! `-Djavax.net.ssl.trustStore`, so the game trusts what the launcher and the
//! browser trust, and an old Java 8 also gets today's roots. Nothing is added to
//! the system. The file is written only when its content changed, whole, and
//! holds public certificates only. When the system cannot be read the file holds
//! Mozilla's roots; when the file cannot be written the game starts with Java's
//! own list, as before. Phones never get it: Android ignores the user's roots,
//! and the phone's option allowlist refuses `-Djavax.net.ssl.trustStore`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::Digest as _;

use crate::storage::paths::DataRoot;

/// The file in the launcher's data folder, never in a game folder, so a pack or a
/// mod cannot put its own in its place.
pub const FILE: &str = "java-trust.jks";
/// What is read of the system at most: a store with more is cut there.
pub const MAX_SYSTEM_CERTS: usize = 1000;
/// A larger "certificate" is not one; it is left out.
pub const MAX_CERT_BYTES: usize = 16 * 1024;
/// The words of the game's log that say Java did not trust a site's chain.
pub const PKIX: &str = "PKIX path building failed";
/// Only the start of a long line is read.
const READ_CHARS: usize = 2000;

/// Java's keystore magic and the version it writes since Java 1.2.
const JKS_MAGIC: u32 = 0xFEED_FEED;
const JKS_VERSION: u32 = 2;
const TRUSTED_CERT: u32 = 2;
/// Every entry has this date, so the same certificates make the same bytes and
/// the file is not written again for nothing.
const ENTRY_MILLIS: u64 = 0;
/// Java's integrity check runs only when a password is given; the one Java's own
/// `cacerts` uses keeps a player's `-Djavax.net.ssl.trustStorePassword=changeit`
/// working.
const PASSWORD: &str = "changeit";

/// Where a certificate came from: the launcher's copy of Mozilla's list, or the
/// system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Mozilla,
    System,
}

/// The JVM options that point Java at the file, next to the proxy option and
/// before the player's own, which come later and win.
pub fn jvm_args(file: &Path) -> Option<[String; 2]> {
    let path = file.to_str()?;
    Some([
        format!("-Djavax.net.ssl.trustStore={path}"),
        "-Djavax.net.ssl.trustStoreType=JKS".to_owned(),
    ])
}

/// Whether a line of the game's output says Java did not trust a site's chain.
pub fn is_pkix(line: &str) -> bool {
    let start = match line.char_indices().nth(READ_CHARS) {
        Some((at, _)) => &line[..at],
        None => line,
    };
    start.contains(PKIX)
}

/// What [`prepare`] did, for the console and the statistics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prepared {
    /// The file is ready; `system` certificates of the system were added.
    Ready { file: PathBuf, system: usize },
    /// No file: the game starts with Java's own list.
    Failed,
}

/// Writes the file when its content changed and returns it. Blocking: the system's
/// store is read (on macOS through its trust settings), so call it off the async
/// runtime.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn prepare(root: &DataRoot) -> Prepared {
    // Errors (an unreadable Linux file, a keychain that says no) leave out what
    // they cover: Mozilla's roots stay.
    let system: Vec<Vec<u8>> = rustls_native_certs::load_native_certs()
        .certs
        .into_iter()
        .take(MAX_SYSTEM_CERTS)
        .map(|c| c.as_ref().to_vec())
        .collect();
    let mozilla = webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|c| c.as_ref());
    let (bytes, system) = keystore(mozilla, system.iter().map(Vec::as_slice));
    let file = root.path().join(FILE);
    if std::fs::read(&file).is_ok_and(|old| old == bytes) {
        return Prepared::Ready { file, system };
    }
    match crate::storage::atomic::write(&file, &bytes) {
        Ok(()) => Prepared::Ready { file, system },
        Err(_) => Prepared::Failed,
    }
}

/// A phone's Java keeps its own list (see the module's notes).
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn prepare(_root: &DataRoot) -> Prepared {
    Prepared::Failed
}

/// Whether `der` is one well-formed X.509 certificate of a sane size: what
/// rustls itself takes as a root.
pub fn acceptable(der: &[u8]) -> bool {
    if der.is_empty() || der.len() > MAX_CERT_BYTES {
        return false;
    }
    let mut store = rustls::RootCertStore::empty();
    store
        .add(rustls::pki_types::CertificateDer::from(der))
        .is_ok()
}

/// The JKS bytes for Mozilla's roots and the system's, each certificate once, in a
/// fixed order; and how many of the system's were added beyond Mozilla's. At most
/// [`MAX_SYSTEM_CERTS`] of the system's are read, and one that is not
/// [`acceptable`] is left out.
pub fn keystore<'a>(
    mozilla: impl Iterator<Item = &'a [u8]>,
    system: impl Iterator<Item = &'a [u8]>,
) -> (Vec<u8>, usize) {
    // By the certificate's SHA-256, so each is in once, in a fixed order.
    let mut certs: BTreeMap<String, (Source, &'a [u8])> = BTreeMap::new();
    let mut add = |der: &'a [u8], source: Source| -> bool {
        if !acceptable(der) {
            return false;
        }
        let digest = hex::encode(sha2::Sha256::digest(der));
        if certs.contains_key(&digest) {
            return false;
        }
        certs.insert(digest, (source, der));
        true
    };
    for der in mozilla {
        add(der, Source::Mozilla);
    }
    let mut added = 0;
    for der in system.take(MAX_SYSTEM_CERTS) {
        if add(der, Source::System) {
            added += 1;
        }
    }
    (jks(&certs), added)
}

fn source_prefix(source: Source) -> &'static str {
    match source {
        Source::Mozilla => "mozilla-",
        Source::System => "system-",
    }
}

/// Java's JKS layout of trusted certificates (`sun.security.provider.JavaKeyStore`):
/// magic, version, count, then per entry its tag, alias, date, type and DER; at the
/// end the SHA-1 of the password, the words Java salts it with and everything before.
fn jks(certs: &BTreeMap<String, (Source, &[u8])>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&JKS_MAGIC.to_be_bytes());
    out.extend_from_slice(&JKS_VERSION.to_be_bytes());
    out.extend_from_slice(&(certs.len() as u32).to_be_bytes());
    for (digest, (source, der)) in certs {
        out.extend_from_slice(&TRUSTED_CERT.to_be_bytes());
        write_utf(&mut out, &format!("{}{digest}", source_prefix(*source)));
        out.extend_from_slice(&ENTRY_MILLIS.to_be_bytes());
        write_utf(&mut out, "X.509");
        out.extend_from_slice(&(der.len() as u32).to_be_bytes());
        out.extend_from_slice(der);
    }
    let mut sha = sha1::Sha1::new();
    for unit in PASSWORD.encode_utf16() {
        sha.update(unit.to_be_bytes());
    }
    sha.update(b"Mighty Aphrodite");
    sha.update(&out);
    out.extend_from_slice(&sha.finalize());
    out
}

/// `DataOutputStream.writeUTF` for ASCII text, which every alias and type here is.
fn write_utf(out: &mut Vec<u8>, text: &str) {
    debug_assert!(text.is_ascii() && text.len() <= u16::MAX as usize);
    out.extend_from_slice(&(text.len() as u16).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
}

#[cfg(test)]
mod tests;
