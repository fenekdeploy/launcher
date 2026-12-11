//! The vault inside Flatpak (audit NV-07): the Secret portal gives this app one secret of
//! its own, and only that, instead of the whole Secret Service and every item in the
//! user's keyring. The secret never touches the disk: HKDF-SHA256 turns it into an
//! AES-256-GCM key held in memory, and each entry is sealed with a fresh random nonce
//! and its own name as associated data, so entries cannot be swapped between names.
//! The sealed entries live in one private file (0600, written whole through
//! `storage::plain`, no links) outside the launcher's data folder, which the game's
//! sub-sandbox is given. When the portal is missing or answers with less than 32 bytes,
//! or the file holds anything this code cannot read, the store refuses: no plaintext,
//! no keyring fallback.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::vault::{SERVICE, SecretStore};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::secrets::SecretString;

/// The file's name in its folder.
const FILE: &str = "secrets.json";
/// The file's format; any other is refused.
const VERSION: u32 = 1;
/// The largest file read.
const MAX_FILE: u64 = 1024 * 1024;
/// The most entries kept.
const MAX_ENTRIES: usize = 512;
/// The longest entry name and value.
const MAX_NAME: usize = 256;
const MAX_VALUE: usize = 64 * 1024;
/// The fixed HKDF label: a key for this vault only.
const KEY_INFO: &[u8] = b"to.fenek.launcher portal vault v1";
/// The most the portal's answer may hold.
const MAX_SECRET: u64 = 4096;
const NONCE: usize = 12;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sealed {
    v: u32,
    entries: BTreeMap<String, String>,
}

/// Where the key comes from: the portal, or a fixed key in tests.
enum KeySource {
    Portal,
    #[cfg(test)]
    Fixed(Zeroizing<[u8; 32]>),
}

/// The Flatpak vault.
pub struct PortalStore {
    folder: PathBuf,
    key: KeySource,
}

/// The portal's key, derived once per process, or why the portal gave none: a refusal
/// is remembered too, so the launcher drops to session-only once instead of waiting on
/// the portal again for every entry.
static KEY: Mutex<Option<PortalKey>> = Mutex::new(None);
type PortalKey = Result<Zeroizing<[u8; 32]>, &'static str>;
/// One reader or writer of the file at a time in this process.
static FILE_LOCK: Mutex<()> = Mutex::new(());

fn unavailable(why: &'static str) -> LauncherError {
    LauncherError::new(
        ErrorCode::SecretStoreUnavailable,
        "The system password store isn’t available, so you’ll only stay signed in until the end of this session.",
    )
    .with_detail("vaultError", why)
}

impl PortalStore {
    /// The store in `$XDG_DATA_HOME/vault`, which Flatpak sets to the app's own data
    /// folder. Without an absolute one every call refuses.
    pub fn in_app_data() -> Self {
        let folder = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join("vault"))
            .unwrap_or_default();
        Self {
            folder,
            key: KeySource::Portal,
        }
    }

    #[cfg(test)]
    fn with_key(folder: PathBuf, key: [u8; 32]) -> Self {
        Self {
            folder,
            key: KeySource::Fixed(Zeroizing::new(key)),
        }
    }

    fn key(&self) -> LauncherResult<Zeroizing<[u8; 32]>> {
        match &self.key {
            #[cfg(test)]
            KeySource::Fixed(key) => Ok(key.clone()),
            KeySource::Portal => {
                let mut cached = KEY.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(known) = cached.as_ref() {
                    return known.clone().map_err(unavailable);
                }
                let key = portal::retrieve_secret().and_then(|secret| derive(&secret));
                *cached = Some(key.clone());
                key.map_err(unavailable)
            }
        }
    }

    fn read(&self) -> LauncherResult<BTreeMap<String, String>> {
        if !self.folder.is_absolute() {
            return Err(unavailable("no_folder"));
        }
        let bytes = crate::storage::plain::read_bytes(&self.folder, Path::new(FILE), MAX_FILE)
            .map_err(|_| unavailable("file_unreadable"))?;
        let Some(bytes) = bytes else {
            return Ok(BTreeMap::new());
        };
        let sealed: Sealed =
            serde_json::from_slice(&bytes).map_err(|_| unavailable("file_junk"))?;
        if sealed.v != VERSION
            || sealed.entries.len() > MAX_ENTRIES
            || sealed.entries.keys().any(|k| !valid_name(k))
        {
            return Err(unavailable("file_junk"));
        }
        Ok(sealed.entries)
    }

    fn write(&self, entries: BTreeMap<String, String>) -> LauncherResult<()> {
        if entries.len() > MAX_ENTRIES {
            return Err(unavailable("too_many"));
        }
        make_private_folder(&self.folder).map_err(|_| unavailable("folder"))?;
        let bytes = serde_json::to_vec(&Sealed {
            v: VERSION,
            entries,
        })
        .map_err(|_| unavailable("encode"))?;
        // Never a file `read` refuses: the vault would stay unreadable.
        if bytes.len() as u64 > MAX_FILE {
            return Err(unavailable("too_large"));
        }
        crate::storage::plain::replace(&self.folder, FILE, &bytes, true)
            .map_err(|_| unavailable("file_unwritable"))
    }
}

