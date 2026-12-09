//! The rotary speaker: a spinning treble horn and bass drum, picked up by
//! two microphones.
//!
//! An 800 Hz crossover splits the organ. The treble goes to a horn on a
//! rotor; the bass to a drum with a scoop on a heavier rotor. For each
//! microphone, each rotor gives:
//!
//! * **Doppler**: the horn mouth moves towards and away from the microphone,
//!   so the path, and the delay, swings by about half a millisecond;
//! * **beaming**: the horn is loud and bright when it points at the
//!   microphone and dull and quiet when it points away;
//! * **a reflection** off the cabinet wall behind, half a turn out of step.
//!
//! The rotors have mass. The horn spins up in about a second and the drum
//! takes several, so switching between slow and fast sweeps through the
//! in-between speeds with the two rotors drifting in and out of step.

use super::Glide;
use std::f32::consts::TAU;

const SPEED_OF_SOUND: f32 = 343.0;
const HORN_RADIUS: f32 = 0.18;
const DRUM_RADIUS: f32 = 0.10;
const CROSSOVER_HZ: f32 = 800.0;
const LINE_SIZE: usize = 2048;
const MASK: usize = LINE_SIZE - 1;

/// The speed switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RotorSpeed {
    /// Brake: the rotors coast to a stop.
    Stop,
    #[default]
    Slow,
    Fast,
}

impl RotorSpeed {
    pub const ALL: [RotorSpeed; 3] = [RotorSpeed::Stop, RotorSpeed::Slow, RotorSpeed::Fast];
}

/// Rotary speaker settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotarySettings {
    pub on: bool,
    pub speed: RotorSpeed,
    /// Microphone spread, 0 (both at the front: mono) ..= 1 (opposite sides).
    pub width: f32,
    /// Horn against drum, -1 (drum only) ..= 1 (horn only).
    pub balance: f32,
}

impl Default for RotarySettings {
    fn default() -> Self {
        Self {
            on: true,
            speed: RotorSpeed::Slow,
            width: 0.8,
            balance: 0.0,
        }
    }
}

/// A rotor with inertia.
#[derive(Debug, Clone, Copy)]
struct Rotor {
    /// Turns, 0..1.
    angle: f32,
    /// Turns per second.
    speed: f32,
    slow: f32,
    fast: f32,
    up_coef: f32,
    down_coef: f32,
    up_tau: f32,
    down_tau: f32,
}

impl Rotor {
    fn new(slow: f32, fast: f32, up_tau: f32, down_tau: f32, angle: f32) -> Self {
        Self {
            angle,
            speed: slow,
            slow,
            fast,
            up_coef: 0.0,
            down_coef: 0.0,
            up_tau,
            down_tau,
        }
    }

    fn set_sample_rate(&mut self, sr: f32) {
        self.up_coef = 1.0 - (-1.0 / (self.up_tau * sr)).exp();
        self.down_coef = 1.0 - (-1.0 / (self.down_tau * sr)).exp();
    }

    fn target(&self, s: RotorSpeed) -> f32 {
        match s {
            RotorSpeed::Stop => 0.0,
            RotorSpeed::Slow => self.slow,
            RotorSpeed::Fast => self.fast,
        }
    }

    #[inline]
    fn step(&mut self, target: f32, sr: f32) {
        let coef = if target > self.speed {
            self.up_coef
        } else {
            self.down_coef
        };
        self.speed += (target - self.speed) * coef;
        if self.speed < 1e-4 && target == 0.0 {
            self.speed = 0.0;
        }
        self.angle += self.speed / sr;
        if self.angle >= 1.0 {
            self.angle -= 1.0;
        }
    }
}

/// Topology-preserving two-pole filter giving low- and high-pass at once.
#[derive(Debug, Clone, Copy, Default)]
struct Svf {
    g: f32,
    k: f32,
    s1: f32,
    s2: f32,
}

