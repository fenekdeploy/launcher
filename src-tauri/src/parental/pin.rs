//! The parent's PIN and recovery code: only their scrypt hashes are kept, each
//! with its own salt, and a check takes the same time whether it matches or not.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD as B64;
use serde::{Deserialize, Serialize};

use crate::secrets::SecretString;

/// scrypt cost: 2^14 rounds of 8 × 1 KiB (16 MiB), about 50 ms on a phone.
///
/// A 4 to 6 digit PIN has at most a million values: anyone who can read the saved hash
/// finds the PIN offline in seconds, whatever the cost. The hash only keeps the PIN out
/// of plain sight; the barrier is the waits after wrong tries and the copy in the
/// system's vault (`super::Parental`), never the hash alone.
const LOG_N: u8 = 14;
const R: u32 = 8;
const P: u32 = 1;
const SALT: usize = 16;
const HASH: usize = 32;
/// The recovery code's letters: no 0/O, 1/I/L, 5/S, 2/Z, 8/B.
const ALPHABET: &[u8] = b"ACDEFGHJKMNPQRTUVWXY34679";
const CODE_LEN: usize = 16;

/// A PIN: 4 to 6 ASCII digits.
pub fn valid_pin(pin: &str) -> bool {
    (4..=6).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// A recovery code as typed: its letters, spaces and dashes dropped, case ignored.
pub fn normal_code(code: &str) -> Option<String> {
    let kept: String = code
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (kept.len() == CODE_LEN && kept.bytes().all(|b| ALPHABET.contains(&b))).then_some(kept)
}

/// A salted scrypt hash, as kept on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hashed {
    pub salt: String,
    pub hash: String,
}

fn derive(secret: &[u8], salt: &[u8]) -> Option<[u8; HASH]> {
    let params = scrypt::Params::new(LOG_N, R, P, HASH).ok()?;
    let mut out = [0u8; HASH];
    scrypt::scrypt(secret, salt, &params, &mut out).ok()?;
    Some(out)
}

/// Hashes `secret` with a fresh salt; `None` when the system gives no randomness.
pub fn hash(secret: &SecretString) -> Option<Hashed> {
    let mut salt = [0u8; SALT];
    getrandom::fill(&mut salt).ok()?;
    let out = derive(secret.expose().as_bytes(), &salt)?;
    Some(Hashed {
        salt: B64.encode(salt),
        hash: B64.encode(out),
    })
}

/// Whether `secret` is the one `kept` was made from. A damaged record matches nothing.
pub fn matches(secret: &SecretString, kept: &Hashed) -> bool {
    let (Ok(salt), Ok(want)) = (B64.decode(&kept.salt), B64.decode(&kept.hash)) else {
        return false;
    };
    if salt.len() != SALT || want.len() != HASH {
        return false;
    }
    let Some(got) = derive(secret.expose().as_bytes(), &salt) else {
        return false;
    };
    // The whole hash is compared, whatever differs first.
    got.iter().zip(&want).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// A new recovery code, `XXXX-XXXX-XXXX-XXXX`.
pub fn new_code() -> Option<SecretString> {
    let mut out = String::with_capacity(CODE_LEN + 3);
    let mut taken = 0;
    while taken < CODE_LEN {
        let mut byte = [0u8; 1];
        getrandom::fill(&mut byte).ok()?;
        // 250 is the largest multiple of 25 under 256: no letter comes up more often.
        if byte[0] >= 250 {
            continue;
        }
        if taken > 0 && taken % 4 == 0 {
            out.push('-');
        }
        out.push(char::from(ALPHABET[usize::from(byte[0]) % ALPHABET.len()]));
        taken += 1;
    }
    Some(SecretString::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_are_four_to_six_digits() {
        for good in ["0000", "4826", "123456"] {
            assert!(valid_pin(good), "{good}");
        }
        for bad in [
            "", "123", "1234567", "12a4", "١٢٣٤", "12 34", "+1234", "12345\n",
        ] {
            assert!(!valid_pin(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_hash_matches_its_pin_only() {
        let kept = hash(&SecretString::new("4826")).unwrap();
        assert!(matches(&SecretString::new("4826"), &kept));
        assert!(!matches(&SecretString::new("4827"), &kept));
        assert!(!matches(&SecretString::new(""), &kept));
        // The same PIN hashed again has another salt.
        assert_ne!(hash(&SecretString::new("4826")).unwrap(), kept);
    }

    #[test]
    fn a_damaged_record_matches_nothing() {
        let kept = hash(&SecretString::new("4826")).unwrap();
        for broken in [
            Hashed {
                salt: "!!".into(),
                ..kept.clone()
            },
            Hashed {
                hash: String::new(),
                ..kept.clone()
            },
            Hashed {
                salt: B64.encode([0u8; 4]),
                ..kept.clone()
            },
            Hashed {
                hash: B64.encode([0u8; 64]),
                ..kept.clone()
            },
        ] {
            assert!(!matches(&SecretString::new("4826"), &broken));
        }
    }

    #[test]
    fn recovery_codes_read_back_however_they_are_typed() {
        let code = new_code().unwrap();
        let shown = code.expose().to_owned();
        assert_eq!(shown.len(), 19);
        assert_eq!(shown.matches('-').count(), 3);
        let plain = normal_code(&shown).unwrap();
        assert_eq!(
            normal_code(&shown.to_lowercase().replace('-', " ")).as_deref(),
            Some(plain.as_str())
        );
        assert_eq!(normal_code("ABCD-EFGH"), None);
        assert_eq!(normal_code("OOOO-OOOO-OOOO-OOOO"), None);
        assert_ne!(new_code().unwrap().expose(), shown);
    }
}