impl SecretStore for PortalStore {
    fn put(&self, key: &str, secret: &SecretString) -> LauncherResult<()> {
        if !valid_name(key) || secret.expose().len() > MAX_VALUE {
            return Err(unavailable("too_long"));
        }
        let sealing = self.key()?;
        let _held = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let mut entries = self.read()?;
        entries.insert(key.to_owned(), seal(&sealing, key, secret.expose())?);
        self.write(entries)
    }

    fn get(&self, key: &str) -> LauncherResult<Option<SecretString>> {
        if !valid_name(key) {
            return Ok(None);
        }
        let _held = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let entries = self.read()?;
        let Some(sealed) = entries.get(key) else {
            return Ok(None);
        };
        let sealing = self.key()?;
        open(&sealing, key, sealed).map(Some)
    }

    fn delete(&self, key: &str) -> LauncherResult<()> {
        let _held = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let failed = |why: &'static str| {
            LauncherError::new(
                ErrorCode::SecretStoreDeleteFailed,
                "We couldn’t remove your saved sign-in from the system password store. Try signing out again.",
            )
            .with_detail("vaultError", why)
        };
        let mut entries = self.read().map_err(|_| failed("file_unreadable"))?;
        if entries.remove(key).is_none() {
            return Ok(());
        }
        self.write(entries).map_err(|_| failed("file_unwritable"))
    }

    fn persistent(&self) -> bool {
        true
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && !name.chars().any(char::is_control)
}

fn derive(secret: &[u8]) -> Result<Zeroizing<[u8; 32]>, &'static str> {
    if secret.len() < 32 {
        return Err("portal_short");
    }
    let mut key = Zeroizing::new([0u8; 32]);
    hkdf::Hkdf::<sha2::Sha256>::new(None, secret)
        .expand(KEY_INFO, key.as_mut())
        .map_err(|_| "derive")?;
    Ok(key)
}

/// The associated data: the vault's service name and the entry's name.
fn aad(name: &str) -> Vec<u8> {
    let mut aad = Vec::with_capacity(SERVICE.len() + 1 + name.len());
    aad.extend_from_slice(SERVICE.as_bytes());
    aad.push(0);
    aad.extend_from_slice(name.as_bytes());
    aad
}

fn seal(key: &[u8; 32], name: &str, value: &str) -> LauncherResult<String> {
    let mut nonce = [0u8; NONCE];
    getrandom::fill(&mut nonce).map_err(|_| unavailable("random"))?;
    let cipher = Aes256Gcm::new(key.into());
    let sealed = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: value.as_bytes(),
                aad: &aad(name),
            },
        )
        .map_err(|_| unavailable("seal"))?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&sealed);
    Ok(B64.encode(out))
}

