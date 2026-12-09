//! A top-down view of the rotary speaker: the horn and the drum, turning at
//! the speeds the audio engine reports.

use crug::paint::{alpha, disc_gradient, shade, soft_circle};
use ichos::gui::egui::{Align2, Color32, FontId, Pos2, Response, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::TAU;

/// Draws both rotors. `angles` and `speeds` are in turns and turns/second.
pub fn rotors(
    ui: &mut Ui,
    angles: (f32, f32),
    speeds: (f32, f32),
    accent: Color32,
    size: Vec2,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let theme = crug::theme(ui.ctx());
    let pal = &theme.palette;
    let p = ui.painter();
    theme.skin.surface(
        p,
        &crug::skin::SurfaceLook {
            rect,
            radius: 10.0,
            kind: crug::skin::SurfaceKind::Well,
        },
        pal,
    );
    let r = (rect.height() * 0.5 - 16.0).min(rect.width() * 0.25 - 10.0);
    let horn_c = Pos2::new(rect.left() + rect.width() * 0.27, rect.center().y - 6.0);
    let drum_c = Pos2::new(rect.left() + rect.width() * 0.73, rect.center().y - 6.0);

    // horn: a flared bell on one side, a counterweight on the other
    disc_gradient(
        p,
        horn_c,
        r,
        shade(pal.screen, 0.18),
        shade(pal.screen, -0.1),
    );
    let a = angles.0 * TAU - TAU * 0.25;
    let dir = Vec2::new(a.cos(), a.sin());
    let side = Vec2::new(-dir.y, dir.x);
    let mouth = horn_c + dir * r * 0.92;
    let bell = vec![
        horn_c + side * 3.0,
        mouth + side * r * 0.34,
        mouth - side * r * 0.34,
        horn_c - side * 3.0,
    ];
    soft_circle(p, mouth, r * 0.4, alpha(accent, 0.25), r * 0.3);
    p.add(Shape::convex_polygon(
        bell,
        shade(accent, -0.15),
        Stroke::new(1.0, shade(accent, 0.3)),
    ));
    p.line_segment(
        [horn_c, horn_c - dir * r * 0.55],
        Stroke::new(4.0, shade(pal.knob, 0.3)),
    );
    p.circle_filled(horn_c - dir * r * 0.6, 4.0, shade(pal.knob, 0.4));
    p.circle_filled(horn_c, 4.5, shade(pal.knob, 0.6));

    // drum: a disc with a scoop cut into one side
    disc_gradient(
        p,
        drum_c,
        r,
        shade(pal.screen, 0.18),
        shade(pal.screen, -0.1),
    );
    let b = angles.1 * TAU - TAU * 0.25;
    disc_gradient(
        p,
        drum_c,
        r * 0.82,
        shade(pal.knob, 0.25),
        shade(pal.knob, -0.25),
    );
    let scoop: Vec<Pos2> = (0..=12)
        .map(|i| {
            let t = b - 0.55 + 1.1 * i as f32 / 12.0;
            drum_c + Vec2::new(t.cos(), t.sin()) * r * 0.8
        })
        .chain(std::iter::once(
            drum_c + Vec2::new(b.cos(), b.sin()) * r * 0.25,
        ))
        .collect();
    p.add(Shape::convex_polygon(
        scoop,
        alpha(accent, 0.55),
        Stroke::NONE,
    ));
    p.circle_filled(drum_c, 4.5, shade(pal.knob, 0.6));

    let font = FontId::proportional(10.0);
    for (c, name, speed) in [(horn_c, "HORN", speeds.0), (drum_c, "DRUM", speeds.1)] {
        let rpm = speed * 60.0;
        p.text(
            Pos2::new(c.x, rect.bottom() - 9.0),
            Align2::CENTER_CENTER,
            format!("{name}  {rpm:.0} rpm"),
            font.clone(),
            pal.text_dim,
        );
    }
    response
}
