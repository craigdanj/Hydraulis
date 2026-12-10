//! The organ's front panel, built with crug.

pub mod controls;
pub mod drawbar;
pub mod rotor;

use crate::dsp::rotary::RotorSpeed;
use crate::params::{FOOTAGES, OrganParams};
use crate::status::Status;
use controls::{knob, knob_with, pill, segmented, switch};
use crug::prelude::*;
use drawbar::{Drawbar, Family};
use ichos::gui::egui::{self, Align2, Color32, FontId, Key, Pos2, Ui, Vec2};
use ichos::gui::{PresetBar, create_editor_with_icon, undo_buttons};
use ichos::prelude::*;
use ichos::{EventSender, PresetLibrary};
use std::sync::Mutex;

/// Window size: the panel plus the vintage skin's two 44 pt walnut cheeks.
pub const SIZE: (u32, u32) = (1060 + 88, 784);

/// Accent colours: warm valve amber, the rotor's green and the swell's blue.
const AMBER: Color32 = Color32::from_rgb(255, 170, 70);
const RED: Color32 = Color32::from_rgb(240, 90, 70);
const GREEN: Color32 = Color32::from_rgb(120, 210, 140);
const BLUE: Color32 = Color32::from_rgb(110, 170, 255);

/// Lowest and highest key on the panel's 61-note manual.
const LOW_KEY: u8 = 36;
const HIGH_KEY: u8 = 96;

/// The computer keys that play notes, a semitone apart from C.
const PLAY_KEYS: [Key; 17] = [
    Key::A,
    Key::W,
    Key::S,
    Key::E,
    Key::D,
    Key::F,
    Key::T,
    Key::G,
    Key::Y,
    Key::H,
    Key::U,
    Key::J,
    Key::K,
    Key::O,
    Key::L,
    Key::P,
    Key::Semicolon,
];

/// Everything the panel keeps between frames.
pub struct Panel {
    params: Arc<OrganParams>,
    status: Arc<Status>,
    tx: Arc<Mutex<EventSender>>,
    presets: PresetBar,
    /// Notes held anywhere (MIDI, mouse, computer keys), from the engine.
    held: Vec<u8>,
    /// Computer keys down, with the note each started.
    typing: Vec<(Key, u8)>,
    octave: i32,
    swell: f32,
    rotor_wheel: f32,
    meter: (f32, f32),
}

impl Panel {
    pub fn new(
        params: Arc<OrganParams>,
        status: Arc<Status>,
        tx: Arc<Mutex<EventSender>>,
        library: PresetLibrary,
    ) -> Self {
        Self {
            params,
            status,
            tx,
            presets: PresetBar::new(library),
            held: Vec::with_capacity(128),
            typing: Vec::new(),
            octave: 0,
            swell: 1.0,
            rotor_wheel: 0.0,
            meter: (0.0, 0.0),
        }
    }

    fn send(&self, kind: EventKind) {
        if let Ok(mut tx) = self.tx.lock() {
            tx.send(kind);
        }
    }

    fn note(&self, key: u8, on: bool) {
        self.send(if on {
            EventKind::NoteOn {
                channel: 0,
                key,
                velocity: 0.8,
                note_id: -1,
            }
        } else {
            EventKind::NoteOff {
                channel: 0,
                key,
                velocity: 0.0,
                note_id: -1,
            }
        });
    }

