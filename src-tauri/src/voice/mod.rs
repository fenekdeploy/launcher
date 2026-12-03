//! Voice calls with friends. friends.lapi.sh says who sits in which
//! call and which tunnel key each uses; the sound goes straight between the
//! launchers over iroh, or through relay.lapi.sh, end to end encrypted, and
//! never reaches the server.

pub mod call;
pub mod capture;
pub mod codec;
pub mod device;
pub mod engine;
pub mod frame;
pub mod jitter;
pub mod key;
pub mod mix;
pub mod net;
pub mod no_keys;
#[cfg(target_os = "android")]
pub mod phone;

#[cfg(test)]
mod tests;

/// People in one call at most, as friends.lapi.sh seats them.
pub const SEATS: usize = 10;

/// Whether text has the shape of a key as friends.lapi.sh writes it: 64
/// lowercase hex digits.
pub fn key_shape(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
