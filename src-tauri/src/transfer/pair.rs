//! Phones and computers that remember each other (stage 7).
//!
//! After a transfer by QR code the phone keeps, in the installation's folder,
//! where its computer listens at home and a token of 256 bits; the computer
//! keeps the token's SHA-256 with the phone's name and the installation. With
//! them the phone takes changes, a world that waited for the home network and
//! gives a world back without a new code.
//!
//! - The computer listens at home only while the launcher is open, on the
//!   home network only (no relay), and answers a token it keeps, nothing else.
//! - "Forget" on the computer drops the token; deleting the installation on
//!   the phone drops its side with the folder.
//! - Files are read with size limits and checked like anything from outside.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::link::home_network;
use super::manifest::FileEntry;
use super::wire::{MAX_PHONE_NAME, clean_name, sha256_text};
use crate::storage::document::{self, Loaded};
use crate::storage::paths::InstanceId;

/// The phone's side, in the installation's folder.
pub const PHONE_FILE: &str = "from-computer.json";
/// The computer's side, in the launcher's data.
pub const COMPUTER_FILE: &str = "transfer-phones.json";
/// Bytes of the token.
pub const TOKEN_BYTES: usize = 32;
/// Phones a computer remembers at most; the oldest goes first.
pub const MAX_PHONES: usize = 50;
/// Worlds waiting for the home network at most.
pub const MAX_WAITING: usize = 100;
/// Addresses the phone keeps at most.
pub const MAX_ADDRS: usize = 8;
/// The phone's file holds the last list of files outside the worlds.
const MAX_PHONE_FILE: u64 = 16 * 1024 * 1024;
const MAX_COMPUTER_FILE: u64 = 1024 * 1024;
const SCHEMA: u64 = 1;

/// What the computer gives the phone with the list, once the player said
/// "Give" (protocol 2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PairOffer {
    /// The computer's key at home, as iroh writes it.
    pub key: String,
    /// Its home-network addresses at home, `ip:port`.
    pub addrs: Vec<String>,
    /// The token, base64url.
    pub token: String,
    /// The installation on the computer, so later requests name nothing else.
    pub source: InstanceId,
}

impl std::fmt::Debug for PairOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairOffer")
    }
}

/// The phone's side of a pair: one installation that came from a computer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FromComputer {
    pub schema_version: u64,
    /// The computer's name, for the screen.
    pub computer: String,
    pub key: String,
    pub addrs: Vec<SocketAddr>,
    pub token: String,
    pub source: InstanceId,
    /// The files outside the worlds as the computer last gave them: what an
    /// update compares with.
    pub last: Vec<FileEntry>,
    /// Worlds that wait for the home network.
    #[serde(default)]
    pub waiting: Vec<Waiting>,
}

/// A world that waits for the home network: too big for the relay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub folder: String,
    pub bytes: u64,
}

impl std::fmt::Debug for FromComputer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FromComputer")
            .field("files", &self.last.len())
            .field("waiting", &self.waiting.len())
            .finish_non_exhaustive()
    }
}

/// A world folder name as the phone keeps it: one name, no separators.
pub fn world_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.chars().any(char::is_control)
}

impl FromComputer {
    /// The pair the computer offered, once the installation is made.
    pub fn new(
        offer: &PairOffer,
        computer: Option<&str>,
        last: Vec<FileEntry>,
        waiting: Vec<Waiting>,
    ) -> Option<Self> {
        let pair = Self {
            schema_version: SCHEMA,
            computer: computer
                .and_then(|c| clean_name(c, MAX_PHONE_NAME))
                .unwrap_or_else(|| "Computer".to_owned()),
            key: offer.key.clone(),
            addrs: offer
                .addrs
                .iter()
                .filter_map(|a| a.parse::<SocketAddr>().ok())
                .filter(|a| home_network(a.ip()) && a.port() != 0)
                .take(MAX_ADDRS)
                .collect(),
            token: offer.token.clone(),
            source: offer.source,
            last,
            waiting,
        };
        pair.valid().then_some(pair)
    }

    fn valid(&self) -> bool {
        self.key.parse::<iroh::PublicKey>().is_ok()
            && token_of(&self.token).is_some()
            && !self.addrs.is_empty()
            && self.addrs.len() <= MAX_ADDRS
            && self
                .addrs
                .iter()
                .all(|a| home_network(a.ip()) && a.port() != 0)
            && self.waiting.len() <= MAX_WAITING
            && self.waiting.iter().all(|w| world_name(&w.folder))
            && self.last.len() <= super::manifest::MAX_FILES
            && self
                .last
                .iter()
                .all(|f| super::manifest::offered(&f.path) && sha256_text(&f.sha256))
            && clean_name(&self.computer, MAX_PHONE_NAME).as_deref() == Some(self.computer.as_str())
    }

