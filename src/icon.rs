//! The app icon (docs/logo/hydraulis-icon.svg), drawn in code so the window
//! and Dock can show it without an image decoder: a rank of brass organ pipes
//! rising out of amber water (the hydraulis was the ancient water organ), on
//! the vintage skin's gunmetal.

/// Pipe centre x, top y. Every pipe is [`PIPE_W`] wide with its mouth and
/// foot at the same height, like a real rank.
const PIPES: [(f32, f32); 5] = [(124.0, 150.0), (190.0, 112.0), (256.0, 76.0), (322.0, 112.0), (388.0, 150.0)];
const PIPE_W: f32 = 44.0;
const BODY_BOTTOM: f32 = 296.0;
const FOOT_BOTTOM: f32 = 366.0;
const FOOT_TIP: f32 = 6.0; // half-width where the foot meets the wind chest
const MOUTH: (f32, f32) = (280.0, 292.0); // top and bottom of the mouth slot
const LIP_H: f32 = 30.0; // height of the mitred upper lip above the mouth
/// The wind chest the pipes stand in: top, bottom, half-width.
const CHEST: (f32, f32, f32) = (362.0, 386.0, 168.0);
/// Waves: (baseline y, amplitude, phase, stroke width, colour, glow).
const WAVES: [(f32, f32, f32, f32, u32, f32); 2] = [(418.0, 8.0, 0.0, 12.0, 0xFF9600, 0.6), (450.0, 6.0, 42.0, 9.0, 0xC69F60, 0.25)];
const WAVELENGTH: f32 = 84.0;

