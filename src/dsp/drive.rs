//! The preamp: treble roll-off, then a valve stage that can be pushed into
//! overdrive.
//!
//! The valve curve is asymmetric: biased, and clipping lower on one side
//! than the other, so it adds even harmonics at every level of drive and
//! compresses as it breaks up, the way a driven organ preamp growls
//! rather than buzzes. It runs at 4× the sample rate so the harmonics it adds
//! above Nyquist are filtered off instead of folding back as aliasing; the
//! minimum-phase filters add well under a millisecond of delay.

use super::Glide;
use ichos::dsp::{Oversampler, Phase};

/// Bias of the valve curve: how lopsided it is when played gently.
const BIAS: f32 = 0.2;
/// Grid bias relative to the signal: when driven hard this moves the
/// clipping off-centre, so the waveform's halves differ in width and even
/// harmonics survive heavy clipping.
const GRID_BIAS: f32 = 0.04;

/// Fast tanh, accurate to about 2e-4 and exactly ±1 beyond ±4.97.
#[inline]
pub fn tanh_fast(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let x2 = x * x;
    let n = x * (135_135.0 + x2 * (17_325.0 + x2 * (378.0 + x2)));
    let d = 135_135.0 + x2 * (62_370.0 + x2 * (3_150.0 + x2 * 28.0));
    (n / d).clamp(-1.0, 1.0)
}

/// The valve's transfer curve: the negative swing clips at 0.7, the positive
/// at 1, with unit slope through zero on both sides.
#[inline]
fn valve(u: f32) -> f32 {
    if u >= 0.0 {
        tanh_fast(u)
    } else {
        0.7 * tanh_fast(u / 0.7)
    }
}

#[derive(Debug, Clone)]
pub struct Preamp {
    sample_rate: f32,
    tone: f32,
    tone_coef: f32,
    drive: Glide,
    target: f32,
    os: Oversampler,
    /// DC blocker after the biased curve.
    dc_x: f32,
    dc_y: f32,
    dc_coef: f32,
    bias_slope: f32,
}

impl Default for Preamp {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl Preamp {
    pub fn new(sample_rate: f32) -> Self {
        let mut p = Self {
            sample_rate,
            tone: 0.0,
            tone_coef: 1.0,
            drive: Glide::default(),
            target: 0.0,
            os: Oversampler::new(4, 4, Phase::Minimum),
            dc_x: 0.0,
            dc_y: 0.0,
            dc_coef: 0.0,
            bias_slope: 0.0,
        };
        let t = tanh_fast(BIAS);
        p.bias_slope = 1.0 - t * t;
        p.set_sample_rate(sample_rate);
        p
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.drive.set_time(0.03, sample_rate);
        self.dc_coef = (-std::f32::consts::TAU * 12.0 / sample_rate).exp();
    }

    /// Treble roll-off, Hz.
    pub fn set_tone(&mut self, hz: f32) {
        let hz = hz.clamp(200.0, 0.45 * self.sample_rate);
        self.tone_coef = 1.0 - (-std::f32::consts::TAU * hz / self.sample_rate).exp();
    }

    /// Overdrive, 0..=1.
    pub fn set_drive(&mut self, drive: f32) {
        self.target = drive.clamp(0.0, 1.0);
    }

    pub fn reset(&mut self) {
        self.tone = 0.0;
        self.os.reset();
        self.dc_x = 0.0;
        self.dc_y = 0.0;
        self.drive.value = self.target;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.tone += (x - self.tone) * self.tone_coef;
        let d = self.drive.next(self.target);
        // up to +36 dB into the valve; the make-up lets a driven organ come out a
        // little louder, as it does through a real preamp
        let gain = 1.0 + 62.0 * d * d;
        let makeup = 1.0 / (self.bias_slope * gain.powf(0.33));
        let bias = BIAS + GRID_BIAS * gain;
        let offset = valve(bias);
        let y = self
            .os
            .process(self.tone * gain, |v| valve(v + bias) - offset)
            * makeup;
        // remove the DC the bias leaves
        let out = y - self.dc_x + self.dc_coef * self.dc_y;
        self.dc_x = y;
        self.dc_y = out;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tanh_fast_is_close() {
        for i in -600..=600 {
            let x = i as f32 / 100.0;
            assert!((tanh_fast(x) - x.tanh()).abs() < 3e-4, "{x}");
        }
    }

    fn harmonics(drive: f32) -> (f32, f32) {
        let sr = 48_000.0;
        let mut p = Preamp::new(sr);
        p.set_tone(20_000.0);
        p.set_drive(drive);
        p.reset();
        let f = 375.0; // exactly 128 samples a cycle
        let n = 48_000;
        let out: Vec<f32> = (0..n)
            .map(|i| p.process(0.3 * (std::f32::consts::TAU * f * i as f32 / sr).sin()))
            .collect();
        let tail = &out[n - 9_600..];
        let amp = |h: f32| {
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (i, x) in tail.iter().enumerate() {
                let ph = std::f32::consts::TAU * f * h * i as f32 / sr;
                re += x * ph.cos();
                im += x * ph.sin();
            }
            2.0 * (re * re + im * im).sqrt() / tail.len() as f32
        };
        (amp(1.0), amp(2.0) / amp(1.0))
    }

    #[test]
    fn clean_at_zero_and_growls_when_driven() {
        let (fundamental, second) = harmonics(0.0);
        assert!((fundamental - 0.3).abs() < 0.03, "{fundamental}");
        assert!(second < 0.05, "{second}");
        let (driven, second) = harmonics(1.0);
        assert!(second > 0.02, "{second}");
        // make-up keeps the level in the same ballpark
        assert!(driven > 0.1 && driven < 0.9, "{driven}");
    }
}
