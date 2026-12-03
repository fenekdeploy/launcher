//! Sound between the devices' formats and the call's 48 kHz mono,
//! and friends' voices added together, each at its own volume.

/// Changes the sample rate of a stream, in pieces, by straight lines
/// between samples. Voice in Opus stays under 12 kHz, far below where that
/// would be heard.
pub struct Resampler {
    /// Input samples per output sample.
    step: f64,
    /// Where the next output sample falls, counted from `last`.
    at: f64,
    last: f32,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            step: f64::from(from.max(1)) / f64::from(to.max(1)),
            at: 0.0,
            last: 0.0,
        }
    }

    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if (self.step - 1.0).abs() < f64::EPSILON {
            out.extend_from_slice(input);
            return;
        }
        for &sample in input {
            // Output samples between `last` (at 0) and `sample` (at 1).
            while self.at < 1.0 {
                let t = self.at as f32;
                out.push(self.last + (sample - self.last) * t);
                self.at += self.step;
            }
            self.at -= 1.0;
            self.last = sample;
        }
    }
}

/// Interleaved frames of `channels` as one channel.
pub fn to_mono(input: &[f32], channels: usize) -> Vec<f32> {
    let channels = channels.max(1);
    input
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Adds `voice` into `into` at `volume` (0 to 2).
pub fn add(into: &mut [f32], voice: &[f32], volume: f32) {
    for (out, sample) in into.iter_mut().zip(voice) {
        *out += sample * volume;
    }
}

/// Keeps the sum of voices inside ±1 without hard clipping.
pub fn limit(samples: &mut [f32]) {
    for sample in samples {
        let s = *sample;
        *sample = if s.abs() <= 0.8 {
            s
        } else {
            // A soft knee above 0.8 that never goes past 1.
            s.signum() * (0.8 + 0.2 * ((s.abs() - 0.8) / 0.2).tanh())
        };
    }
}

/// Direction of a local toggle confirmation chime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Sound or microphone turned back on (gentle ascending two-note chime).
    On,
    /// Sound or microphone turned off (gentle descending two-note chime).
    Off,
}

/// Synthesizes a short (~90 ms, 48 kHz mono) click-free two-tone cue at −20 dBFS.
pub fn chime(tone: Tone) -> Vec<f32> {
    const RATE: f32 = super::codec::RATE as f32;
    const HALF: usize = 2160; // 45 ms per note
    const FADE: usize = 240; // 5 ms smooth ramp
    const AMP: f32 = 0.10;
    let (first, second) = match tone {
        Tone::On => (440.0_f32, 590.0_f32),
        Tone::Off => (520.0_f32, 390.0_f32),
    };
    let mut out = Vec::with_capacity(HALF * 2);
    for freq in [first, second] {
        for i in 0..HALF {
            let env = if i < FADE {
                0.5 - 0.5 * (std::f32::consts::PI * i as f32 / FADE as f32).cos()
            } else if i >= HALF - FADE {
                let left = HALF - 1 - i;
                0.5 - 0.5 * (std::f32::consts::PI * left as f32 / FADE as f32).cos()
            } else {
                1.0
            };
            let t = i as f32 / RATE;
            out.push((std::f32::consts::TAU * freq * t).sin() * AMP * env);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_change_by_the_right_count() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
            (48_000, 48_000),
        ] {
            let mut resampler = Resampler::new(from, to);
            let mut out = Vec::new();
            for _ in 0..10 {
                resampler.push(&vec![0.5; from as usize / 10], &mut out);
            }
            let expected = to as i64;
            assert!(
                (out.len() as i64 - expected).abs() <= 2,
                "{from}->{to}: {}",
                out.len()
            );
            assert!(out[10..].iter().all(|s| (s - 0.5).abs() < 1e-4));
        }
    }

    #[test]
    fn channels_and_voices_mix_inside_the_range() {
        assert_eq!(to_mono(&[1.0, 0.0, 0.5, 0.5, 9.0], 2), vec![0.5, 0.5]);
        let mut sum = vec![0.0; 3];
        add(&mut sum, &[0.9, -0.9, 0.1], 2.0);
        add(&mut sum, &[0.9, -0.9, 0.1], 2.0);
        limit(&mut sum);
        assert!(sum.iter().all(|s| s.abs() <= 1.0));
        assert!((sum[2] - 0.4).abs() < 1e-6, "quiet sound untouched");
    }

    #[test]
    fn chime_is_short_quiet_and_click_free() {
        for tone in [Tone::On, Tone::Off] {
            let samples = chime(tone);
            assert_eq!(samples.len(), 4320);
            assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 0.11));
            assert!(samples[0].abs() < 1e-6);
            assert!(samples[samples.len() - 1].abs() < 1e-6);
        }
    }
}