/// The icon as `n`×`n` straight-alpha RGBA.
pub fn rgba(n: u32) -> Vec<u8> {
    let k = 512.0 / n as f32; // icon units per pixel
    let cov = |d: f32| (0.5 - d / k).clamp(0.0, 1.0);
    let hex = |c: u32| [(c >> 16) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32];
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0));
    let over = |c: &mut [f32; 3], col: [f32; 3], a: f32| *c = lerp(*c, col, a);
    let (brass_dark, brass, brass_hi) = (hex(0x5E4520), hex(0xC69F60), hex(0xF6E2B0));
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for py in 0..n {
        for px in 0..n {
            let (x, y) = ((px as f32 + 0.5) * k, (py as f32 + 0.5) * k);
            // rounded square, 16..496 with corner radius 108
            let (qx, qy) = ((x - 256.0).abs() - 132.0, (y - 256.0).abs() - 132.0);
            let sq = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 108.0;
            let mut c = lerp(hex(0x383B41), hex(0x17181A), (y - 16.0) / 480.0);
            // warm light from the water on the lower half
            let warm = (-((x - 256.0) / 210.0).powi(2) - ((y - 430.0) / 90.0).powi(2)).exp();
            over(&mut c, hex(0xFF9600), 0.16 * warm);
            over(&mut c, [255.0; 3], 0.10 * cov((sq + 1.5).abs() - 1.0));

            // water: sine strokes, fading out towards the sides
            for (y0, amp, phase, w, col, glow) in WAVES {
                let t = (x - 256.0 + phase) / WAVELENGTH * std::f32::consts::TAU;
                let slope = amp * std::f32::consts::TAU / WAVELENGTH * t.cos();
                let d = (y - (y0 + amp * t.sin())).abs() / (1.0 + slope * slope).sqrt() - w * 0.5;
                let fade = (1.0 - ((x - 256.0) / 196.0).powi(4)).clamp(0.0, 1.0);
                over(&mut c, hex(col), fade * glow * (-(d.max(0.0) / 12.0).powi(2)).exp() * (1.0 - cov(d)));
                over(&mut c, lerp(hex(col), [255.0, 236.0, 200.0], 0.25), fade * cov(d));
            }

            // wind chest: a walnut bar with a brass rail on top
            let (ct, cb, chw) = CHEST;
            let (qx, qy) = ((x - 256.0).abs() - (chw - 6.0), (y - (ct + cb) * 0.5).abs() - ((cb - ct) * 0.5 - 6.0));
            let chest = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 6.0;
            over(&mut c, [0.0; 3], 0.5 * (-((chest - 4.0).max(0.0) / 10.0).powi(2)).exp() * (1.0 - cov(chest)));
            let grain = 0.5 + 0.5 * ((y * 0.9 + (x * 0.05).sin() * 4.0).sin());
            let wood = lerp(lerp(hex(0x6B4430), hex(0x3E2418), (y - ct) / (cb - ct)), hex(0x2C190F), 0.25 * grain);
            over(&mut c, wood, cov(chest));
            over(&mut c, brass_hi, 0.55 * cov(chest) * cov(y - (ct + 2.5)));

            // pipes: shadow first, then the brass
            for (cx, top) in PIPES {
                let d = pipe(x - 6.0, y - 10.0, cx, top);
                over(&mut c, [0.0; 3], 0.45 * (-(d.max(0.0) / 10.0).powi(2)).exp() * (1.0 - cov(d)));
            }
            for (cx, top) in PIPES {
                let d = pipe(x, y, cx, top);
                let a = cov(d);
                if a <= 0.0 {
                    continue;
                }
                // a cylinder lit from the upper left: dark rims, bright stripe at 30%
                let half = if y > BODY_BOTTOM { foot_half(y) } else { PIPE_W * 0.5 };
                let u = ((x - cx) / half * 0.5 + 0.5).clamp(0.0, 1.0);
                let lit = (1.0 - ((u - 0.32) / 0.62).powi(2)).max(0.0);
                let mut col = lerp(brass_dark, brass, lit.sqrt());
                col = lerp(col, brass_hi, ((lit - 0.75) / 0.25).max(0.0) * 0.9);
                // darker towards the top, like the reference's polished brass
                col = lerp(col, brass_dark, 0.25 * ((BODY_BOTTOM - y) / 260.0).clamp(0.0, 1.0));
                // open top: a dark bore with a bright lip
                if y < top + 7.0 {
                    col = lerp(col, hex(0x2A1E0E), 0.7);
                } else if y < top + 10.0 {
                    col = lerp(col, brass_hi, 0.6);
                }
                // the flattened, mitred upper lip above the mouth
                let mouth_hw = PIPE_W * 0.3;
                let lip = (MOUTH.0 - y) - LIP_H * (1.0 - (x - cx).abs() / mouth_hw);
                if (x - cx).abs() < mouth_hw && y < MOUTH.0 && lip < 0.0 {
                    // flat face catches more light; its sloped edges sit in shade
                    let inside = (-lip / 6.0).clamp(0.0, 1.0);
                    col = lerp(col, brass_dark, 0.45 * (1.0 - inside));
                    col = lerp(col, lerp(brass, brass_hi, 0.5), 0.5 * inside);
                }
                // the mouth: a dark slot with a lit lower lip
                if (x - cx).abs() < mouth_hw && y > MOUTH.0 && y < MOUTH.1 {
                    let m = cov((x - cx).abs() - mouth_hw).min(cov(MOUTH.0 - y)).min(cov(y - MOUTH.1));
                    col = lerp(col, hex(0x1C140A), 0.92 * m);
                    if y > MOUTH.1 - 3.0 {
                        col = lerp(col, brass_hi, 0.7 * m);
                    }
                }
                // a band where body meets foot
                if (y - BODY_BOTTOM).abs() < 2.0 {
                    col = lerp(col, brass_dark, 0.6);
                }
                over(&mut c, col, a);
            }
            out.extend_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, (cov(sq) * 255.0) as u8]);
        }
    }
    out
}

/// Half-width of a pipe's conical foot at height `y`.
fn foot_half(y: f32) -> f32 {
    let t = ((y - BODY_BOTTOM) / (FOOT_BOTTOM - BODY_BOTTOM)).clamp(0.0, 1.0);
    PIPE_W * 0.5 + (FOOT_TIP - PIPE_W * 0.5) * t
}

/// Signed distance (approximately) to one pipe: a straight body with slightly
/// rounded top corners over a cone-shaped foot.
fn pipe(x: f32, y: f32, cx: f32, top: f32) -> f32 {
    let dx = (x - cx).abs();
    if y <= BODY_BOTTOM {
        let r = 5.0;
        let (qx, qy) = (dx - (PIPE_W * 0.5 - r), (top + r) - y);
        if qx > 0.0 && qy > 0.0 { qx.hypot(qy) - r } else { (dx - PIPE_W * 0.5).max(top - y) }
    } else {
        // the cone's side slopes, so scale the horizontal distance to its normal
        let slope = (PIPE_W * 0.5 - FOOT_TIP) / (FOOT_BOTTOM - BODY_BOTTOM);
        ((dx - foot_half(y)) / (1.0 + slope * slope).sqrt()).max(y - FOOT_BOTTOM)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn size_and_transparent_corners() {
        let px = super::rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0, "corner outside the rounded square");
        assert_eq!(px[(32 * 64 + 32) * 4 + 3], 255, "centre is opaque");
    }
}
