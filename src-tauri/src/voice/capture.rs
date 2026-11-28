//! What the microphone gives, made into what is sent: the input
//! volume, noise suppression (RNNoise, in Rust), and the choice of when the
//! microphone is open: by voice (the default), while a key is held, or
//! always. Sound below the threshold is not sent at all, so silence costs
//! no traffic.

use super::codec::FRAME;

/// RNNoise works on 10 ms at 48 kHz.
const HALF: usize = 480;
/// After the voice drops below the threshold the microphone stays open this
/// many frames (400 ms), so words are not cut at their ends.
const HANGOVER: u32 = 20;
/// The quietest level reported, in dBFS.
pub const FLOOR_DB: f32 = -90.0;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum Activation {
    /// Open while the level is over the threshold.
    #[default]
    Voice,
    /// Open while the push-to-talk key is held.
    Push,
    /// Always open.
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shaping {
    pub activation: Activation,
    /// For [`Activation::Voice`], in dBFS (−80 to 0).
    pub threshold_db: f32,
    pub noise_suppression: bool,
    /// The microphone's volume, 0 to 2.
    pub gain: f32,
}

impl Default for Shaping {
    fn default() -> Self {
        Self {
            activation: Activation::Voice,
            threshold_db: -50.0,
            noise_suppression: true,
            gain: 1.0,
        }
    }
}

/// One 20 ms frame out of the chain.
#[derive(Debug, Clone, PartialEq)]
pub struct Out {
    /// The sound to send, when the microphone is open.
    pub pcm: Option<Vec<f32>>,
    /// Its level after processing, in dBFS, for the meter.
    pub level_db: f32,
}

pub struct Capture {
    shaping: Shaping,
    denoise: Box<nnnoiseless::DenoiseState<'static>>,
    pending: Vec<f32>,
    frame: Vec<f32>,
    /// Frames left of the hangover.
    open_for: u32,
    /// The push-to-talk key is held.
    pub held: bool,
}

pub fn level_db(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return FLOOR_DB;
    }
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    (10.0 * mean.max(1e-12).log10()).max(FLOOR_DB)
}

impl Capture {
    pub fn new(shaping: Shaping) -> Self {
        Self {
            shaping,
            denoise: nnnoiseless::DenoiseState::new(),
            pending: Vec::with_capacity(HALF * 2),
            frame: Vec::with_capacity(FRAME),
            open_for: 0,
            held: false,
        }
    }

    pub fn set_shaping(&mut self, shaping: Shaping) {
        self.shaping = shaping;
    }

    /// Takes microphone samples (48 kHz mono, ±1.0) and gives each 20 ms
    /// frame they complete.
    pub fn push(&mut self, samples: &[f32]) -> Vec<Out> {
        let mut frames = Vec::new();
        let gain = self.shaping.gain.clamp(0.0, 2.0);
        for &sample in samples {
            let sample = if sample.is_finite() {
                sample * gain
            } else {
                0.0
            };
            self.pending.push(sample.clamp(-1.0, 1.0));
            if self.pending.len() < HALF {
                continue;
            }
            let half: Vec<f32> = if self.shaping.noise_suppression {
                // RNNoise counts in 16-bit steps.
                let scaled: Vec<f32> = self.pending.iter().map(|s| s * 32767.0).collect();
                let mut out = [0.0; HALF];
                self.denoise.process_frame(&mut out, &scaled);
                out.iter().map(|s| (s / 32767.0).clamp(-1.0, 1.0)).collect()
            } else {
                self.pending.clone()
            };
            self.pending.clear();
            self.frame.extend(half);
            if self.frame.len() == FRAME {
                let pcm = std::mem::take(&mut self.frame);
                frames.push(self.gate(pcm));
            }
        }
        frames
    }

    fn gate(&mut self, pcm: Vec<f32>) -> Out {
        let level = level_db(&pcm);
        let open = match self.shaping.activation {
            Activation::Always => true,
            Activation::Push => self.held,
            Activation::Voice => {
                if level >= self.shaping.threshold_db {
                    self.open_for = HANGOVER;
                    true
                } else if self.open_for > 0 {
                    self.open_for -= 1;
                    true
                } else {
                    false
                }
            }
        };
        Out {
            pcm: open.then_some(pcm),
            level_db: level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::codec::tests::voice;

    fn shaped(activation: Activation, noise_suppression: bool) -> Capture {
        Capture::new(Shaping {
            activation,
            noise_suppression,
            ..Shaping::default()
        })
    }

    #[test]
    fn voice_opens_the_microphone_and_silence_closes_it_after_a_while() {
        let mut capture = shaped(Activation::Voice, false);
        let mut sound = voice(FRAME * 10);
        sound.extend(vec![0.0; FRAME * 40]);
        let frames = capture.push(&sound);
        assert_eq!(frames.len(), 50);
        assert!(frames[..10].iter().all(|f| f.pcm.is_some()));
        assert!(
            frames[10..10 + HANGOVER as usize]
                .iter()
                .all(|f| f.pcm.is_some()),
            "hangover"
        );
        assert!(
            frames[10 + HANGOVER as usize..]
                .iter()
                .all(|f| f.pcm.is_none())
        );
        assert!(frames[49].level_db <= FLOOR_DB + 1.0);
    }

    #[test]
    fn push_to_talk_and_always_ignore_the_level() {
        let mut capture = shaped(Activation::Push, false);
        let quiet = vec![0.0; FRAME * 2];
        assert!(capture.push(&quiet).iter().all(|f| f.pcm.is_none()));
        capture.held = true;
        assert!(capture.push(&quiet).iter().all(|f| f.pcm.is_some()));
        let mut capture = shaped(Activation::Always, true);
        assert!(capture.push(&quiet).iter().all(|f| f.pcm.is_some()));
    }

    #[test]
    fn noise_is_turned_down_and_junk_samples_are_tamed() {
        let mut seed = 7_u32;
        let mut hiss = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.004
        };
        // A steady hiss, as from a fan or a cheap microphone.
        let noise: Vec<f32> = (0..FRAME * 100).map(|_| hiss()).collect();
        let plain = shaped(Activation::Always, false).push(&noise);
        let cleaned = shaped(Activation::Always, true).push(&noise);
        let tail = |frames: &[Out]| frames[75..].iter().map(|f| f.level_db).sum::<f32>() / 25.0;
        assert!(
            tail(&cleaned) < tail(&plain) - 6.0,
            "{} {}",
            tail(&cleaned),
            tail(&plain)
        );
        let mut capture = shaped(Activation::Always, true);
        let junk = [f32::NAN, f32::INFINITY, -1e9, 1e9];
        let frames = capture.push(&junk.repeat(FRAME / 2));
        assert!(
            frames
                .iter()
                .all(|f| f.pcm.as_ref().unwrap().iter().all(|s| s.is_finite()))
        );
    }
}