    /// The pair of an installation's folder, if it came from a computer.
    pub fn load(instance_dir: &Path) -> Option<Self> {
        let path = instance_dir.join(PHONE_FILE);
        match document::load_limited::<Self>(&path, None, MAX_PHONE_FILE) {
            Ok(Loaded::Valid(pair)) if pair.valid() => Some(pair),
            _ => None,
        }
    }

    pub fn save(&self, instance_dir: &Path) -> std::io::Result<()> {
        document::save(&instance_dir.join(PHONE_FILE), self, None)
    }

    /// Where the computer listens at home.
    pub fn endpoint_addr(&self) -> Option<iroh::EndpointAddr> {
        let key: iroh::PublicKey = self.key.parse().ok()?;
        Some(
            self.addrs
                .iter()
                .fold(iroh::EndpointAddr::new(key), |a, ip| a.with_ip_addr(*ip)),
        )
    }
}

/// A fresh token and the text the phone keeps.
pub fn fresh_token() -> String {
    let mut token = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut token).expect("the system's random numbers");
    URL_SAFE_NO_PAD.encode(token)
}

/// The token's bytes, if the text is one.
pub fn token_of(text: &str) -> Option<[u8; TOKEN_BYTES]> {
    if text.len() != 43 {
        return None;
    }
    URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

/// What the computer keeps of a token.
pub fn token_hash(token: &[u8; TOKEN_BYTES]) -> String {
    hex::encode(Sha256::digest(token))
}

/// A phone the computer remembers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Phone {
    /// For "Forget": random, not the token.
    pub id: String,
    pub instance: InstanceId,
    pub phone: String,
    pub token_sha256: String,
    /// RFC 3339.
    pub made: String,
}

/// The computer's side: its key and port at home and the phones it knows.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Phones {
    pub schema_version: u64,
    /// The secret key at home, hex.
    pub key: String,
    pub port: u16,
    pub phones: Vec<Phone>,
}

impl std::fmt::Debug for Phones {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Phones")
            .field("phones", &self.phones.len())
            .finish_non_exhaustive()
    }
}

fn secret_of(hex_key: &str) -> Option<iroh::SecretKey> {
    let bytes: [u8; 32] = hex::decode(hex_key).ok()?.try_into().ok()?;
    Some(iroh::SecretKey::from_bytes(&bytes))
}

impl Phones {
    fn fresh() -> Self {
        Self {
            schema_version: SCHEMA,
            key: hex::encode(iroh::SecretKey::generate().to_bytes()),
            port: 0,
            phones: Vec::new(),
        }
    }

    fn valid(&self) -> bool {
        secret_of(&self.key).is_some()
            && self.phones.len() <= MAX_PHONES
            && self.phones.iter().all(|p| {
                sha256_text(&p.token_sha256)
                    && uuid::Uuid::parse_str(&p.id).is_ok()
                    && clean_name(&p.phone, MAX_PHONE_NAME).as_deref() == Some(p.phone.as_str())
            })
    }

    pub fn path(data_root: &Path) -> PathBuf {
        data_root.join(COMPUTER_FILE)
    }

    /// The computer's side, or a fresh one with a new key.
    pub fn load(data_root: &Path) -> Self {
        match document::load_limited::<Self>(&Self::path(data_root), None, MAX_COMPUTER_FILE) {
            Ok(Loaded::Valid(phones)) if phones.valid() => phones,
            _ => Self::fresh(),
        }
    }

