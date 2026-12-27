//! Credential storage.
//!
//! Refresh credentials live only in the operating-system vault: Windows Credential
//! Manager, macOS Keychain or the Linux Secret Service. Inside Flatpak the vault is the
//! Secret portal's own secret for this app (`portal_vault`): it seals the entries in a
//! private file, and its key never touches the disk. When no usable vault exists the
//! launcher offers an explicit session-only mode that keeps the secret in memory.
//! There is no plaintext fallback, and no encrypted file whose key is on the disk.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use crate::error::LauncherResult;
#[cfg(any(test, not(any(target_os = "android", target_os = "ios"))))]
use crate::error::{ErrorCode, LauncherError};
use crate::secrets::SecretString;

/// Vault service name; one entry per account under this service.
#[cfg(not(feature = "fulltest"))]
pub const SERVICE: &str = "to.fenek.launcher";
/// The full test's build (lifecycle/fulltest.rs) runs on a person's desktop beside their
/// own launcher, whose vault holds fixed keys too (the launcher account's sign-in, the
/// worlds device key, parental controls): it keeps its secrets under a name of its own,
/// so it never reads, replaces or deletes theirs.
#[cfg(feature = "fulltest")]
pub const SERVICE: &str = "to.fenek.launcher.fulltest";

/// This device's persistent store: the system vault on a computer, the Android Keystore
/// (through the app's Kotlin side) on a phone, where the vault crate has none.
pub fn system_store() -> std::sync::Arc<dyn SecretStore> {
    #[cfg(target_os = "android")]
    let store: std::sync::Arc<dyn SecretStore> = std::sync::Arc::new(super::phone::PhoneStore);
    #[cfg(target_os = "linux")]
    if crate::app_menu::is_flatpak() {
        return std::sync::Arc::new(super::portal_vault::PortalStore::in_app_data());
    }
    #[cfg(not(target_os = "android"))]
    let store: std::sync::Arc<dyn SecretStore> = std::sync::Arc::new(KeyringStore);
    store
}

/// The owned secret store abstraction (doc 02 own interfaces).
pub trait SecretStore: Send + Sync {
    /// Stores or replaces the secret for `key`.
    fn put(&self, key: &str, secret: &SecretString) -> LauncherResult<()>;
    /// Returns the secret for `key`, `Ok(None)` when absent.
    fn get(&self, key: &str) -> LauncherResult<Option<SecretString>>;
    /// Deletes the secret; deleting an absent entry succeeds.
    fn delete(&self, key: &str) -> LauncherResult<()>;
    /// True for the OS vault; false for the session-only memory store.
    fn persistent(&self) -> bool;
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn unavailable(error: &keyring::Error) -> LauncherError {
    LauncherError::new(
        ErrorCode::SecretStoreUnavailable,
        "The system password store isn’t available, so you’ll only stay signed in until the end of this session.",
    )
    .with_detail("vaultError", vault_error_kind(error))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn vault_error_kind(error: &keyring::Error) -> &'static str {
    match error {
        keyring::Error::PlatformFailure(_) => "platform_failure",
        keyring::Error::NoStorageAccess(_) => "no_storage_access",
        keyring::Error::NoEntry => "no_entry",
        keyring::Error::BadEncoding(_) => "bad_encoding",
        keyring::Error::TooLong(_, _) => "too_long",
        keyring::Error::Invalid(_, _) => "invalid",
        keyring::Error::Ambiguous(_) => "ambiguous",
        _ => "other",
    }
}

/// The operating-system credential vault.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub struct KeyringStore;

/// How long a Linux Secret Service call may take. A locked keyring asks the person to
/// unlock it, and the library waits for that answer up to a year: on a desktop that
/// signs in by itself and shows no unlock window, the launcher would never start (it
/// reads the parental lock before its window). Past this time the call counts as a vault
/// that is not there; the waiting call ends on its own thread.
#[cfg(target_os = "linux")]
const SECRET_SERVICE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Runs a vault call, on Linux on its own thread for at most [`SECRET_SERVICE_WAIT`].
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn bounded<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, keyring::Error> + Send + 'static,
) -> Result<T, keyring::Error> {
    #[cfg(target_os = "linux")]
    {
        let (send, answer) = std::sync::mpsc::sync_channel(1);
        let started = std::thread::Builder::new()
            .name("vault".into())
            .spawn(move || {
                let _ = send.send(call());
            });
        if let Err(error) = started {
            return Err(keyring::Error::PlatformFailure(Box::new(error)));
        }
        answer
            .recv_timeout(SECRET_SERVICE_WAIT)
            .unwrap_or_else(|_| {
                Err(keyring::Error::NoStorageAccess(Box::new(
                    std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "the Secret Service did not answer",
                    ),
                )))
            })
    }
    #[cfg(not(target_os = "linux"))]
    {
        call()
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl KeyringStore {
    fn entry(key: &str) -> LauncherResult<keyring::Entry> {
        keyring::Entry::new(SERVICE, key).map_err(|e| unavailable(&e))
    }

    /// Checks that the vault answers at all, without storing anything.
    pub fn probe() -> LauncherResult<()> {
        let entry = Self::entry("availability-probe")?;
        match bounded(move || entry.get_password()) {
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(unavailable(&error)),
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl SecretStore for KeyringStore {
    fn put(&self, key: &str, secret: &SecretString) -> LauncherResult<()> {
        let entry = Self::entry(key)?;
        let secret = SecretString::new(secret.expose().to_owned());
        bounded(move || entry.set_password(secret.expose())).map_err(|e| unavailable(&e))
    }

    fn get(&self, key: &str) -> LauncherResult<Option<SecretString>> {
        let entry = Self::entry(key)?;
        match bounded(move || entry.get_password().map(SecretString::new)) {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(unavailable(&error)),
        }
    }

    fn delete(&self, key: &str) -> LauncherResult<()> {
        let entry = Self::entry(key)?;
        match bounded(move || entry.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(LauncherError::new(
                ErrorCode::SecretStoreDeleteFailed,
                "We couldn’t remove your saved sign-in from the system password store. Try signing out again.",
            )
            .with_detail("vaultError", vault_error_kind(&error))),
        }
    }

    fn persistent(&self) -> bool {
        true
    }
}

/// Session-only storage: secrets are lost when the launcher exits.
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<String, SecretString>>,
}

impl MemoryStore {
    pub fn is_empty(&self) -> bool {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }
}

impl SecretStore for MemoryStore {
    fn put(&self, key: &str, secret: &SecretString) -> LauncherResult<()> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned(), SecretString::new(secret.expose()));
        Ok(())
    }

    fn get(&self, key: &str) -> LauncherResult<Option<SecretString>> {
        Ok(self
            .entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .map(|s| SecretString::new(s.expose())))
    }

    fn delete(&self, key: &str) -> LauncherResult<()> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
        Ok(())
    }

    fn persistent(&self) -> bool {
        false
    }
}

