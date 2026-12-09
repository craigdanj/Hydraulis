//! A drawbar: a bar pulled out of the panel from 0 (in) to 8 (all the way
//! out), with its step numbers on the shaft and a coloured handle.
//!
//! Drag the handle, click a number on the shaft to jump to it, scroll to
//! step, double-click to return to the default.

use super::controls::send;
use crug::paint::{alpha, mix, rrect_gradient, shade, soft_rect};
use ichos::gui::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use ichos::gui::midi_learn_menu;
use ichos::params::{IntParam, Param};

/// Width of one drawbar.
pub const WIDTH: f32 = 36.0;
/// Shaft length per step.
pub const STEP: f32 = 19.0;
const HANDLE: f32 = 42.0;
/// Room above the shaft for the panel edge it slides out of.
pub const TOP: f32 = 6.0;
pub const HEIGHT: f32 = TOP + 8.0 * STEP + HANDLE + 8.0;

/// The handle colours of a drawbar set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Sub-harmonics: 16' and 5⅓'.
    Brown,
    /// Octaves of the fundamental.
    White,
    /// The other harmonics.
    Black,
}

impl Family {
    pub fn of(index: usize) -> Self {
        match index {
            0 | 1 => Family::Brown,
            4 | 6 | 7 => Family::Black,
            _ => Family::White,
        }
    }
    fn colors(self) -> (Color32, Color32) {
        // (body, lettering)
        match self {
            Family::Brown => (
                Color32::from_rgb(118, 58, 32),
                Color32::from_rgb(245, 232, 214),
            ),
            Family::White => (
                Color32::from_rgb(238, 232, 220),
                Color32::from_rgb(40, 34, 30),
            ),
            Family::Black => (
                Color32::from_rgb(30, 28, 28),
                Color32::from_rgb(240, 236, 228),
            ),
        }
    }
}

pub struct Drawbar<'a> {
    param: &'a IntParam,
    footage: &'a str,
    family: Family,
    disabled: Option<&'a str>,
}

impl<'a> Drawbar<'a> {
    pub fn new(param: &'a IntParam, footage: &'a str, family: Family) -> Self {
        Self {
            param,
            footage,
            family,
            disabled: None,
        }
    }