fn open(key: &[u8; 32], name: &str, sealed: &str) -> LauncherResult<SecretString> {
    if sealed.len() > MAX_VALUE * 2 {
        return Err(unavailable("file_junk"));
    }
    let bytes = B64.decode(sealed).map_err(|_| unavailable("file_junk"))?;
    if bytes.len() < NONCE + 16 {
        return Err(unavailable("file_junk"));
    }
    let (nonce, body) = bytes.split_at(NONCE);
    let cipher = Aes256Gcm::new(key.into());
    let plain = Zeroizing::new(
        cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: body,
                    aad: &aad(name),
                },
            )
            .map_err(|_| unavailable("bad_seal"))?,
    );
    let text = std::str::from_utf8(&plain).map_err(|_| unavailable("bad_seal"))?;
    Ok(SecretString::new(text))
}

fn make_private_folder(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    match std::fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
            if meta.permissions().mode() & 0o077 != 0 {
                std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        }
        Ok(_) => Err(std::io::Error::other("not a folder")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder),
        Err(e) => Err(e),
    }
}

mod portal {
    //! `org.freedesktop.portal.Secret.RetrieveSecret`: the portal writes this app's
    //! secret into the pipe it is given and closes it.

    use std::collections::HashMap;
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::time::Duration;

    use zeroize::Zeroizing;

    /// How long the portal may take: the keyring behind it may ask the player to
    /// unlock it first.
    const WAIT: Duration = Duration::from_secs(120);