impl Svf {
    fn set(&mut self, hz: f32, q: f32, sr: f32) {
        self.g = (std::f32::consts::PI * hz / sr).tan();
        self.k = 1.0 / q;
    }
    /// Returns (low, high).
    #[inline]
    fn process(&mut self, x: f32) -> (f32, f32) {
        let hp = (x - (self.k + self.g) * self.s1 - self.s2) / (1.0 + self.g * (self.g + self.k));
        let v1 = self.g * hp;
        let bp = v1 + self.s1;
        self.s1 = bp + v1;
        let v2 = self.g * bp;
        let lp = v2 + self.s2;
        self.s2 = lp + v2;
        (lp, hp)
    }
}

/// Fourth-order Linkwitz-Riley crossover: two Butterworth sections per band,
/// whose outputs sum back to flat magnitude.
#[derive(Debug, Clone, Copy, Default)]
struct Crossover {
    lo: [Svf; 2],
    hi: [Svf; 2],
}

impl Crossover {
    fn set(&mut self, hz: f32, sr: f32) {
        for f in self.lo.iter_mut().chain(self.hi.iter_mut()) {
            f.set(hz, std::f32::consts::FRAC_1_SQRT_2, sr);
        }
    }
    #[inline]
    fn process(&mut self, x: f32) -> (f32, f32) {
        let (l1, _) = self.lo[0].process(x);
        let (low, _) = self.lo[1].process(l1);
        let (_, h1) = self.hi[0].process(x);
        let (_, high) = self.hi[1].process(h1);
        (low, high)
    }
    fn reset(&mut self) {
        for f in self.lo.iter_mut().chain(self.hi.iter_mut()) {
            f.s1 = 0.0;
            f.s2 = 0.0;
        }
    }
}

/// A delay line read with linear interpolation (the swings are small and
/// slow, so it is plenty here).
#[derive(Debug, Clone)]
struct Line {
    buf: Vec<f32>,
    write: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: vec![0.0; LINE_SIZE],
            write: 0,
        }
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.write = (self.write + 1) & MASK;
        self.buf[self.write] = x;
    }
    #[inline]
    fn read(&self, delay: f32) -> f32 {
        let d = delay.clamp(0.0, (LINE_SIZE - 2) as f32);
        let whole = d as usize;
        let frac = d - whole as f32;
        let a = self.buf[self.write.wrapping_sub(whole) & MASK];
        let b = self.buf[self.write.wrapping_sub(whole + 1) & MASK];
        a + (b - a) * frac
    }
}

/// One microphone's view of one rotor: its tone filter state.
#[derive(Debug, Clone, Copy, Default)]
struct Pickup {
    lp: f32,
}

#[derive(Debug, Clone)]
pub struct Rotary {
    sr: f32,
    settings: RotarySettings,
    /// Mod-wheel override: fast while held up.
    pub fast_override: bool,
    horn: Rotor,
    drum: Rotor,
    xover: Crossover,
    horn_line: Line,
    drum_line: Line,
    pickups: [Pickup; 4],
    mix: Glide,
    width: Glide,
    horn_gain: Glide,
    drum_gain: Glide,
}

impl Default for Rotary {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl Rotary {
    pub fn new(sample_rate: f32) -> Self {
        let mut r = Self {
            sr: sample_rate,
            settings: RotarySettings::default(),
            fast_override: false,
            // turns per second; spin-up and spin-down time constants
            horn: Rotor::new(0.80, 6.75, 0.32, 0.55, 0.0),
            drum: Rotor::new(0.67, 5.90, 1.80, 2.40, 0.37),
            xover: Crossover::default(),
            horn_line: Line::new(),
            drum_line: Line::new(),
            pickups: [Pickup::default(); 4],
            mix: Glide::default(),
            width: Glide::default(),
            horn_gain: Glide::default(),
            drum_gain: Glide::default(),
        };
        r.set_sample_rate(sample_rate);
        r.snap();
        r
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = sr;
        self.horn.set_sample_rate(sr);
        self.drum.set_sample_rate(sr);
        self.xover.set(CROSSOVER_HZ, sr);
        self.mix.set_time(0.05, sr);
        self.width.set_time(0.05, sr);
        self.horn_gain.set_time(0.05, sr);
        self.drum_gain.set_time(0.05, sr);
    }

