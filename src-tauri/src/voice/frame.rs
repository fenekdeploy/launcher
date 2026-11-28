//! The `friends-voice/1` datagrams. One QUIC datagram is one 20 ms
//! frame of Opus, or, while the player is silent, a beat that says they are
//! still there. A datagram is one version byte, one byte of flags, a 2-byte
//! big-endian sequence number, then the Opus packet (none in a beat).
//! Anything else is dropped unread.

pub const ALPN: &[u8] = b"friends-voice/1";
const VERSION: u8 = 1;
/// The largest Opus packet taken: 20 ms at 32 kbit/s is about 80 bytes, and
/// libopus never makes one over 1275.
pub const MAX_OPUS: usize = 1275;
const HEADER: usize = 4;

const SPEAKING: u8 = 1;
const MUTED: u8 = 2;
const KNOWN: u8 = SPEAKING | MUTED;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub seq: u16,
    /// The sender's microphone is off (by them, or by the owner's mute).
    pub muted: bool,
    /// The Opus packet; empty in a beat.
    pub opus: Vec<u8>,
}

impl Frame {
    /// A frame with sound counts as speaking.
    pub fn speaking(&self) -> bool {
        !self.opus.is_empty()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut flags = 0;
        if self.speaking() {
            flags |= SPEAKING;
        }
        if self.muted {
            flags |= MUTED;
        }
        let mut wire = Vec::with_capacity(HEADER + self.opus.len());
        wire.push(VERSION);
        wire.push(flags);
        wire.extend_from_slice(&self.seq.to_be_bytes());
        wire.extend_from_slice(&self.opus);
        wire
    }

    pub fn decode(wire: &[u8]) -> Option<Self> {
        let (&[version, flags, high, low], opus) = wire.split_first_chunk::<HEADER>()?;
        if version != VERSION || flags & !KNOWN != 0 || opus.len() > MAX_OPUS {
            return None;
        }
        // The speaking flag says what the length says, or the frame lies.
        if (flags & SPEAKING != 0) != !opus.is_empty() {
            return None;
        }
        Some(Self {
            seq: u16::from_be_bytes([high, low]),
            muted: flags & MUTED != 0,
            opus: opus.to_vec(),
        })
    }
}

/// Whether sequence number `a` comes after `b`, across the wrap at 65535.
pub fn after(a: u16, b: u16) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_go_round_and_junk_is_dropped() {
        let frame = Frame {
            seq: 65535,
            muted: false,
            opus: vec![1, 2, 3],
        };
        assert_eq!(Frame::decode(&frame.encode()), Some(frame));
        let beat = Frame {
            seq: 7,
            muted: true,
            opus: Vec::new(),
        };
        assert_eq!(Frame::decode(&beat.encode()), Some(beat));
        for junk in [
            &[][..],
            &[1, 0, 0][..],
            &[2, 0, 0, 0][..],
            &[1, 4, 0, 0][..],
            // Says it speaks and carries nothing, or the other way round.
            &[1, 1, 0, 0][..],
            &[1, 0, 0, 0, 9][..],
        ] {
            assert_eq!(Frame::decode(junk), None, "{junk:?}");
        }
        let mut long = vec![1, 1, 0, 0];
        long.resize(HEADER + MAX_OPUS + 1, 0);
        assert_eq!(Frame::decode(&long), None);
    }

    #[test]
    fn sequence_numbers_wrap() {
        assert!(after(1, 0));
        assert!(after(0, 65535));
        assert!(!after(65535, 0));
        assert!(!after(5, 5));
    }
}
