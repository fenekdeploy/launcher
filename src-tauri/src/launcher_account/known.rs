//! Known devices (stage 3): this launcher keeps an Ed25519 key for each
//! launcher account it was signed in to, in the system's password store, also
//! after sign-out. The account service keeps the public half. When the player
//! has lost the account's email, the sign-in window carries a ticket for each
//! kept key (`known` on `/authorize`), and the service's "No access to your
//! email?" offers this device as the way back.
//!
//! At most [`KEPT_MAX`] keys, the most recently signed-in account first. The
//! keys never leave this device; only signatures of the service's nonces do.

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::auth::vault::SecretStore;
use crate::secrets::SecretString;

/// The password store's entry holding the kept keys.
pub(crate) const KEPT_KEY: &str = "known-devices";
/// Accounts one device keeps a key for.
pub(super) const KEPT_MAX: usize = 4;
/// Devices "Account protection" shows at most.
pub(super) const DEVICES_SHOWN: usize = 20;
/// What this launcher signs: these words, then the nonce (services/oauth/src/known.rs).
const SIGNED_PREFIX: &str = "fenek-known-device:";

/// One account's key on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    pub account: String,
    /// The service's id for the key, once it took it.
    #[serde(default)]
    pub device: Option<String>,
    /// The key's 32 secret bytes, base64url.
    pub secret: String,
}

/// A service ID, nonce or ticket as the service makes them: URL-safe, bounded.
pub(super) fn is_token(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn secret_key(kept: &Kept) -> Option<iroh::SecretKey> {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&kept.secret)
        .ok()?;
    let bytes: [u8; 32] = bytes.try_into().ok()?;
    Some(iroh::SecretKey::from_bytes(&bytes))
}

impl Kept {
    /// A new key for `account`, from the system's randomness.
    pub fn new(account: &str) -> Option<Self> {
        let mut bytes = zeroize::Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).ok()?;
        Some(Self {
            account: account.to_owned(),
            device: None,
            secret: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes.as_ref()),
        })
    }

    /// The public half, as the service takes it.
    pub fn public(&self) -> Option<String> {
        secret_key(self)
            .map(|k| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(k.public().as_bytes()))
    }

    /// The service's nonce, signed.
    pub fn sign(&self, nonce: &str) -> Option<String> {
        let signature = secret_key(self)?.sign(format!("{SIGNED_PREFIX}{nonce}").as_bytes());
        Some(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    fn valid(&self) -> bool {
        is_token(&self.account, 64)
            && self.device.as_deref().is_none_or(|d| is_token(d, 64))
            && secret_key(self).is_some()
    }
}

/// The kept keys, checked; junk in the store reads as none.
pub(super) fn kept(vault: &dyn SecretStore) -> Vec<Kept> {
    vault
        .get(KEPT_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<Kept>>(s.expose()).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(Kept::valid)
        .take(KEPT_MAX)
        .collect()
}

pub(super) fn save(vault: &dyn SecretStore, list: &[Kept]) {
    if let Ok(text) = serde_json::to_string(&list[..list.len().min(KEPT_MAX)]) {
        let _ = vault.put(KEPT_KEY, &SecretString::new(text));
    }
}

/// The account's key, first in the list (a new one when it had none).
pub(super) fn take(vault: &dyn SecretStore, account: &str) -> Option<(Kept, Vec<Kept>)> {
    let mut list = kept(vault);
    let entry = match list.iter().position(|k| k.account == account) {
        Some(at) => list.remove(at),
        None => Kept::new(account)?,
    };
    Some((entry, list))
}

/// Puts `entry` first and keeps the list.
pub(super) fn put_first(vault: &dyn SecretStore, entry: Kept, mut rest: Vec<Kept>) {
    rest.insert(0, entry);
    rest.truncate(KEPT_MAX);
    save(vault, &rest);
}

/// The service's id for this device's key of `account`, if it took one.
pub(super) fn device_of(vault: &dyn SecretStore, account: &str) -> Option<String> {
    kept(vault)
        .into_iter()
        .find(|k| k.account == account)
        .and_then(|k| k.device)
}

/// Forgets the service's id of a key it no longer knows; the key itself is
/// offered again at the next sign-in.
pub(super) fn drop_device(vault: &dyn SecretStore, device: &str) {
    let mut list = kept(vault);
    for entry in &mut list {
        if entry.device.as_deref() == Some(device) {
            entry.device = None;
        }
    }
    save(vault, &list);
}

/// Forgets `account`'s key here: the account is gone.
pub(super) fn remove(vault: &dyn SecretStore, account: &str) {
    let mut list = kept(vault);
    list.retain(|k| k.account != account);
    save(vault, &list);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_kept_signed_and_bounded() {
        let vault = crate::auth::vault::MemoryStore::default();
        assert!(kept(&vault).is_empty());
        for n in 0..6 {
            let (mut entry, rest) = take(&vault, &format!("account{n}")).unwrap();
            entry.device = Some(format!("device{n}"));
            put_first(&vault, entry, rest);
        }
        let list = kept(&vault);
        assert_eq!(list.len(), KEPT_MAX);
        assert_eq!(list[0].account, "account5");
        assert_eq!(device_of(&vault, "account2").as_deref(), Some("device2"));
        assert_eq!(device_of(&vault, "account0"), None, "the oldest went");
        // The same account takes its own key again.
        let (again, rest) = take(&vault, "account3").unwrap();
        assert_eq!(again.device.as_deref(), Some("device3"));
        let public = again.public().unwrap();
        put_first(&vault, again, rest);
        assert_eq!(kept(&vault)[0].public().unwrap(), public);

        // A signature the service checks (ed25519, the prefix, the nonce).
        let entry = &kept(&vault)[0];
        let signature = entry.sign("nonce").unwrap();
        let key_bytes: [u8; 32] = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(&public)
            .unwrap()
            .try_into()
            .unwrap();
        let signature_bytes: [u8; 64] = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(&signature)
            .unwrap()
            .try_into()
            .unwrap();
        let key = iroh::PublicKey::from_bytes(&key_bytes).unwrap();
        let signature = iroh::Signature::from_bytes(&signature_bytes);
        assert!(key.verify(b"fenek-known-device:nonce", &signature).is_ok());
        assert!(key.verify(b"fenek-known-device:other", &signature).is_err());

        drop_device(&vault, "device3");
        assert_eq!(device_of(&vault, "account3"), None);
        remove(&vault, "account3");
        assert!(kept(&vault).iter().all(|k| k.account != "account3"));

        // Junk in the store reads as nothing, and junk entries are left out.
        vault.put(KEPT_KEY, &SecretString::new("not json")).unwrap();
        assert!(kept(&vault).is_empty());
        vault
            .put(
                KEPT_KEY,
                &SecretString::new(
                    r#"[{"account":"a b","secret":"x"},{"account":"ok","device":"<x>","secret":"AAAA"}]"#,
                ),
            )
            .unwrap();
        assert!(kept(&vault).is_empty());
    }
}
