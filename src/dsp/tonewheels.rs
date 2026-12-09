//! The tonewheel generator: 91 wheels that turn all the time, one per
//! semitone from C1 (32.7 Hz) to F#8 (5.9 kHz).
//!
//! The manual never starts or stops an oscillator; pressing a key only closes
//! contacts that connect wheels to the drawbar busbars. So every wheel keeps
//! its own free-running phase, and two keys sharing a wheel (a 4' on one key
//! and the 8' an octave up) share its phase exactly, as on the real thing.
//! That is what makes a drawbar organ beat and lock the way it does.

use super::Rng;

/// Number of tonewheels.
pub const WHEELS: usize = 91;
/// MIDI note of the lowest wheel (C1).
pub const LOWEST_NOTE: i32 = 24;

const TABLE_BITS: u32 = 12;
const TABLE_SIZE: usize = 1 << TABLE_BITS;
const FRAC_BITS: u32 = 32 - TABLE_BITS;
const FRAC_SCALE: f32 = 1.0 / (1u32 << FRAC_BITS) as f32;

/// The wheel that sounds MIDI pitch `pitch`, folded back by octaves into the
/// generator's range, as the organ's wiring does at both ends of the keyboard.
pub fn wheel_for_pitch(pitch: i32) -> usize {
    let mut i = pitch - LOWEST_NOTE;
    while i < 0 {
        i += 12;
    }
    while i >= WHEELS as i32 {
        i -= 12;
    }
    i as usize
}

/// Frequency of wheel `index` in Hz.
pub fn wheel_frequency(index: usize) -> f64 {
    440.0 * 2f64.powf((index as f64 + LOWEST_NOTE as f64 - 69.0) / 12.0)
}

#[derive(Debug, Clone)]
pub struct Tonewheels {
    /// 32-bit fixed-point phases: wrapping is free and exact.
    phase: [u32; WHEELS],
    inc: [u32; WHEELS],
    /// Level of each wheel: the top octaves are a little quieter.
    level: [f32; WHEELS],
    /// Third-harmonic content. The low wheels are not pure sines.
    third: [f32; WHEELS],
    /// One sine cycle plus a guard point for interpolation.
    table: Vec<f32>,
}

impl Default for Tonewheels {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl Tonewheels {
    pub fn new(sample_rate: f32) -> Self {
        let table = (0..=TABLE_SIZE)
            .map(|i| (i as f64 / TABLE_SIZE as f64 * std::f64::consts::TAU).sin() as f32)
            .collect();
        // The wheels were never phase-aligned: start each one somewhere else,
        // but the same every time so renders are repeatable.
        let mut rng = Rng::new(0x0091_7E1E);
        let mut phase = [0u32; WHEELS];
        for p in &mut phase {
            *p = rng.next_u32();
        }
        let mut level = [1.0f32; WHEELS];
        let mut third = [0.0f32; WHEELS];
        for i in 0..WHEELS {
            // above C5 the pickups and filters take off up to about 4 dB
            if i > 48 {
                let t = (i - 48) as f32 / (WHEELS - 49) as f32;
                level[i] = 10f32.powf(-4.0 * t / 20.0);
            }
            // the lowest two octaves carry a little third harmonic (-26 dB at the bottom)
            if i < 24 {
                third[i] = 0.05 * (1.0 - i as f32 / 24.0);
            }
        }
        let mut wheels = Self {
            phase,
            inc: [0; WHEELS],
            level,
            third,
            table,
        };
        wheels.set_sample_rate(sample_rate);
        wheels
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        for (i, inc) in self.inc.iter_mut().enumerate() {
            let cycles = wheel_frequency(i) / f64::from(sample_rate);
            *inc = (cycles * 4_294_967_296.0) as u32;
        }
    }

    #[inline]
    fn sine(&self, phase: u32) -> f32 {
        let i = (phase >> FRAC_BITS) as usize;
        let frac = (phase & ((1 << FRAC_BITS) - 1)) as f32 * FRAC_SCALE;
        let a = self.table[i];
        a + (self.table[i + 1] - a) * frac
    }

    /// Advances every wheel by one sample and returns the sum of the wheels
    /// weighted by `weights`. Wheels with no weight are not computed, only
    /// turned.
    #[inline]
    pub fn render(&mut self, weights: &[f32; WHEELS]) -> f32 {
        let mut out = 0.0;
        for i in 0..WHEELS {
            let p = self.phase[i];
            self.phase[i] = p.wrapping_add(self.inc[i]);
            let w = weights[i];
            if w != 0.0 {
                let mut s = self.sine(p);
                let h = self.third[i];
                if h != 0.0 {
                    s += h * self.sine(p.wrapping_mul(3));
                }
                out += w * self.level[i] * s;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheels_cover_c1_to_f_sharp_8() {
        assert!((wheel_frequency(0) - 32.703).abs() < 0.01);
        assert!((wheel_frequency(WHEELS - 1) - 5919.9).abs() < 0.1);
    }

    #[test]
    fn pitches_fold_back_into_range() {
        assert_eq!(wheel_for_pitch(LOWEST_NOTE), 0);
        assert_eq!(wheel_for_pitch(LOWEST_NOTE - 1), 11);
        assert_eq!(wheel_for_pitch(LOWEST_NOTE + 91), 79);
        for p in -20..160 {
            assert!(wheel_for_pitch(p) < WHEELS);
        }
    }

    #[test]
    fn a_wheel_is_a_clean_sine_at_its_pitch() {
        let sr = 48_000.0;
        let mut wheels = Tonewheels::new(sr);
        let a4 = wheel_for_pitch(69);
        let mut w = [0.0; WHEELS];
        w[a4] = 1.0;
        let out: Vec<f32> = (0..48_000).map(|_| wheels.render(&w)).collect();
        // count upward zero crossings over one second
        let crossings = out.windows(2).filter(|p| p[0] < 0.0 && p[1] >= 0.0).count();
        assert!((439..=441).contains(&crossings), "{crossings}");
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.85 && peak <= 1.0, "{peak}");
    }
}