    /// Written for this user only: the file holds the computer's home key.
    pub fn save(&self, data_root: &Path) -> std::io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        bytes.push(b'\n');
        std::fs::create_dir_all(data_root)?;
        crate::storage::atomic::write_private(&Self::path(data_root), &bytes)
    }

    pub fn secret_key(&self) -> iroh::SecretKey {
        secret_of(&self.key).unwrap_or_else(iroh::SecretKey::generate)
    }

    /// Remembers a phone that took `instance` with `token`; the oldest goes
    /// when there are too many.
    pub fn remember(&mut self, instance: InstanceId, phone: &str, token: &[u8; TOKEN_BYTES]) {
        let hash = token_hash(token);
        self.phones.retain(|p| p.token_sha256 != hash);
        self.phones.push(Phone {
            id: uuid::Uuid::new_v4().to_string(),
            instance,
            phone: clean_name(phone, MAX_PHONE_NAME).unwrap_or_else(|| "Phone".to_owned()),
            token_sha256: hash,
            made: chrono::Utc::now().to_rfc3339(),
        });
        while self.phones.len() > MAX_PHONES {
            self.phones.remove(0);
        }
    }

    /// The phone of a token: every kept hash is compared, in a time that
    /// does not depend on where they differ.
    pub fn find(&self, token: &[u8; TOKEN_BYTES]) -> Option<&Phone> {
        let hash = token_hash(token);
        let mut found = None;
        for phone in &self.phones {
            let same = phone
                .token_sha256
                .bytes()
                .zip(hash.bytes())
                .fold(0u8, |d, (a, b)| d | (a ^ b))
                == 0;
            if same && found.is_none() {
                found = Some(phone);
            }
        }
        found
    }

    pub fn forget(&mut self, id: &str) -> bool {
        let before = self.phones.len();
        self.phones.retain(|p| p.id != id);
        self.phones.len() != before
    }

    /// The phones of an installation, oldest first.
    pub fn of(&self, instance: InstanceId) -> Vec<&Phone> {
        self.phones
            .iter()
            .filter(|p| p.instance == instance)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer() -> PairOffer {
        PairOffer {
            key: iroh::SecretKey::generate().public().to_string(),
            addrs: vec!["192.168.1.5:40000".into(), "8.8.8.8:1".into()],
            token: fresh_token(),
            source: InstanceId::generate(),
        }
    }

    #[test]
    fn a_pair_keeps_home_addresses_only_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let pair = FromComputer::new(
            &offer(),
            Some("DESKTOP\u{202e}AI"),
            vec![],
            vec![Waiting {
                folder: "Island".into(),
                bytes: 1,
            }],
        )
        .unwrap();
        assert_eq!(pair.addrs.len(), 1);
        assert_eq!(pair.computer, "DESKTOPAI");
        pair.save(dir.path()).unwrap();
        assert_eq!(FromComputer::load(dir.path()), Some(pair));
    }

    #[test]
    fn junk_pairs_are_refused() {
        let mut bad = offer();
        bad.addrs = vec!["8.8.8.8:1".into()];
        assert!(FromComputer::new(&bad, None, vec![], vec![]).is_none());
        let mut bad = offer();
        bad.token = "short".into();
        assert!(FromComputer::new(&bad, None, vec![], vec![]).is_none());
        let mut bad = offer();
        bad.key = "not a key".into();
        assert!(FromComputer::new(&bad, None, vec![], vec![]).is_none());
        let bad_world = Waiting {
            folder: "../x".into(),
            bytes: 1,
        };
        assert!(FromComputer::new(&offer(), None, vec![], vec![bad_world]).is_none());
        let entry = FileEntry {
            path: "../evil".into(),
            size: 1,
            sha256: "0".repeat(64),
        };
        assert!(FromComputer::new(&offer(), None, vec![entry], vec![]).is_none());
        // A file edited by hand into junk is not a pair.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(PHONE_FILE), b"{\"schemaVersion\":1}").unwrap();
        assert!(FromComputer::load(dir.path()).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn the_home_key_is_written_for_this_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        // A file another user could read before is closed when it is written again.
        std::fs::write(Phones::path(dir.path()), b"{}").unwrap();
        std::fs::set_permissions(
            Phones::path(dir.path()),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        let phones = Phones::load(dir.path());
        phones.save(dir.path()).unwrap();
        let mode = std::fs::metadata(Phones::path(dir.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "mode {mode:o}");
        assert_eq!(
            Phones::load(dir.path()).secret_key().to_bytes(),
            phones.secret_key().to_bytes()
        );
    }

    #[test]
    fn the_computer_finds_a_phone_by_its_token_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut phones = Phones::load(dir.path());
        let instance = InstanceId::generate();
        let token = token_of(&fresh_token()).unwrap();
        phones.remember(instance, "Poco X8 Pro", &token);
        phones.save(dir.path()).unwrap();
        let phones = Phones::load(dir.path());
        assert_eq!(phones.find(&token).map(|p| p.instance), Some(instance));
        assert!(phones.find(&token_of(&fresh_token()).unwrap()).is_none());
        let mut phones = phones;
        let id = phones.of(instance)[0].id.clone();
        assert!(phones.forget(&id));
        assert!(phones.find(&token).is_none());
    }

    #[test]
    fn a_computer_remembers_fifty_phones_at_most() {
        let mut phones = Phones::fresh();
        let instance = InstanceId::generate();
        let first = token_of(&fresh_token()).unwrap();
        phones.remember(instance, "First", &first);
        for _ in 0..MAX_PHONES {
            phones.remember(instance, "Phone", &token_of(&fresh_token()).unwrap());
        }
        assert_eq!(phones.phones.len(), MAX_PHONES);
        assert!(phones.find(&first).is_none());
    }
}
