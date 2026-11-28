//! The mark line (contract.md «The mark line»): the mod turns the game's own
//! account check off on its second listener, so every connection to it starts
//! with one line only this launcher can make, signed with a key it hands the
//! mod on opening. Without it no program on the computer, nor a friend posing
//! as another, gets in.
//!
//! `lnch1 <nick|*> <expires_ms> <nonce, 32 hex> <mac, 64 hex>\n`, where the mac
//! is HMAC-SHA256(key, "lnch1 <nick> <expires_ms> <nonce>"). `*` is the
//! launcher's own status ping.

use sha2::{Digest, Sha256};

/// How far ahead a line expires; the mod takes at most a minute.
const LIFETIME_MS: u64 = 30_000;
/// Who a status ping is from.
pub const PING: &str = "*";

/// The key of one opening, or of one start of a hosted world's server: 32
/// random bytes, given only to the mod (in its private request) or to that
/// server's gate (in its environment), never written anywhere else.
pub struct Key([u8; 32]);

impl Key {
    /// A new key; `None` when the system has no randomness to give.
    pub fn new() -> Option<Self> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).ok()?;
        Some(Self(bytes))
    }

    /// As the request carries it: 64 lowercase hex digits.
    pub fn hex(&self) -> String {
        hex::encode(self.0)
    }

    /// The line for a connection of `who` (a nick, or [`PING`]), made now.
    pub fn line(&self, who: &str) -> Option<Vec<u8>> {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).ok()?;
        let now = u64::try_from(chrono::Utc::now().timestamp_millis()).ok()?;
        Some(self.line_at(who, now.saturating_add(LIFETIME_MS), &nonce))
    }

    fn line_at(&self, who: &str, expires: u64, nonce: &[u8; 16]) -> Vec<u8> {
        let signed = format!("lnch1 {who} {expires} {}", hex::encode(nonce));
        let mac = hmac_sha256(&self.0, signed.as_bytes());
        format!("{signed} {}\n", hex::encode(mac)).into_bytes()
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

/// HMAC-SHA256 (RFC 2104) on the SHA-256 the launcher already has.
fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

/// What the mod does with a line, for tests: who it is from when the key
/// signed it and it has not expired.
#[cfg(test)]
pub fn verify(key_hex: &str, line: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(line).ok()?.strip_suffix('\n')?;
    let (signed, mac) = text.rsplit_once(' ')?;
    let parts: Vec<&str> = signed.split(' ').collect();
    let [tag, who, expires, nonce] = parts[..] else {
        return None;
    };
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).ok()?;
    let expires: u64 = expires.parse().ok()?;
    let key = hex::decode(key_hex).ok()?;
    let fine = tag == "lnch1"
        && nonce.len() == 32
        && expires > now
        && expires <= now + 60_000
        && hex::encode(hmac_sha256(&key, signed.as_bytes())) == mac;
    fine.then(|| who.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 1.
        assert_eq!(
            hex::encode(hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // Test case 2.
        assert_eq!(
            hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Test case 6: a key longer than a block is hashed first.
        assert_eq!(
            hex::encode(hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn a_line_is_signed_with_the_key_and_ends_the_line() {
        let key = Key([7; 32]);
        let line =
            String::from_utf8(key.line_at("Guest_One", 1_700_000_030_000, &[0xab; 16])).unwrap();
        let signed = format!("lnch1 Guest_One 1700000030000 {}", "ab".repeat(16));
        let mac = hex::encode(hmac_sha256(&[7; 32], signed.as_bytes()));
        assert_eq!(line, format!("{signed} {mac}\n"));
        // Another key signs it otherwise.
        let other =
            String::from_utf8(Key([8; 32]).line_at("Guest_One", 1_700_000_030_000, &[0xab; 16]))
                .unwrap();
        assert_ne!(line, other);
    }

    #[test]
    fn every_line_is_new_and_expires_within_a_minute() {
        let key = Key::new().unwrap();
        assert_eq!(key.hex().len(), 64);
        assert!(
            key.hex()
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        let (a, b) = (key.line(PING).unwrap(), key.line(PING).unwrap());
        assert_ne!(a, b, "a new nonce each time");
        let text = String::from_utf8(a).unwrap();
        let parts: Vec<&str> = text.trim_end_matches('\n').split(' ').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[..2], ["lnch1", "*"]);
        let expires: u64 = parts[2].parse().unwrap();
        let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
        assert!(expires > now && expires <= now + 60_000);
        assert_eq!((parts[3].len(), parts[4].len()), (32, 64));
        assert_eq!(format!("{:?}", key), "Key(…)", "never printed");
    }
}