    pub fn set(&mut self, s: RotarySettings) {
        self.settings = s;
    }

    fn targets(&self) -> (f32, f32, f32, f32) {
        let s = self.settings;
        let b = s.balance.clamp(-1.0, 1.0);
        (
            if s.on { 1.0 } else { 0.0 },
            s.width.clamp(0.0, 1.0),
            (1.0 + b).min(1.0),
            (1.0 - b).min(1.0),
        )
    }

    fn snap(&mut self) {
        let (m, w, h, d) = self.targets();
        self.mix.value = m;
        self.width.value = w;
        self.horn_gain.value = h;
        self.drum_gain.value = d;
    }

    pub fn reset(&mut self) {
        self.xover.reset();
        self.horn_line.buf.fill(0.0);
        self.drum_line.buf.fill(0.0);
        self.pickups = [Pickup::default(); 4];
        let speed = self.speed();
        self.horn.speed = self.horn.target(speed);
        self.drum.speed = self.drum.target(speed);
        self.snap();
    }

    /// The speed the rotors are heading for.
    pub fn speed(&self) -> RotorSpeed {
        if self.fast_override {
            RotorSpeed::Fast
        } else {
            self.settings.speed
        }
    }

    /// Rotor angles in turns (horn, drum), for the panel.
    pub fn angles(&self) -> (f32, f32) {
        (self.horn.angle, self.drum.angle)
    }

    /// Rotor speeds in turns per second (horn, drum).
    pub fn speeds(&self) -> (f32, f32) {
        (self.horn.speed, self.drum.speed)
    }

    /// One rotor heard by one microphone at `mic` radians.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn hear(
        line: &Line,
        pickup: &mut Pickup,
        angle: f32,
        mic: f32,
        radius_samples: f32,
        beam: f32,
        bright: (f32, f32),
        sr: f32,
    ) -> f32 {
        let rel = angle * TAU - mic;
        let facing = rel.cos();
        let toward = 0.5 + 0.5 * facing; // 1 pointing at the mic, 0 away
        // direct sound: path shortens as the mouth swings towards the mic
        let direct = line.read(1.0 + radius_samples * (1.0 - facing));
        // the back wall's reflection arrives later, half a turn out of step
        let reflected = line.read(1.0 + 2.6e-3 * sr + radius_samples * (1.0 + facing));
        let gain = (1.0 - beam) + beam * toward * toward.sqrt();
        let x = direct * gain + reflected * (0.32 * (1.0 - beam * toward));
        // treble beams hardest: the tone opens up as the horn comes round
        let hz = bright.0 + (bright.1 - bright.0) * toward;
        let w = TAU * hz / sr;
        pickup.lp += (x - pickup.lp) * (w / (1.0 + w));
        pickup.lp
    }