    /// Plays notes from the computer keyboard (A W S E D … ;), Z and X
    /// changing octave. Not while a text field has the keyboard.
    fn computer_keys(&mut self, ui: &Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let events = ui.input(|i| i.events.clone());
        for e in events {
            let egui::Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = e
            else {
                continue;
            };
            if repeat || modifiers.command || modifiers.ctrl || modifiers.alt {
                continue;
            }
            if pressed {
                match key {
                    Key::Z => self.octave = (self.octave - 1).max(-3),
                    Key::X => self.octave = (self.octave + 1).min(3),
                    _ => {
                        if let Some(i) = PLAY_KEYS.iter().position(|k| *k == key) {
                            let note = (60 + 12 * self.octave + i as i32).clamp(0, 127) as u8;
                            if !self.typing.iter().any(|(k, _)| *k == key) {
                                self.typing.push((key, note));
                                self.note(note, true);
                            }
                        }
                    }
                }
            } else if let Some(i) = self.typing.iter().position(|(k, _)| *k == key) {
                let (_, note) = self.typing.swap_remove(i);
                self.note(note, false);
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let theme = Theme::vintage();
        theme.apply_to_egui(ui.ctx());
        crug::set_theme(ui.ctx(), theme.clone());
        // the rotors keep moving: draw every frame while they turn
        let (horn, drum) = self.status.speeds();
        if horn > 0.01 || drum > 0.01 || !self.held.is_empty() {
            ui.ctx().request_repaint();
        }
        self.computer_keys(ui);
        self.status.held(&mut self.held);
        let peaks = self.status.take_peaks();
        let fall = 0.9;
        self.meter = (
            peaks.0.max(self.meter.0 * fall),
            peaks.1.max(self.meter.1 * fall),
        );

        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, theme.palette.background);
        ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);

        Chassis::new().margin(18).radius(26.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            self.header(ui);
            ui.horizontal_top(|ui| {
                self.drawbars(ui);
                ui.vertical(|ui| {
                    self.percussion(ui);
                    self.vibrato(ui);
                });
                self.output(ui);
            });
            ui.horizontal_top(|ui| {
                self.rotary(ui);
                self.preamp(ui);
            });
            self.keys(ui);
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(210.0, 30.0), egui::Sense::hover());
            let p = ui.painter();
            let font = FontId::proportional(24.0);
            p.text(
                r.left_center() + Vec2::new(2.0, 1.5),
                Align2::LEFT_CENTER,
                "HYDRAULIS",
                font.clone(),
                Color32::from_black_alpha(160),
            );
            p.text(
                r.left_center(),
                Align2::LEFT_CENTER,
                "HYDRAULIS",
                font,
                AMBER,
            );
            ui.label(
                egui::RichText::new("TONEWHEEL ORGAN")
                    .size(11.0)
                    .color(crug::theme(ui.ctx()).palette.text_dim),
            );
            ui.add_space(16.0);
            self.presets.show(ui, &*self.params, None);
            ui.add_space((ui.available_width() - 64.0).max(0.0));
            undo_buttons(ui, &*self.params);
        });
    }

    fn drawbars(&mut self, ui: &mut Ui) {
        let params = self.params.clone();
        let perc_on = params.perc.value();
        Module::new("DRAWBARS").show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // keep the module to the bars' width: centred text below would
            // otherwise take the whole row
            ui.set_max_width(9.0 * drawbar::WIDTH + 8.0 * 8.0);
            let top = ui.cursor().top() + drawbar::TOP;
            let left = ui.cursor().left() - 6.0;
            let right = left + 9.0 * drawbar::WIDTH + 8.0 * 8.0 + 12.0;
            drawbar::paint_rail(ui, left, right, top);
            ui.horizontal(|ui| {
                for (i, bar) in params.drawbars().into_iter().enumerate() {
                    let why = (i == 8 && perc_on)
                        .then_some("Percussion uses the 1' busbar while it is on");
                    Drawbar::new(bar, FOOTAGES[i], Family::of(i))
                        .inactive(why)
                        .show(ui);
                }
            });
            // the registration in the usual shorthand, e.g. 88 8000 000
            let digits: String = params
                .drawbars()
                .iter()
                .map(|b| b.value().to_string())
                .collect();
            let text = format!("{}  {}  {}", &digits[0..2], &digits[2..6], &digits[6..9]);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(text)
                        .monospace()
                        .size(13.0)
                        .color(AMBER),
                );
            });
        });
    }

    fn percussion(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let lamp = self.status.percussion();
        Module::new("PERCUSSION")
            .header(|ui| {
                ui.add(Led::new(lamp.sqrt()).color(RED));
            })
            .show(ui, |ui| {
                let size = Vec2::new(78.0, 30.0);
                ui.horizontal(|ui| {
                    pill(ui, &p.perc, "ON", RED, size);
                    pill(ui, &p.perc_soft, "SOFT", RED, size);
                    pill(ui, &p.perc_fast, "FAST", RED, size);
                    pill(ui, &p.perc_third, "THIRD", RED, size);
                });
            });
    }

    fn vibrato(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("VIBRATO & CHORUS").show(ui, |ui| {
            segmented(
                ui,
                &p.vibrato,
                &["OFF", "V1", "V2", "V3", "C1", "C2", "C3"],
                BLUE,
                46.0,
            );
            ui.label(
                egui::RichText::new("V: pitch vibrato    C: vibrato mixed with the dry organ")
                    .size(10.5)
                    .color(crug::theme(ui.ctx()).palette.text_dim),
            );
        });
    }

    fn preamp(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("PREAMP").show(ui, |ui| {
            ui.horizontal(|ui| {
                knob(ui, &p.click, "CLICK", AMBER, false);
                knob(ui, &p.leakage, "LEAKAGE", AMBER, false);
                knob(ui, &p.tone, "TONE", AMBER, true);
                knob(ui, &p.drive, "DRIVE", RED, false);
            });
            ui.label(
                egui::RichText::new(
                    "Click and leakage shape the tonewheels;\ntone and drive the valve preamp",
                )
                .size(10.5)
                .color(crug::theme(ui.ctx()).palette.text_dim),
            );
        });
    }

    fn rotary(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let status = self.status.clone();
        Module::new("ROTARY SPEAKER")
            .header(|ui| {
                switch(ui, &p.rotary, GREEN);
            })
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    rotor::rotors(
                        ui,
                        status.angles(),
                        status.speeds(),
                        GREEN,
                        Vec2::new(330.0, 112.0),
                    );
                    ui.vertical(|ui| {
                        segmented(ui, &p.rotor_speed, &["STOP", "SLOW", "FAST"], GREEN, 58.0);
                        if status.fast_override() && p.rotor_speed.value() != RotorSpeed::Fast {
                            ui.label(
                                egui::RichText::new("FAST (mod wheel)")
                                    .size(10.5)
                                    .color(GREEN),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("Mod wheel up: fast")
                                    .size(10.5)
                                    .color(crug::theme(ui.ctx()).palette.text_dim),
                            );
                        }
                        ui.horizontal(|ui| {
                            knob(ui, &p.rotary_width, "WIDTH", GREEN, false);
                            let balance = |v: f32| {
                                if v.abs() < 0.02 {
                                    "EVEN".to_string()
                                } else if v > 0.0 {
                                    format!("HORN {:.0}%", v * 100.0)
                                } else {
                                    format!("DRUM {:.0}%", -v * 100.0)
                                }
                            };
                            knob_with(
                                ui,
                                &p.rotary_balance,
                                "HORN/DRUM",
                                GREEN,
                                false,
                                Some(&balance),
                            );
                        });
                    });
                });
            });
    }

    fn output(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let (l, r) = self.meter;
        Module::new("OUTPUT").show(ui, |ui| {
            ui.horizontal_top(|ui| {
                egui::Grid::new("output")
                    .spacing(Vec2::new(10.0, 8.0))
                    .show(ui, |ui| {
                        knob(ui, &p.reverb, "REVERB", BLUE, false);
                        ui.end_row();
                        knob(ui, &p.volume, "VOLUME", AMBER, false);
                        ui.end_row();
                    });
                let to_meter =
                    |x: f32| ((20.0 * x.max(1e-6).log10() + 48.0) / 54.0).clamp(0.0, 1.0);
                let h = Vec2::new(12.0, 150.0);
                ui.add(Meter::new(to_meter(l)).size(h).segments(20));
                ui.add(Meter::new(to_meter(r)).size(h).segments(20));
            });
        });
    }

    fn keys(&mut self, ui: &mut Ui) {
        Module::new("").margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let size = Vec2::new(28.0, 84.0);
                let before = self.swell;
                ui.add(Wheel::modulation(&mut self.swell).label("SWELL").size(size).accent(BLUE));
                if self.swell != before {
                    self.send(EventKind::ControlChange { channel: 0, cc: 11, value: self.swell });
                }
                let before = self.rotor_wheel;
                ui.add(Wheel::modulation(&mut self.rotor_wheel).label("ROTOR").size(size).accent(GREEN));
                if self.rotor_wheel != before {
                    self.send(EventKind::ControlChange { channel: 0, cc: 1, value: self.rotor_wheel });
                }
                let width = ui.available_width();
                let whites = (LOW_KEY..=HIGH_KEY).filter(|n| !crug::is_black(*n)).count() as f32;
                let (_, events) = Keyboard::new(LOW_KEY..=HIGH_KEY)
                    .held(&self.held)
                    .key_width((width / whites).floor())
                    .height(100.0)
                    .highlight_color(AMBER)
                    .show(ui);
                for e in events {
                    match e {
                        NoteEvent::On { note, .. } => self.note(note, true),
                        NoteEvent::Off { note } => self.note(note, false),
                    }
                }
            });
            let octave = if self.octave == 0 { String::new() } else { format!("  (octave {:+})", self.octave) };
            let hint = format!("Play with a MIDI keyboard, the mouse, or A W S E D F T G Y H U J K O L P ;  —  Z / X change octave{octave}");
            let p = ui.painter();
            let at = Pos2::new(ui.min_rect().center().x, ui.cursor().top() + 2.0);
            p.text(at, Align2::CENTER_TOP, hint, FontId::proportional(10.5), crug::theme(ui.ctx()).palette.text_dim);
            ui.add_space(14.0);
        });
    }
}

/// The editor: the panel in a window or a host's plugin view.
pub fn editor(panel: Panel) -> Box<dyn Editor> {
    let icon = egui::IconData { rgba: crate::icon::rgba(256), width: 256, height: 256 };
    create_editor_with_icon(SIZE, icon, panel, |ui, panel| panel.show(ui))
}
