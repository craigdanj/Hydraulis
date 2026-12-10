//! Hydraulis: a tonewheel drawbar organ.
//!
//! The same code runs as a desktop app (`src/main.rs`) and as a CLAP, VST3,
//! LV2 and AU plugin; Ichos provides the formats, audio and MIDI.

pub mod dsp;
pub mod icon;
pub mod params;
pub mod status;
pub mod ui;

use dsp::{Engine, Settings};
use ichos::prelude::*;
use ichos::{EventReceiver, EventSender, event_queue};
use params::OrganParams;
use status::Status;
use std::sync::Mutex;

/// MIDI controllers the organ answers to.
/// The mod wheel, pushed past halfway, switches the rotor to fast.
const CC_MOD_WHEEL: u8 = 1;
const CC_EXPRESSION: u8 = 11;
const CC_ALL_SOUND_OFF: u8 = 120;
const CC_ALL_NOTES_OFF: u8 = 123;

/// Presets that ship with the organ, embedded at compile time.
const FACTORY_PRESETS: [&str; 8] = [
    include_str!("../presets/jazz-trio.ichospreset"),
    include_str!("../presets/gospel-full.ichospreset"),
    include_str!("../presets/rock-drive.ichospreset"),
    include_str!("../presets/blues-shuffle.ichospreset"),
    include_str!("../presets/soft-ballad.ichospreset"),
    include_str!("../presets/flute-solo.ichospreset"),
    include_str!("../presets/bright-lead.ichospreset"),
    include_str!("../presets/theatre-tibia.ichospreset"),
];

/// The factory presets, parsed.
pub fn factory_presets() -> Vec<ichos::Preset> {
    FACTORY_PRESETS
        .iter()
        .map(|text| ichos::Preset::parse(text).expect("factory presets are valid"))
        .collect()
}

#[derive(Debug)]
pub struct Hydraulis {
    params: Arc<OrganParams>,
    engine: Engine,
    /// Notes from the on-screen keyboard. The GUI end is shared because hosts
    /// may close and reopen the editor; only the GUI thread locks it.
    keyboard_tx: Arc<Mutex<EventSender>>,
    keyboard_rx: EventReceiver,
    /// Rotor positions, levels and held keys for the panel.
    status: Arc<Status>,
}

impl Default for Hydraulis {
    fn default() -> Self {
        let (tx, rx) = event_queue(512);
        Self {
            params: Arc::new(OrganParams::default()),
            engine: Engine::new(48_000.0),
            keyboard_tx: Arc::new(Mutex::new(tx)),
            keyboard_rx: rx,
            status: Arc::new(Status::default()),
        }
    }
}

impl Hydraulis {
    fn settings(&self) -> Settings {
        let p = &*self.params;
        let mut drawbars = [0.0; 9];
        for (d, bar) in drawbars.iter_mut().zip(p.drawbars()) {
            *d = bar.value() as f32;
        }
        Settings {
            drawbars,
            click: p.click.value(),
            leakage: p.leakage.value(),
            percussion: dsp::manual::Percussion {
                on: p.perc.value(),
                third: p.perc_third.value(),
                soft: p.perc_soft.value(),
                fast: p.perc_fast.value(),
            },
            vibrato: p.vibrato.value(),
            tone_hz: p.tone.value(),
            drive: p.drive.value(),
            rotary: dsp::rotary::RotarySettings {
                on: p.rotary.value(),
                speed: p.rotor_speed.value(),
                width: p.rotary_width.value(),
                balance: p.rotary_balance.value(),
            },
            reverb: p.reverb.value(),
            volume: ichos::dsp::db_to_gain(p.volume.value()),
        }
    }

    fn handle(&mut self, kind: &EventKind) {
        match *kind {
            EventKind::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                self.engine.manual.note_on(key)
            }
            EventKind::NoteOn { key, .. } | EventKind::NoteOff { key, .. } => {
                self.engine.manual.note_off(key)
            }
            EventKind::ControlChange { cc, value, .. } => match cc {
                CC_MOD_WHEEL => self.engine.rotary.fast_override = value >= 0.5,
                CC_EXPRESSION => self.engine.set_expression(value),
                CC_ALL_SOUND_OFF => self.engine.manual.reset(),
                CC_ALL_NOTES_OFF => self.engine.manual.all_notes_off(),
                _ => {}
            },
            _ => {}
        }
    }
}

impl Plugin for Hydraulis {
    const INFO: PluginInfo = PluginInfo {
        name: "Hydraulis",
        vendor: "Hydraulis",
        id: "audio.hydraulis.organ",
        version: env!("CARGO_PKG_VERSION"),
        ..PluginInfo::instrument()
    };
    type Params = OrganParams;

    fn params(&self) -> Arc<OrganParams> {
        self.params.clone()
    }

    fn factory_presets() -> Vec<ichos::Preset> {
        factory_presets()
    }

    fn prepare(&mut self, config: &ProcessConfig) -> bool {
        self.engine.set_sample_rate(config.sample_rate as f32);
        true
    }

    fn reset(&mut self) {
        let s = self.settings();
        self.engine.apply(&s);
        self.engine.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer<'_, '_>,
        context: &mut ProcessContext<'_>,
    ) -> ProcessStatus {
        while let Some(kind) = self.keyboard_rx.try_recv() {
            self.handle(&kind);
        }
        let s = self.settings();
        self.engine.apply(&s);

        let frames = buffer.frames();
        let mut channels = buffer.channels_mut();
        let (Some(left), Some(right)) = (channels.next(), channels.next()) else {
            return ProcessStatus::Error("Hydraulis needs a stereo output");
        };
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        // render up to each event, then apply it: sample-accurate notes
        let mut start = 0;
        for event in context.events {
            let at = (event.time as usize).min(frames);
            if at > start {
                self.engine
                    .render(&mut left[start..at], &mut right[start..at]);
                start = at;
            }
            self.handle(&event.kind);
        }
        if start < frames {
            self.engine.render(&mut left[start..], &mut right[start..]);
        }
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        self.status.set_peaks(peak(left), peak(right));
        let rotary = &self.engine.rotary;
        self.status
            .set_rotors(rotary.angles(), rotary.speeds(), rotary.fast_override);
        self.status
            .set_percussion(self.engine.manual.percussion_level());
        let manual = &self.engine.manual;
        self.status.set_held(|n| manual.is_key_down(n));
        if self.engine.is_active() {
            ProcessStatus::Normal
        } else {
            ProcessStatus::Sleep
        }
    }

    fn editor(&mut self) -> Option<Box<dyn Editor>> {
        let library = ichos::PresetLibrary::new(&Self::INFO, Self::factory_presets());
        Some(ui::editor(ui::Panel::new(
            self.params.clone(),
            self.status.clone(),
            self.keyboard_tx.clone(),
            library,
        )))
    }
}

ichos::clap::export_clap!(Hydraulis);
ichos::vst3::export_vst3!(Hydraulis);
ichos::lv2::export_lv2!(Hydraulis);