    /// Draw it dimmed, with `why` as its tooltip, while it has no effect.
    pub fn inactive(mut self, why: Option<&'a str>) -> Self {
        self.disabled = why;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let (rect, mut response) =
            ui.allocate_exact_size(Vec2::new(WIDTH, HEIGHT), Sense::click_and_drag());
        let param = self.param;
        let current = param.value() as f32;
        let top = rect.top() + TOP;
        let id = response.id;

        // where the user is taking it
        let mut target = current;
        if response.double_clicked() {
            target = param.plain_of(param.default_normalized());
        } else if response.drag_started() {
            ui.data_mut(|d| d.insert_temp(id.with("grab"), current));
        } else if response.dragged() {
            if let Some(start) = ui.data(|d| d.get_temp::<f32>(id.with("grab"))) {
                let dy = response.total_drag_delta().map_or(0.0, |d| d.y);
                target = (start + dy / STEP).round();
            }
        } else if response.clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            // a click on the shaft picks the number under the pointer
            let at = ((p.y - top) / STEP).ceil();
            if p.y < top + current * STEP {
                target = at;
            }
        }
        if response.hovered() {
            // scrolling moves one step per notch; trackpads add up their
            // small movements until they make a step
            let key = id.with("scroll");
            let acc = ui.data(|d| d.get_temp::<f32>(key).unwrap_or(0.0))
                + ui.input(|i| i.smooth_scroll_delta.y);
            let step = (acc / 24.0).trunc();
            ui.data_mut(|d| d.insert_temp(key, acc - step * 24.0));
            if step != 0.0 {
                // scrolling down pulls the bar out, like dragging down
                target = current - step;
            }
            ui.ctx().set_cursor_icon(if response.dragged() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::ResizeVertical
            });
        }
        let target = target.clamp(0.0, 8.0);
        if target != current {
            response.mark_changed();
        }
        let normalized = target / 8.0;
        send(ui, &response, param, normalized);
        let shown = target;

        if ui.is_rect_visible(rect) {
            let theme = crug::theme(ui.ctx());
            let pal = &theme.palette;
            let p = ui.painter();
            let dim = if self.disabled.is_some() { 0.45 } else { 1.0 };
            let x0 = rect.center().x - WIDTH * 0.5 + 6.0;
            let x1 = rect.center().x + WIDTH * 0.5 - 6.0;

            // the slot in the panel
            let slot = Rect::from_min_max(
                Pos2::new(x0 - 3.0, top - 5.0),
                Pos2::new(x1 + 3.0, top + 1.0),
            );
            p.rect_filled(slot, 2.0, Color32::from_black_alpha(200));

            // the shaft, numbered 1..8 down its length
            let len = shown * STEP;
            if len > 0.0 {
                let shaft =
                    Rect::from_min_max(Pos2::new(x0 + 3.0, top), Pos2::new(x1 - 3.0, top + len));
                soft_rect(
                    p,
                    shaft.translate(Vec2::new(2.0, 2.0)),
                    1.0,
                    alpha(pal.shadow, 0.5 * dim),
                    4.0,
                );
                let ivory = Color32::from_rgb(232, 226, 210);
                rrect_gradient(
                    p,
                    shaft,
                    1.0,
                    alpha(shade(ivory, 0.05), dim),
                    alpha(shade(ivory, -0.18), dim),
                );
                for n in 1..=(shown as i32) {
                    let y = top + n as f32 * STEP;
                    p.line_segment(
                        [Pos2::new(shaft.left(), y), Pos2::new(shaft.right(), y)],
                        Stroke::new(1.0, Color32::from_black_alpha((70.0 * dim) as u8)),
                    );
                    p.text(
                        Pos2::new(shaft.center().x, y - STEP * 0.5),
                        Align2::CENTER_CENTER,
                        n.to_string(),
                        FontId::proportional(11.0),
                        alpha(Color32::from_rgb(60, 44, 36), dim),
                    );
                }
            }

            // the handle
            let (body, ink) = self.family.colors();
            let h = Rect::from_min_size(
                Pos2::new(rect.left() + 1.0, top + len),
                Vec2::new(WIDTH - 2.0, HANDLE),
            );
            soft_rect(
                p,
                h.translate(Vec2::new(0.0, 4.0)),
                6.0,
                alpha(pal.shadow, 0.9 * dim),
                8.0,
            );
            let lit = if response.hovered() || response.dragged() {
                0.08
            } else {
                0.0
            };
            rrect_gradient(
                p,
                h,
                6.0,
                alpha(shade(body, 0.22 + lit), dim),
                alpha(shade(body, -0.25 + lit), dim),
            );
            // a rounded, glossy end
            let gloss =
                Rect::from_min_size(h.min + Vec2::new(4.0, 3.0), Vec2::new(h.width() - 8.0, 9.0));
            rrect_gradient(
                p,
                gloss,
                4.0,
                alpha(Color32::WHITE, 0.30 * dim),
                alpha(Color32::WHITE, 0.0),
            );
            p.rect_stroke(
                h,
                6.0,
                Stroke::new(1.0, alpha(mix(body, Color32::BLACK, 0.5), dim)),
                StrokeKind::Inside,
            );
            p.text(
                Pos2::new(h.center().x, h.bottom() - 13.0),
                Align2::CENTER_CENTER,
                self.footage,
                FontId::proportional(12.0),
                alpha(ink, dim),
            );
            // value tag above the handle while it moves
            if response.dragged() || response.hovered() {
                p.text(
                    Pos2::new(h.center().x, h.top() + 15.0),
                    Align2::CENTER_CENTER,
                    format!("{}", shown as i32),
                    FontId::proportional(13.0),
                    alpha(ink, 0.8 * dim),
                );
            }
        }
        let response = match self.disabled {
            Some(why) => response.on_hover_text(why),
            None => response.on_hover_text(format!("{} {}", param.name(), shown as i32)),
        };
        midi_learn_menu(ui, &response, param);
        response
    }
}

/// The panel edge the drawbars slide out of, drawn across a whole set.
pub fn paint_rail(ui: &Ui, left: f32, right: f32, top: f32) {
    let p = ui.painter();
    let rail = Rect::from_min_max(
        Pos2::new(left, top - 10.0),
        Pos2::new(right, top + TOP - 4.0),
    );
    let theme = crug::theme(ui.ctx());
    rrect_gradient(
        p,
        rail,
        3.0,
        shade(theme.palette.module, 0.25),
        shade(theme.palette.module, -0.2),
    );
    p.line_segment(
        [
            Pos2::new(left + 2.0, rail.bottom()),
            Pos2::new(right - 2.0, rail.bottom()),
        ],
        Stroke::new(1.0, egui::Color32::from_black_alpha(160)),
    );
}
