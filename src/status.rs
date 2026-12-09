//! What the audio thread shows the panel: rotor positions, the percussion
//! lamp, held keys and output levels. Plain atomics, so neither side ever
//! waits for the other.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

#[derive(Debug, Default)]
struct AtomicF32(AtomicU32);

impl AtomicF32 {
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
}

#[derive(Debug, Default)]
pub struct Status {
    horn_angle: AtomicF32,
    drum_angle: AtomicF32,
    horn_speed: AtomicF32,
    drum_speed: AtomicF32,
    perc: AtomicF32,
    peak_l: AtomicF32,
    peak_r: AtomicF32,
    fast_override: AtomicBool,
    held: [AtomicU64; 2],
}

impl Status {
    pub fn set_rotors(&self, angles: (f32, f32), speeds: (f32, f32), fast_override: bool) {
        self.horn_angle.set(angles.0);
        self.drum_angle.set(angles.1);
        self.horn_speed.set(speeds.0);
        self.drum_speed.set(speeds.1);
        self.fast_override.store(fast_override, Relaxed);
    }

    /// Rotor angles in turns: (horn, drum).
    pub fn angles(&self) -> (f32, f32) {
        (self.horn_angle.get(), self.drum_angle.get())
    }

    /// Rotor speeds in turns per second: (horn, drum).
    pub fn speeds(&self) -> (f32, f32) {
        (self.horn_speed.get(), self.drum_speed.get())
    }

    /// Whether the mod wheel is holding the rotor on fast.
    pub fn fast_override(&self) -> bool {
        self.fast_override.load(Relaxed)
    }

    pub fn set_percussion(&self, level: f32) {
        self.perc.set(level);
    }

    pub fn percussion(&self) -> f32 {
        self.perc.get()
    }

    /// Records the block's peaks; the panel reads and decays them.
    pub fn set_peaks(&self, l: f32, r: f32) {
        self.peak_l.set(self.peak_l.get().max(l));
        self.peak_r.set(self.peak_r.get().max(r));
    }

    /// Peaks since the last call.
    pub fn take_peaks(&self) -> (f32, f32) {
        let p = (self.peak_l.get(), self.peak_r.get());
        self.peak_l.set(0.0);
        self.peak_r.set(0.0);
        p
    }

    pub fn set_held(&self, is_down: impl Fn(u8) -> bool) {
        for (word, bits) in self.held.iter().enumerate() {
            let mut v = 0u64;
            for b in 0..64 {
                if is_down((word * 64 + b) as u8) {
                    v |= 1 << b;
                }
            }
            bits.store(v, Relaxed);
        }
    }

    /// Notes held down, from any source.
    pub fn held(&self, into: &mut Vec<u8>) {
        into.clear();
        for (word, bits) in self.held.iter().enumerate() {
            let v = bits.load(Relaxed);
            for b in 0..64 {
                if v & (1 << b) != 0 {
                    into.push((word * 64 + b) as u8);
                }
            }
        }
    }
}