#[cfg(test)]
pub mod test_support {
    use super::*;

    /// A store whose operations can be made to fail, for deletion-failure tests.
    #[derive(Default)]
    pub struct FlakyStore {
        pub inner: MemoryStore,
        pub fail_delete: std::sync::atomic::AtomicBool,
        pub fail_put: std::sync::atomic::AtomicBool,
    }

    impl SecretStore for FlakyStore {
        fn put(&self, key: &str, secret: &SecretString) -> LauncherResult<()> {
            if self.fail_put.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(LauncherError::new(ErrorCode::SecretStoreUnavailable, "x"));
            }
            self.inner.put(key, secret)
        }
        fn get(&self, key: &str) -> LauncherResult<Option<SecretString>> {
            self.inner.get(key)
        }
        fn delete(&self, key: &str) -> LauncherResult<()> {
            if self.fail_delete.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(LauncherError::new(ErrorCode::SecretStoreDeleteFailed, "x"));
            }
            self.inner.delete(key)
        }
        fn persistent(&self) -> bool {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip() {
        let store = MemoryStore::default();
        assert!(store.get("k").unwrap().is_none());
        store.put("k", &SecretString::new("v1")).unwrap();
        store.put("k", &SecretString::new("v2")).unwrap();
        assert_eq!(store.get("k").unwrap().unwrap().expose(), "v2");
        store.delete("k").unwrap();
        store.delete("k").unwrap();
        assert!(store.get("k").unwrap().is_none());
        assert!(!store.persistent());
    }

    /// Exercises the real OS vault when one is available (desktop sessions). On
    /// headless CI runners the vault is typically unavailable, which is reported as
    /// SECRET_STORE_UNAVAILABLE rather than silently falling back.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn os_vault_round_trip_or_explicit_unavailability() {
        match KeyringStore::probe() {
            Ok(()) => {
                let store = KeyringStore;
                let key = format!("test-{}", uuid::Uuid::new_v4());
                // A keychain that answers but refuses this session's write (a locked
                // login keychain under a runner's LaunchAgent) says so explicitly.
                if let Err(error) = store.put(&key, &SecretString::new("secret-value")) {
                    assert_eq!(error.code, ErrorCode::SecretStoreUnavailable);
                    return;
                }
                assert_eq!(store.get(&key).unwrap().unwrap().expose(), "secret-value");
                store.delete(&key).unwrap();
                assert!(store.get(&key).unwrap().is_none());
            }
            Err(error) => assert_eq!(error.code, ErrorCode::SecretStoreUnavailable),
        }
    }
}