    /// Processes one mono sample into a stereo pair.
    #[inline]
    pub fn process(&mut self, x: f32) -> (f32, f32) {
        let speed = self.speed();
        let (tm, tw, th, td) = self.targets();
        let mix = self.mix.next(tm);
        let width = self.width.next(tw);
        let hg = self.horn_gain.next(th);
        let dg = self.drum_gain.next(td);
        self.horn.step(self.horn.target(speed), self.sr);
        self.drum.step(self.drum.target(speed), self.sr);
        if mix < 1e-4 {
            return (x, x);
        }
        let (low, high) = self.xover.process(x);
        self.horn_line.push(high);
        self.drum_line.push(low);

        let sr = self.sr;
        let mic = width * std::f32::consts::FRAC_PI_2;
        let horn_r = HORN_RADIUS / SPEED_OF_SOUND * sr;
        let drum_r = DRUM_RADIUS / SPEED_OF_SOUND * sr;
        let (ha, da) = (self.horn.angle, self.drum.angle);
        let [p0, p1, p2, p3] = &mut self.pickups;
        let hl = Self::hear(
            &self.horn_line,
            p0,
            ha,
            mic,
            horn_r,
            0.75,
            (2_500.0, 14_000.0),
            sr,
        );
        let hr = Self::hear(
            &self.horn_line,
            p1,
            ha,
            -mic,
            horn_r,
            0.75,
            (2_500.0, 14_000.0),
            sr,
        );
        let dl = Self::hear(
            &self.drum_line,
            p2,
            da,
            mic,
            drum_r,
            0.35,
            (600.0, 2_400.0),
            sr,
        );
        let dr = Self::hear(
            &self.drum_line,
            p3,
            da,
            -mic,
            drum_r,
            0.35,
            (600.0, 2_400.0),
            sr,
        );
        // the horn is the louder of the two through the cabinet
        let l = 1.15 * hl * hg + dl * dg;
        let r = 1.15 * hr * hg + dr * dg;
        (x + (l - x) * mix, x + (r - x) * mix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossover_sums_flat() {
        let sr = 48_000.0;
        let mut x = Crossover::default();
        x.set(CROSSOVER_HZ, sr);
        for f in [100.0, 800.0, 4_000.0] {
            x.reset();
            let mut peak = 0.0f32;
            for i in 0..48_000 {
                let (l, h) = x.process((TAU * f * i as f32 / sr).sin());
                if i > 24_000 {
                    peak = peak.max((l + h).abs());
                }
            }
            // LR4 bands sum to an all-pass: same level, shifted phase
            assert!((peak - 1.0).abs() < 0.02, "{f} Hz: {peak}");
        }
    }

    #[test]
    fn rotors_spin_up_horn_first() {
        let sr = 48_000.0;
        let mut r = Rotary::new(sr);
        r.set(RotarySettings {
            speed: RotorSpeed::Fast,
            ..RotarySettings::default()
        });
        for _ in 0..(sr as usize) {
            r.process(0.0);
        }
        let (horn, drum) = r.speeds();
        assert!(horn > 6.0, "{horn}");
        assert!(drum < 4.0, "{drum}");
        for _ in 0..(8 * sr as usize) {
            r.process(0.0);
        }
        assert!(r.speeds().1 > 5.5);
    }

    #[test]
    fn fast_rotor_modulates_a_steady_tone_in_stereo() {
        let sr = 48_000.0;
        let mut r = Rotary::new(sr);
        r.set(RotarySettings {
            speed: RotorSpeed::Fast,
            ..RotarySettings::default()
        });
        r.reset();
        let f = 3_000.0;
        let out: Vec<(f32, f32)> = (0..sr as usize)
            .map(|i| r.process((TAU * f * i as f32 / sr).sin()))
            .collect();
        // envelope of the left channel in 2 ms windows: it must swing
        let env: Vec<f32> = out[4_800..]
            .chunks(96)
            .map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.0.abs())))
            .collect();
        let (lo, hi) = env
            .iter()
            .fold((f32::MAX, 0.0f32), |(a, b), e| (a.min(*e), b.max(*e)));
        assert!(hi / lo > 2.0, "{lo} .. {hi}");
        // and the channels differ
        let diff: f32 = out.iter().map(|(l, r)| (l - r).abs()).sum::<f32>() / out.len() as f32;
        assert!(diff > 0.05, "{diff}");
    }

    #[test]
    fn off_is_a_clean_bypass() {
        let mut r = Rotary::new(48_000.0);
        r.set(RotarySettings {
            on: false,
            ..RotarySettings::default()
        });
        r.reset();
        assert_eq!(r.process(0.25), (0.25, 0.25));
    }
}
