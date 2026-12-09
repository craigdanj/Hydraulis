//! Vibrato and chorus: a scanned delay line.
//!
//! The organ's vibrato is not an LFO on the wheels. The whole manual signal
//! runs down a delay line and a motor-driven scanner reads it back from a
//! point that sweeps up and down the line about seven times a second. The
//! changing delay bends the pitch (Doppler), so every note wobbles by the
//! same fraction. Chorus mixes the scanned signal with the direct one, so the
//! wobble turns into a moving comb filter. The line also dulls the treble a
//! little, which is part of the sound.

use super::Glide;

/// The scanner's speed, Hz: fixed by the motor and gearing.
const SCAN_HZ: f32 = 6.86;
const LINE_SIZE: usize = 4096;
const MASK: usize = LINE_SIZE - 1;

/// Vibrato and chorus settings, as on the organ's rotary switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VibratoMode {
    #[default]
    Off,
    V1,
    V2,
    V3,
    C1,
    C2,
    C3,
}

impl VibratoMode {
    pub const ALL: [VibratoMode; 7] = [
        VibratoMode::Off,
        VibratoMode::V1,
        VibratoMode::V2,
        VibratoMode::V3,
        VibratoMode::C1,
        VibratoMode::C2,
        VibratoMode::C3,
    ];

    /// Peak delay swing, seconds.
    fn depth(self) -> f32 {
        match self {
            VibratoMode::Off => 0.0,
            VibratoMode::V1 | VibratoMode::C1 => 0.12e-3,
            VibratoMode::V2 | VibratoMode::C2 => 0.22e-3,
            VibratoMode::V3 | VibratoMode::C3 => 0.36e-3,
        }
    }

    /// How much of the output is the scanned signal.
    fn wet(self) -> f32 {
        match self {
            VibratoMode::Off => 0.0,
            VibratoMode::V1 | VibratoMode::V2 | VibratoMode::V3 => 1.0,
            _ => 0.5,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Scanner {
    line: Vec<f32>,
    write: usize,
    sample_rate: f32,
    phase: f32,
    inc: f32,
    mode: VibratoMode,
    depth: Glide,
    wet: Glide,
    /// The line's treble loss.
    lp: f32,
    lp_coef: f32,
}

impl Default for Scanner {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl Scanner {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            line: vec![0.0; LINE_SIZE],
            write: 0,
            sample_rate,
            phase: 0.0,
            inc: 0.0,
            mode: VibratoMode::Off,
            depth: Glide::default(),
            wet: Glide::default(),
            lp: 0.0,
            lp_coef: 0.0,
        };
        s.set_sample_rate(sample_rate);
        s
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.inc = SCAN_HZ / sample_rate;
        // a switch change glides over ~60 ms instead of jumping
        self.depth.set_time(0.06, sample_rate);
        self.wet.set_time(0.03, sample_rate);
        self.lp_coef = 1.0 - (-std::f32::consts::TAU * 7_500.0 / sample_rate).exp();
    }

    pub fn set_mode(&mut self, mode: VibratoMode) {
        self.mode = mode;
    }

    pub fn reset(&mut self) {
        self.line.fill(0.0);
        self.lp = 0.0;
        self.depth.value = self.mode.depth();
        self.wet.value = self.mode.wet();
    }

    /// The scanner's position, 0..1 (for the panel).
    pub fn phase(&self) -> f32 {
        self.phase
    }

    /// Reads the line `delay` samples back, with 4-point Hermite interpolation.
    #[inline]
    fn read(&self, delay: f32) -> f32 {
        let d = delay.max(1.0);
        let whole = d as usize;
        let frac = d - whole as f32;
        let i = self.write.wrapping_sub(whole) & MASK;
        let y0 = self.line[(i + 1) & MASK];
        let y1 = self.line[i];
        let y2 = self.line[i.wrapping_sub(1) & MASK];
        let y3 = self.line[i.wrapping_sub(2) & MASK];
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * frac + c2) * frac + c1) * frac + y1
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.line[self.write] = x;
        let depth = self.depth.next(self.mode.depth());
        let wet = self.wet.next(self.mode.wet());
        self.phase += self.inc;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let out = if wet < 1e-4 && depth < 1e-7 {
            x
        } else {
            // the scanner sweeps the line at an even rate, so its delay is
            // close to a triangle; the plates round off the turnarounds
            let tri = 1.0 - 4.0 * (self.phase - 0.5).abs(); // -1..1
            let shaped = tri * (1.5 - 0.5 * tri * tri); // smooth at the peaks
            let delay_s = 0.05e-3 + depth * (1.0 + shaped);
            let scanned = self.read(delay_s * self.sample_rate);
            self.lp += (scanned - self.lp) * self.lp_coef;
            x + (self.lp - x) * wet
        };
        self.write = (self.write + 1) & MASK;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_passes_the_signal_through() {
        let mut s = Scanner::new(48_000.0);
        s.reset();
        for i in 0..1000 {
            let x = (i as f32 * 0.01).sin();
            assert_eq!(s.process(x), x);
        }
    }

    #[test]
    fn vibrato_bends_pitch_both_ways_and_keeps_the_level() {
        let sr = 48_000.0;
        let mut s = Scanner::new(sr);
        s.set_mode(VibratoMode::V3);
        s.reset();
        let f = 1_000.0;
        let out: Vec<f32> = (0..sr as usize)
            .map(|i| s.process((std::f32::consts::TAU * f * i as f32 / sr).sin()))
            .collect();
        // measure periods between upward zero crossings
        let mut last = None;
        let (mut shortest, mut longest) = (f32::MAX, 0.0f32);
        for i in 2_000..out.len() - 1 {
            if out[i] < 0.0 && out[i + 1] >= 0.0 {
                let t = i as f32 + out[i] / (out[i] - out[i + 1]);
                if let Some(l) = last {
                    let period: f32 = t - l;
                    shortest = shortest.min(period);
                    longest = longest.max(period);
                }
                last = Some(t);
            }
        }
        let cents = 1200.0 * (longest / shortest).log2();
        assert!(cents > 15.0 && cents < 60.0, "{cents} cents");
        let peak = out[2_000..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.85 && peak < 1.05, "{peak}");
    }
}