    pub(super) fn retrieve_secret() -> Result<Zeroizing<Vec<u8>>, &'static str> {
        let (reader, writer) = std::io::pipe().map_err(|_| "pipe")?;
        let connection = zbus::blocking::Connection::session().map_err(|_| "no_session_bus")?;
        let token = format!("fenek{}", uuid::Uuid::new_v4().simple());
        let mut options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        options.insert("handle_token", zbus::zvariant::Value::from(token.as_str()));
        let writer: OwnedFd = writer.into();
        connection
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Secret"),
                "RetrieveSecret",
                &(zbus::zvariant::Fd::from(&writer), options),
            )
            .map_err(|_| "portal_missing")?;
        // Only the portal's copy is left: the pipe ends when it has written.
        drop(writer);
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut secret = Zeroizing::new(Vec::new());
            let read = reader
                .take(super::MAX_SECRET + 1)
                .read_to_end(&mut secret)
                .map(|_| secret);
            let _ = send.send(read);
        });
        let secret = receive
            .recv_timeout(WAIT)
            .map_err(|_| "portal_timeout")?
            .map_err(|_| "portal_read")?;
        if secret.len() as u64 > super::MAX_SECRET {
            return Err("portal_long");
        }
        Ok(secret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &Path, key: u8) -> PortalStore {
        PortalStore::with_key(dir.join("vault"), [key; 32])
    }

    #[test]
    fn round_trip_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path(), 7);
        assert!(s.get("a").unwrap().is_none());
        s.put("a", &SecretString::new("one")).unwrap();
        s.put("b", &SecretString::new("two")).unwrap();
        s.put("a", &SecretString::new("three")).unwrap();
        assert_eq!(s.get("a").unwrap().unwrap().expose(), "three");
        assert_eq!(s.get("b").unwrap().unwrap().expose(), "two");
        s.delete("a").unwrap();
        s.delete("a").unwrap();
        assert!(s.get("a").unwrap().is_none());
        assert!(s.persistent());
    }

    #[test]
    fn the_file_holds_no_plaintext_and_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path(), 7);
        s.put("token", &SecretString::new("very-secret-refresh"))
            .unwrap();
        let path = dir.path().join("vault").join(FILE);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("very-secret-refresh"));
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
        let folder = std::fs::metadata(dir.path().join("vault")).unwrap();
        assert_eq!(folder.permissions().mode() & 0o077, 0);
    }

    #[test]
    fn a_put_that_would_outgrow_the_file_is_refused_and_the_rest_stays() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path(), 7);
        let value = SecretString::new("x".repeat(MAX_VALUE));
        let mut refused = None;
        for i in 0..32 {
            if let Err(e) = s.put(&format!("k{i}"), &value) {
                refused = Some((i, e));
                break;
            }
        }
        let (i, _) = refused.expect("a put past the file's limit is refused");
        assert!(i > 0);
        assert!(s.get("k0").unwrap().is_some());
        assert!(s.get(&format!("k{i}")).unwrap().is_none());
        s.delete("k0").unwrap();
        s.put(&format!("k{i}"), &value).unwrap();
    }

    #[test]
    fn a_wrong_key_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        store(dir.path(), 7)
            .put("a", &SecretString::new("one"))
            .unwrap();
        let error = store(dir.path(), 8).get("a").unwrap_err();
        assert_eq!(error.code, ErrorCode::SecretStoreUnavailable);
    }

    #[test]
    fn entries_cannot_be_swapped_or_tampered_with() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path(), 7);
        s.put("a", &SecretString::new("one")).unwrap();
        s.put("b", &SecretString::new("two")).unwrap();
        let path = dir.path().join("vault").join(FILE);
        let mut sealed: Sealed = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        // b's sealed value under a's name.
        let b = sealed.entries["b"].clone();
        sealed.entries.insert("a".into(), b);
        std::fs::write(&path, serde_json::to_vec(&sealed).unwrap()).unwrap();
        assert!(s.get("a").is_err());
        // One flipped bit in b.
        let mut bytes = B64.decode(&sealed.entries["b"]).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        sealed.entries.insert("b".into(), B64.encode(bytes));
        std::fs::write(&path, serde_json::to_vec(&sealed).unwrap()).unwrap();
        assert!(s.get("b").is_err());
    }

    #[test]
    fn junk_or_another_version_is_refused_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path(), 7);
        let folder = dir.path().join("vault");
        make_private_folder(&folder).unwrap();
        let path = folder.join(FILE);
        for junk in [
            &b"\x00junk"[..],
            br#"{"v":2,"entries":{}}"#,
            br#"{"v":1,"entries":{},"more":1}"#,
            br#"{"v":1,"entries":{"":"x"}}"#,
        ] {
            std::fs::write(&path, junk).unwrap();
            assert!(s.get("a").is_err(), "{junk:?}");
            assert!(s.put("a", &SecretString::new("x")).is_err(), "{junk:?}");
            assert!(s.delete("a").is_err(), "{junk:?}");
            assert_eq!(std::fs::read(&path).unwrap(), junk);
        }
    }

    #[test]
    fn a_link_in_place_of_the_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path(), 7);
        let folder = dir.path().join("vault");
        make_private_folder(&folder).unwrap();
        let elsewhere = dir.path().join("elsewhere.json");
        std::fs::write(&elsewhere, br#"{"v":1,"entries":{}}"#).unwrap();
        std::os::unix::fs::symlink(&elsewhere, folder.join(FILE)).unwrap();
        assert!(s.get("a").is_err());
    }

    #[test]
    fn a_short_portal_secret_is_refused() {
        assert!(derive(&[1; 31]).is_err());
        assert!(derive(&[1; 32]).is_ok());
        assert_ne!(*derive(&[1; 32]).unwrap(), *derive(&[2; 32]).unwrap());
    }

    #[test]
    fn bad_names_and_long_values_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path(), 7);
        assert!(s.put("", &SecretString::new("x")).is_err());
        assert!(s.put("a\nb", &SecretString::new("x")).is_err());
        assert!(
            s.put(&"n".repeat(MAX_NAME + 1), &SecretString::new("x"))
                .is_err()
        );
        assert!(
            s.put("a", &SecretString::new("x".repeat(MAX_VALUE + 1)))
                .is_err()
        );
    }
}
