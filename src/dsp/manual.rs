//! The manual: keys, their busbar contacts, and the drawbars.
//!
//! Each key has nine contacts, one per drawbar footage. Closing a contact
//! connects a wheel to that drawbar's busbar; the drawbar sets the busbar's
//! level. The contacts on one key never close at quite the same instant and
//! they bounce, which is where the organ's key click comes from. It is
//! modelled here rather than added as a sample: every contact ramps from open
//! to closed (fast for a sharp click), after a small random delay, and may
//! bounce open and shut a few times on the way.
//!
//! Percussion is a decaying second or third harmonic of every held key. It
//! is single-triggered: it strikes only when a key goes down with no other
//! key held, so legato lines play without it and only detached notes get it.

use super::Rng;
use super::tonewheels::{WHEELS, wheel_for_pitch};

pub const DRAWBARS: usize = 9;
/// Pitch of each drawbar relative to the key, in semitones:
/// 16', 5⅓', 8', 4', 2⅔', 2', 1⅗', 1⅓', 1'.
pub const FOOTAGE_SEMITONES: [i32; DRAWBARS] = [-12, 7, 0, 12, 19, 24, 28, 31, 36];

/// Gain of a drawbar position 0..=8: about 3 dB a step, silent at 0.
pub fn drawbar_gain(position: f32) -> f32 {
    if position <= 0.0 {
        0.0
    } else if position < 1.0 {
        // between 0 and 1 (smoothing or automation), fade linearly to silence
        position * 10f32.powf(-21.0 / 20.0)
    } else {
        10f32.powf((position - 8.0) * 3.0 / 20.0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Contact {
    level: f32,
    target: f32,
    /// Samples until the next open/close.
    wait: u32,
    /// Toggles still to come (bounces).
    toggles: u8,
}

#[derive(Debug, Clone, Copy)]
struct Key {
    down: bool,
    contacts: [Contact; DRAWBARS],
    wheels: [usize; DRAWBARS],
}

impl Key {
    fn new(note: u8) -> Self {
        let mut wheels = [0; DRAWBARS];
        for (w, s) in wheels.iter_mut().zip(FOOTAGE_SEMITONES) {
            *w = wheel_for_pitch(i32::from(note) + s);
        }
        Self {
            down: false,
            contacts: [Contact::default(); DRAWBARS],
            wheels,
        }
    }

    fn is_sounding(&self) -> bool {
        self.contacts
            .iter()
            .any(|c| c.level > 0.0 || c.target > 0.0 || c.toggles > 0)
    }
}

/// How the contacts behave; set from the Click control.
#[derive(Debug, Clone, Copy)]
struct ClickShape {
    /// Per-sample ramp increment of a closing contact.
    rate: f32,
    /// Longest random delay before a contact first moves, in samples.
    spread: u32,
    /// Most bounces on the way to closed.
    bounces: u8,
}

/// Percussion settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Percussion {
    pub on: bool,
    /// Third harmonic (2⅔') instead of the second (4').
    pub third: bool,
    pub soft: bool,
    pub fast: bool,
}

impl Default for Percussion {
    fn default() -> Self {
        Self {
            on: false,
            third: true,
            soft: false,
            fast: true,
        }
    }
}

impl Percussion {
    fn semitones(self) -> i32 {
        if self.third { 19 } else { 12 }
    }
    fn level(self) -> f32 {
        if self.soft { 0.5 } else { 1.0 }
    }
    /// Time constant of the decay, seconds.
    fn tau(self) -> f32 {
        if self.fast { 0.12 } else { 0.55 }
    }
}

#[derive(Debug, Clone)]
pub struct Manual {
    keys: Vec<Key>,
    /// Keys that are down or still ringing out, in no particular order.
    active: Vec<u8>,
    sample_rate: f32,
    click: ClickShape,
    leakage: f32,
    rng: Rng,
    /// Smoothed busbar load, for the generator's sag under big chords.
    load: f32,
    load_coef: f32,
    /// The leakage floor fades in while playing and out once all is quiet.
    floor: f32,
    floor_coef: f32,
    held: usize,
    perc: Percussion,
    perc_env: f32,
    perc_decay: f32,
    /// Which wheel each key's percussion uses.
    perc_wheels: [usize; 128],
}

impl Default for Manual {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl Manual {
    pub fn new(sample_rate: f32) -> Self {
        let mut m = Self {
            keys: (0..128u8).map(Key::new).collect(),
            active: Vec::with_capacity(128),
            sample_rate,
            click: ClickShape {
                rate: 1.0,
                spread: 1,
                bounces: 0,
            },
            leakage: 0.0,
            rng: Rng::new(0xC11C),
            load: 0.0,
            load_coef: 0.0,
            floor: 0.0,
            floor_coef: 0.0,
            held: 0,
            perc: Percussion::default(),
            perc_env: 0.0,
            perc_decay: 1.0,
            perc_wheels: [0; 128],
        };
        m.set_percussion(Percussion::default());
        m.set_sample_rate(sample_rate);
        m.set_click(0.5);
        m
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.load_coef = 1.0 - (-1.0 / (0.005 * sample_rate)).exp();
        self.floor_coef = 1.0 - (-1.0 / (0.4 * sample_rate)).exp();
        self.perc_decay = (-1.0 / (self.perc.tau() * sample_rate)).exp();
    }

    pub fn set_percussion(&mut self, perc: Percussion) {
        for (n, w) in self.perc_wheels.iter_mut().enumerate() {
            *w = wheel_for_pitch(n as i32 + perc.semitones());
        }
        self.perc = perc;
        self.perc_decay = (-1.0 / (perc.tau() * self.sample_rate)).exp();
    }

    /// The percussion envelope, 0..=1 (for the panel's lamp).
    pub fn percussion_level(&self) -> f32 {
        if self.perc.on { self.perc_env } else { 0.0 }
    }

    /// Key click, 0..=1: from soft 5 ms contacts that close together to
    /// 50 µs contacts that scatter over 4 ms and bounce up to three times.
    pub fn set_click(&mut self, amount: f32) {
        let a = amount.clamp(0.0, 1.0);
        let ramp_s = 0.005 * (0.01f32).powf(a); // 5 ms .. 50 µs, exponentially
        self.click = ClickShape {
            rate: 1.0 / (ramp_s * self.sample_rate).max(1.0),
            spread: ((0.0003 + 0.0037 * a) * self.sample_rate) as u32,
            bounces: (a * 3.0).round() as u8,
        };
    }

    /// Crosstalk between neighbouring wheels and wires, 0..=1.
    pub fn set_leakage(&mut self, amount: f32) {
        self.leakage = amount.clamp(0.0, 1.0);
    }

    /// Number of keys held down.
    pub fn held(&self) -> usize {
        self.held
    }

    pub fn is_key_down(&self, note: u8) -> bool {
        self.keys.get(note as usize).is_some_and(|k| k.down)
    }

    /// Whether anything is still sounding.
    pub fn is_active(&self) -> bool {
        !self.active.is_empty() || self.floor * self.leakage > 1e-3
    }

    fn schedule(&mut self, note: u8, closing: bool) {
        let shape = self.click;
        let key = &mut self.keys[note as usize];
        for c in &mut key.contacts {
            let bounces = if shape.bounces == 0 {
                0
            } else {
                // opening contacts bounce less than closing ones
                let most = if closing {
                    shape.bounces
                } else {
                    shape.bounces / 2
                };
                (self.rng.next_u32() % (u32::from(most) + 1)) as u8
            };
            // an odd number of toggles ends in the new state
            let toggles = 1 + 2 * bounces;
            // a contact already on its way keeps its level and just turns round
            c.toggles = toggles;
            c.wait = 1 + self.rng.next_u32() % shape.spread.max(1);
            if !closing {
                // keep the current target until the first toggle flips it
                c.target = 1.0;
            } else {
                c.target = 0.0;
            }
        }
        if !self.active.contains(&note) {
            self.active.push(note);
        }
    }

    pub fn note_on(&mut self, note: u8) {
        let n = note as usize;
        if n >= self.keys.len() || self.keys[n].down {
            return;
        }
        self.keys[n].down = true;
        if self.held == 0 {
            // single trigger: only a key pressed after all were let go strikes
            self.perc_env = 1.0;
        }
        self.held += 1;
        self.schedule(note, true);
    }

    pub fn note_off(&mut self, note: u8) {
        let n = note as usize;
        if n >= self.keys.len() || !self.keys[n].down {
            return;
        }
        self.keys[n].down = false;
        self.held -= 1;
        self.schedule(note, false);
    }

    pub fn all_notes_off(&mut self) {
        for n in 0..128u8 {
            self.note_off(n);
        }
    }

    /// Silences everything at once (transport reset).
    pub fn reset(&mut self) {
        for k in &mut self.keys {
            k.down = false;
            k.contacts = [Contact::default(); DRAWBARS];
        }
        self.active.clear();
        self.held = 0;
        self.load = 0.0;
        self.floor = 0.0;
        self.perc_env = 0.0;
    }

    /// Steps every contact by one sample and adds each wheel's weight to
    /// `weights` (which the caller clears). `drawbars` are the busbar gains.
    /// Returns the gain the generator's sag leaves for this sample.
    #[inline]
    pub fn tick(&mut self, drawbars: &[f32; DRAWBARS], weights: &mut [f32; WHEELS]) -> f32 {
        let shape = self.click;
        let mut load = 0.0;
        let leak = self.leakage * 0.03;
        let perc = if self.perc.on {
            self.perc_env * self.perc.level()
        } else {
            0.0
        };
        self.perc_env *= self.perc_decay;
        let mut i = 0;
        while i < self.active.len() {
            let note = self.active[i] as usize;
            let key = &mut self.keys[note];
            for (f, c) in key.contacts.iter_mut().enumerate() {
                if c.toggles > 0 {
                    c.wait -= 1;
                    if c.wait == 0 {
                        c.target = 1.0 - c.target;
                        c.toggles -= 1;
                        if c.toggles > 0 {
                            // bounces are short: 0.1 .. 0.6 ms apart
                            let lo = (0.0001 * self.sample_rate) as u32 + 1;
                            let span = (0.0005 * self.sample_rate) as u32 + 1;
                            c.wait = lo + self.rng.next_u32() % span;
                        }
                    }
                }
                if c.level < c.target {
                    c.level = (c.level + shape.rate).min(c.target);
                } else if c.level > c.target {
                    c.level = (c.level - shape.rate).max(c.target);
                }
                if c.level > 0.0 {
                    let g = c.level * drawbars[f];
                    let w = key.wheels[f];
                    weights[w] += g;
                    load += g;
                    if leak > 0.0 {
                        // crosstalk into the wheels an octave either side
                        if w >= 12 {
                            weights[w - 12] += g * leak;
                        }
                        if w + 12 < WHEELS {
                            weights[w + 12] += g * leak;
                        }
                    }
                }
            }
            if perc > 1e-5 {
                // keyed through the same contacts as the 8'
                weights[self.perc_wheels[note]] += perc * key.contacts[2].level;
            }
            if key.is_sounding() || key.down {
                i += 1;
            } else {
                self.active.swap_remove(i);
            }
        }
        // a faint floor of every wheel, present while the organ is played
        let playing = if self.active.is_empty() { 0.0 } else { 1.0 };
        self.floor += (playing - self.floor) * self.floor_coef;
        let floor = self.floor * self.leakage * 0.0008;
        if floor > 1e-7 {
            for w in weights.iter_mut() {
                *w += floor;
            }
        }
        // the generator sags a little under heavy registrations
        self.load += (load - self.load) * self.load_coef;
        1.0 / (1.0 + 0.012 * self.load).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut Manual, frames: usize, bars: &[f32; DRAWBARS]) -> [f32; WHEELS] {
        let mut w = [0.0; WHEELS];
        for _ in 0..frames {
            w = [0.0; WHEELS];
            m.tick(bars, &mut w);
        }
        w
    }

    #[test]
    fn drawbar_steps_are_three_db() {
        assert_eq!(drawbar_gain(0.0), 0.0);
        assert!((drawbar_gain(8.0) - 1.0).abs() < 1e-6);
        let r = drawbar_gain(7.0) / drawbar_gain(8.0);
        assert!((20.0 * r.log10() + 3.0).abs() < 1e-3);
    }

    #[test]
    fn a_key_connects_each_footage_to_its_wheel_and_releases() {
        let mut m = Manual::new(48_000.0);
        m.set_click(1.0);
        let mut bars = [0.0; DRAWBARS];
        bars[2] = 1.0; // 8' only
        m.note_on(60);
        let w = run(&mut m, 4_800, &bars);
        let c4 = wheel_for_pitch(60);
        assert!((w[c4] - 1.0).abs() < 1e-6, "{}", w[c4]);
        assert_eq!(w.iter().filter(|x| **x != 0.0).count(), 1);
        m.note_off(60);
        let w = run(&mut m, 4_800, &bars);
        assert!(w.iter().all(|x| *x == 0.0));
        assert!(!m.is_active());
    }

    #[test]
    fn percussion_strikes_once_per_detached_phrase() {
        let mut m = Manual::new(48_000.0);
        m.set_percussion(Percussion {
            on: true,
            ..Percussion::default()
        });
        let bars = [0.0; DRAWBARS];
        let third = wheel_for_pitch(60 + 19);
        m.note_on(60);
        let w = run(&mut m, 480, &bars);
        assert!(w[third] > 0.9, "{}", w[third]);
        // decays while held
        let w = run(&mut m, 48_000, &bars);
        assert!(w[third] < 0.001);
        // a legato note does not strike again
        m.note_on(64);
        let w = run(&mut m, 480, &bars);
        assert!(w[wheel_for_pitch(64 + 19)] < 0.001);
        // but a detached one does
        m.note_off(60);
        m.note_off(64);
        run(&mut m, 4_800, &bars);
        m.note_on(67);
        let w = run(&mut m, 480, &bars);
        assert!(w[wheel_for_pitch(67 + 19)] > 0.9);
    }

    #[test]
    fn shared_wheels_add_up() {
        // C4's 4' is C5's 8': both keys drive the same wheel
        let mut m = Manual::new(48_000.0);
        let mut bars = [0.0; DRAWBARS];
        bars[2] = 1.0;
        bars[3] = 0.5;
        m.note_on(60);
        m.note_on(72);
        let w = run(&mut m, 4_800, &bars);
        assert!((w[wheel_for_pitch(72)] - 1.5).abs() < 1e-6);
    }
}
