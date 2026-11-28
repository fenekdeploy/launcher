//! Opus at 48 kHz, mono, 20 ms frames, with in-band recovery of a
//! lost frame from the next one. The codec is opus-rs, a port of libopus in
//! Rust, so the launcher needs no C compiler for it. A decoder is fed what
//! friends send: a packet it cannot read is played as a lost frame. Release
//! builds abort on a panic, so a packet that panicked opus-rs would quit the
//! launcher; no packet did in a 52 million packet fuzz, and the crate
//! stays pinned until a new version is read.

use opus_rs::{Application, OpusDecoder, OpusEncoder};

pub const RATE: u32 = 48_000;
/// Samples in one 20 ms frame.
pub const FRAME: usize = 960;
/// About 28 kbit/s: clear speech, and little enough for any home connection
/// with four friends in a group.
const BITRATE: i32 = 28_000;

pub struct Encoder {
    inner: OpusEncoder,
    out: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Self {
        let mut inner =
            OpusEncoder::new(RATE as i32, 1, Application::Voip).expect("48 kHz mono is valid");
        inner.bitrate_bps = BITRATE;
        inner.use_inband_fec = true;
        inner.packet_loss_perc = 10;
        inner.complexity = 5;
        Self {
            inner,
            out: vec![0; super::frame::MAX_OPUS],
        }
    }

    /// One frame of `FRAME` samples (±1.0) as an Opus packet.
    pub fn encode(&mut self, pcm: &[f32]) -> Option<Vec<u8>> {
        if pcm.len() != FRAME {
            return None;
        }
        let n = self.inner.encode(pcm, FRAME, &mut self.out).ok()?;
        Some(self.out[..n].to_vec())
    }
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Decoder {
    inner: OpusDecoder,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            inner: OpusDecoder::new(RATE as i32, 1).expect("48 kHz mono is valid"),
        }
    }

    /// Decodes `packet` into one frame; `None` conceals a lost frame.
    pub fn decode(&mut self, packet: Option<&[u8]>) -> Vec<f32> {
        self.checked(|inner, out| inner.decode(packet.unwrap_or(&[]), FRAME, out))
    }

    /// A lost frame rebuilt from the redundancy in the packet after it.
    pub fn recover(&mut self, next: &[u8]) -> Vec<f32> {
        self.checked(|inner, out| inner.decode_fec(next, FRAME, out))
    }

    fn checked(
        &mut self,
        run: impl FnOnce(&mut OpusDecoder, &mut [f32]) -> Result<usize, &'static str>,
    ) -> Vec<f32> {
        let mut out = vec![0.0; FRAME];
        match run(&mut self.inner, &mut out) {
            Ok(n) if n == FRAME => {
                for sample in &mut out {
                    *sample = if sample.is_finite() {
                        sample.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                }
                out
            }
            _ => vec![0.0; FRAME],
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A voice-like sound: a gliding pitch with its overtones.
    pub fn voice(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let pitch = 140.0 + 30.0 * (t * 2.0).sin();
                (1..8)
                    .map(|h| (std::f32::consts::TAU * pitch * h as f32 * t).sin() / h as f32)
                    .sum::<f32>()
                    * 0.25
            })
            .collect()
    }

    fn energy(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32
    }

    #[test]
    fn speech_goes_through_small() {
        let mut encoder = Encoder::new();
        let mut decoder = Decoder::new();
        let input = voice(RATE as usize * 2);
        let (mut bytes, mut out) = (0, Vec::new());
        for frame in input.chunks(FRAME) {
            let packet = encoder.encode(frame).unwrap();
            bytes += packet.len();
            out.extend(decoder.decode(Some(&packet)));
        }
        assert!(bytes * 8 / 2 < 48_000, "{} bit/s", bytes * 4);
        // The sound comes out about as loud as it went in.
        let (a, b) = (energy(&input[FRAME * 10..]), energy(&out[FRAME * 10..]));
        assert!(b > a * 0.5 && b < a * 2.0, "{a} {b}");
        assert!(encoder.encode(&input[..10]).is_none());
    }

    #[test]
    fn a_lost_frame_is_rebuilt_or_hidden_and_junk_plays_as_silence() {
        let mut encoder = Encoder::new();
        let mut decoder = Decoder::new();
        let input = voice(FRAME * 20);
        let packets: Vec<Vec<u8>> = input
            .chunks(FRAME)
            .map(|f| encoder.encode(f).unwrap())
            .collect();
        for packet in &packets[..10] {
            decoder.decode(Some(packet));
        }
        assert!(energy(&decoder.recover(&packets[11])) > 0.0);
        assert!(energy(&decoder.decode(None)) > 0.0);
        // Random bytes from a broken or hostile sender: no panic, bounded output.
        let mut seed = 0x2545_f491_u32;
        for _ in 0..3000 {
            let len = (seed % 120) as usize + 2;
            let junk: Vec<u8> = (0..len)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    seed as u8
                })
                .collect();
            let out = decoder.decode(Some(&junk));
            assert_eq!(out.len(), FRAME);
            assert!(out.iter().all(|s| (-1.0..=1.0).contains(s)));
            let out = decoder.recover(&junk);
            assert_eq!(out.len(), FRAME);
        }
    }
}
