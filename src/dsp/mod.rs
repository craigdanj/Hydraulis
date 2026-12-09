//! The organ's sound: tonewheels → manual and drawbars → tone → output.

pub mod drive;
pub mod manual;
pub mod rotary;
pub mod scanner;
pub mod tonewheels;

use drive::Preamp;
use ichos::dsp::Reverb;
use manual::{DRAWBARS, Manual, Percussion, drawbar_gain};
use rotary::{Rotary, RotarySettings};
use scanner::{Scanner, VibratoMode};
use tonewheels::{Tonewheels, WHEELS};

/// A small, fast xorshift generator for contact timing. Deterministic, so a
/// render with the same notes is the same every time.
#[derive(Debug, Clone)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
}

/// One-pole smoothing towards a target, per sample.
#[derive(Debug, Clone, Copy, Default)]
pub struct Glide {
    pub value: f32,
    coef: f32,
}

impl Glide {
    pub fn set_time(&mut self, seconds: f32, sample_rate: f32) {
        self.coef = 1.0 - (-1.0 / (seconds * sample_rate).max(1.0)).exp();
    }
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        self.value += (target - self.value) * self.coef;
        self.value
    }
}

/// Settings the plugin reads from its parameters once per block.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Drawbar positions, 0..=8, 16' first.
    pub drawbars: [f32; DRAWBARS],
    pub click: f32,
    pub leakage: f32,
    pub percussion: Percussion,
    pub vibrato: VibratoMode,
    /// Treble roll-off of the preamp, Hz.
    pub tone_hz: f32,
    /// Preamp overdrive, 0..=1.
    pub drive: f32,
    pub rotary: RotarySettings,
    /// Room reverb, 0..=1.
    pub reverb: f32,
    /// Output gain (linear).
    pub volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            drawbars: [8.0, 8.0, 8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            click: 0.5,
            leakage: 0.3,
            percussion: Percussion::default(),
            vibrato: VibratoMode::C3,
            tone_hz: 8_000.0,
            drive: 0.0,
            rotary: RotarySettings::default(),
            reverb: 0.0,
            volume: 0.5,
        }
    }
}

/// Level of the summed busbars before the output stage.
const BUS_SCALE: f32 = 0.12;

#[derive(Debug, Clone)]
pub struct Engine {
    sample_rate: f32,
    wheels: Tonewheels,
    pub manual: Manual,
    pub scanner: Scanner,
    preamp: Preamp,
    pub rotary: Rotary,
    reverb: Reverb,
    /// Samples rendered since the manual fell silent, to let the room's
    /// tail ring out before reporting silence.
    quiet: usize,
    weights: [f32; WHEELS],
    settings: Settings,
    bars: [Glide; DRAWBARS],
    volume: Glide,
    /// Swell (expression) pedal, 0..=1.
    expression: f32,
    expression_glide: Glide,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let mut e = Self {
            sample_rate,
            wheels: Tonewheels::new(sample_rate),
            manual: Manual::new(sample_rate),
            scanner: Scanner::new(sample_rate),
            preamp: Preamp::new(sample_rate),
            rotary: Rotary::new(sample_rate),
            reverb: Reverb::default(),
            quiet: 0,
            weights: [0.0; WHEELS],
            settings: Settings::default(),
            bars: [Glide::default(); DRAWBARS],
            volume: Glide::default(),
            expression: 1.0,
            expression_glide: Glide::default(),
        };
        e.set_sample_rate(sample_rate);
        e.snap();
        e
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.wheels.set_sample_rate(sample_rate);
        self.manual.set_sample_rate(sample_rate);
        self.scanner.set_sample_rate(sample_rate);
        self.preamp.set_sample_rate(sample_rate);
        self.rotary.set_sample_rate(sample_rate);
        // allocates: prepare() runs off the audio thread
        self.reverb.prepare(sample_rate, 2);
        for b in &mut self.bars {
            b.set_time(0.012, sample_rate);
        }
        self.volume.set_time(0.02, sample_rate);
        self.expression_glide.set_time(0.015, sample_rate);
        let s = self.settings;
        self.apply(&s);
    }

    /// Takes new settings; continuous ones glide to them.
    pub fn apply(&mut self, s: &Settings) {
        self.settings = *s;
        self.manual.set_click(s.click);
        self.manual.set_leakage(s.leakage);
        self.manual.set_percussion(s.percussion);
        self.scanner.set_mode(s.vibrato);
        self.preamp.set_tone(s.tone_hz);
        self.preamp.set_drive(s.drive);
        self.rotary.set(s.rotary);
        // a small, warm room: the organ's natural habitat
        let _ = self
            .reverb
            .set(1.7, 0.5 * s.reverb.clamp(0.0, 1.0), 5_000.0, 14.0, 0.7, 0.3);
    }

    /// Busbar gains for the current drawbars. With percussion on, the 1'
    /// busbar carries the percussion instead, and at normal percussion volume
    /// the drawbars drop 3 dB to make room for it.
    fn bar_targets(&self) -> [f32; DRAWBARS] {
        let perc = self.settings.percussion;
        let trim = if perc.on && !perc.soft { 0.708 } else { 1.0 };
        let mut t = [0.0; DRAWBARS];
        for (t, p) in t.iter_mut().zip(self.settings.drawbars) {
            *t = drawbar_gain(p) * trim;
        }
        if perc.on {
            t[DRAWBARS - 1] = 0.0;
        }
        t
    }

    /// Jumps every gliding value to its target (start of playback).
    pub fn snap(&mut self) {
        let targets = self.bar_targets();
        for (g, t) in self.bars.iter_mut().zip(targets) {
            g.value = t;
        }
        self.volume.value = self.settings.volume;
        self.expression_glide.value = self.expression;
    }

    pub fn reset(&mut self) {
        self.manual.reset();
        self.scanner.reset();
        self.preamp.reset();
        self.rotary.reset();
        self.reverb.reset();
        self.quiet = usize::MAX;
        self.snap();
    }

    pub fn set_expression(&mut self, value: f32) {
        self.expression = value.clamp(0.0, 1.0);
    }

    pub fn is_active(&self) -> bool {
        // the reverb's tail is at most a few seconds
        self.manual.is_active() || self.quiet < 4 * self.sample_rate as usize
    }

    /// Renders `left.len()` frames into `left` and `right`.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.quiet = if self.manual.is_active() {
            0
        } else {
            self.quiet.saturating_add(left.len())
        };
        let targets = self.bar_targets();
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut bars = [0.0; DRAWBARS];
            for i in 0..DRAWBARS {
                bars[i] = self.bars[i].next(targets[i]);
            }
            self.weights = [0.0; WHEELS];
            let sag = self.manual.tick(&bars, &mut self.weights);
            let x = self.wheels.render(&self.weights) * sag * BUS_SCALE;
            let x = self.scanner.process(x);
            // the swell pedal sits before the valve, so it drives it harder
            // too; its taper is gentle at the bottom
            let swell = self.expression_glide.next(self.expression);
            let swell = swell * swell * (3.0 - 2.0 * swell) * 0.9 + 0.1 * swell;
            let y = self.preamp.process(x * swell);
            let (yl, yr) = self.rotary.process(y);
            let mut frame = [yl, yr];
            self.reverb.process_frame(&mut frame);
            let v = self.volume.next(self.settings.volume);
            *l = frame[0] * v;
            *r = frame[1] * v;
        }
    }
}
