// SPDX-License-Identifier: GPL-3.0-or-later
//! The post-crop vignette: its mask over the frame and its three styles
//! (the maths is in the module docs of `effects`).

use super::*;

/// Where Lightroom Classic 16's mask reaches each level of [`LEVELS`], as a
/// distance from the centre (0) to the corner (1). Read off the trial's flat
/// chart (session `11-detail-effects`, Amount −60, 2026-12-13); the default's
/// is the same on its +60 and on its Paint Overlay, to 0.01.
const LEVELS: [f64; 21] = [
    0.001, 0.002, 0.005, 0.01, 0.02, 0.04, 0.07, 0.1, 0.15, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8,
    0.87, 0.92, 0.96, 0.985, 0.995,
];
/// Midpoint 50, Feather 50.
const DEFAULT: [f64; 21] = [
    0.1902, 0.2203, 0.2674, 0.3094, 0.3582, 0.4147, 0.4668, 0.5033, 0.5483, 0.5827, 0.6348, 0.6745,
    0.7072, 0.7383, 0.7727, 0.8127, 0.8468, 0.8773, 0.9101, 0.9414, 0.9642,
];
/// Midpoint 0, Feather 50.
const MIDPOINT_0: [f64; 21] = [
    0.0330, 0.0469, 0.0747, 0.1061, 0.1486, 0.2023, 0.2527, 0.2881, 0.3318, 0.3655, 0.4180, 0.4596,
    0.4949, 0.5275, 0.5648, 0.6121, 0.6574, 0.7043, 0.7657, 0.8384, 0.8975,
];
/// Midpoint 100, Feather 50.
const MIDPOINT_100: [f64; 21] = [
    0.4894, 0.5290, 0.5854, 0.6321, 0.6841, 0.7451, 0.8050, 0.8475, 0.8912, 0.9148, 0.9392, 0.9522,
    0.9603, 0.9662, 0.9712, 0.9760, 0.9796, 0.9823, 0.9858, 0.9890, 0.9920,
];
/// Midpoint 50, Feather 100. (Feather 0 is a hard edge where the default's
/// mask is 0.5.)
const FEATHER_100: [f64; 21] = [
    0.2480, 0.2787, 0.3256, 0.3666, 0.4133, 0.4670, 0.5170, 0.5530, 0.5988, 0.6357, 0.6961, 0.7473,
    0.7932, 0.8358, 0.8759, 0.9129, 0.9366, 0.9527, 0.9660, 0.9764, 0.9827,
];
/// The least radius of the rounded rectangle's corners, in pixels.
const MIN_CORNER_PX: f64 = 16.0;
/// The level 0.5 in [`LEVELS`].
const HALF: usize = 12;

/// How much more saturated Color Priority may make a pixel it lightens (ours:
/// without a limit, the noise of a black corner becomes colour).
pub const LIGHTEN_CHROMA_LIMIT: f32 = 4.0;

// -------------------------------------------------------------------- mask

/// The vignette's mask: `table` over the distance `d = √(col[x] + row[y])`,
/// 0 at the centre and 1 at the corner.
#[derive(Debug, Clone, PartialEq)]
pub struct VignetteMask {
    pub col: Vec<f32>,
    pub row: Vec<f32>,
    pub table: Vec<f32>,
    /// What an older test still asks: the mask starts at the centre.
    #[cfg(test)]
    pub mirrored: bool,
}

impl VignetteMask {
    pub(super) fn new(w: usize, h: usize, v: &Vignette, k: &EffectsStrengths) -> VignetteMask {
        let roundness = (v.roundness / 100.0).clamp(-1.0, 1.0);
        let circle = roundness.max(0.0);
        let rect = (-roundness).max(0.0);
        let (wf, hf) = (w as f64, h as f64);
        // Axis scales: 1 for the frame-aspect ellipse; for the circle, equal pixel
        // scales (sqrt(w/h), sqrt(h/w) in the normalised units).
        let ax = 1.0 + ((wf / hf).sqrt() - 1.0) * circle;
        let ay = 1.0 + ((hf / wf).sqrt() - 1.0) * circle;
        let corner = ax * ax + ay * ay;
        // The rounded rectangle: the ellipse's two half axes shrink to corners
        // of one radius, and the middle between them has no vignette.
        // On a small picture the corners' own pixels must still reach the mask.
        let side = 0.5 * wf.min(hf);
        let radius = (k.vignette_corner_radius * side)
            .max(MIN_CORNER_PX)
            .min(side);
        // Pixel-centre distance from the centre line, normalised so the frame edge is 1.
        // Computed from integers so mirrored pixels get bit-identical values.
        let term = |i: usize, n: usize, a: f64| -> f32 {
            let half = 0.5 * n as f64;
            let u = (2.0 * i as f64 - (n as f64 - 1.0)).abs() / n as f64;
            let r = half + (radius - half) * rect;
            let t = (1.0 - (1.0 - u) * half / r).max(0.0);
            (t * t * a * a / corner) as f32
        };
        let col = (0..w).map(|x| term(x, w, ax)).collect();
        let row = (0..h).map(|y| term(y, h, ay)).collect();

        // One pixel along the diagonal, in units of `d`.
        let px = 1.0 / (0.5 * (wf * wf + hf * hf).sqrt());
        let nodes = mask_nodes(v.midpoint, v.feather, px);
        // Two steps per pixel keep Feather 0's edge one pixel wide.
        let size = ((2.0 / px) as usize).clamp(1024, 16384);
        VignetteMask {
            col,
            row,
            table: interpolate(&nodes, size),
            #[cfg(test)]
            mirrored: nodes[1].0 < 0.2,
        }
    }

    /// Mask in 0..1 at pixel (x, y); exactly 0 at the centre.
    #[cfg(test)]
    pub(super) fn at(&self, x: usize, y: usize) -> f32 {
        crate::local::lookup(&self.table, self.distance(x, y))
    }

    /// 0 at the centre, 1 at the corner.
    #[inline]
    fn distance(&self, x: usize, y: usize) -> f32 {
        (self.col[x] + self.row[y]).sqrt()
    }
}

/// The mask's rise as points (distance, mask), for pixels `px` apart.
/// Between the measured settings each level's distance moves in a line.
fn mask_nodes(midpoint: f64, feather: f64, px: f64) -> Vec<(f64, f64)> {
    let slider = |v: f64| {
        if v.is_nan() {
            50.0
        } else {
            v.clamp(0.0, 100.0)
        }
    };
    let (midpoint, feather) = (slider(midpoint), slider(feather));
    let at_midpoint = |i: usize| {
        let (to, t) = if midpoint < 50.0 {
            (MIDPOINT_0[i], 1.0 - midpoint / 50.0)
        } else {
            (MIDPOINT_100[i], midpoint / 50.0 - 1.0)
        };
        DEFAULT[i] + (to - DEFAULT[i]) * t
    };
    let edge = at_midpoint(HALF);
    // Narrower than Feather 50: towards the edge, but never under a pixel
    // (0.3 of the distance is about how wide the mask's rise is).
    let narrow = (feather / 50.0).min(1.0).max(px / 0.3).min(1.0);
    let wide = (feather / 50.0 - 1.0).max(0.0);
    // 1.5 px inside the corner, so a hard edge never falls outside the frame.
    let inside = ((1.0 - 1.5 * px) / edge).clamp(0.01, 1.0);
    let mut nodes = vec![(0.0, 0.0)];
    for (i, level) in LEVELS.iter().enumerate() {
        let d = at_midpoint(i);
        // What Feather 100 adds, less where Midpoint leaves less room.
        let room = ((1.0 - d) / (1.0 - DEFAULT[i])).min(1.0);
        let d = edge + (d - edge) * narrow + (FEATHER_100[i] - DEFAULT[i]) * wide * room;
        let last = nodes[nodes.len() - 1].0;
        nodes.push(((d * inside).max(last + 1e-9), *level));
    }
    let last = nodes[nodes.len() - 1].0;
    nodes.push((1.0f64.max(last + 1e-9), 1.0));
    nodes
}

/// A smooth rising curve through `nodes` (Fritsch and Carlson's monotone
/// cubic, flat at both ends) as `size` values over 0..1.
fn interpolate(nodes: &[(f64, f64)], size: usize) -> Vec<f32> {
    let slope = |i: usize| (nodes[i + 1].1 - nodes[i].1) / (nodes[i + 1].0 - nodes[i].0);
    let last = nodes.len() - 1;
    let tangent: Vec<f64> = (0..=last)
        .map(|i| {
            if i == 0 || i == last {
                return 0.0;
            }
            let (a, b) = (slope(i - 1), slope(i));
            // The weighted harmonic mean never overshoots.
            let (ha, hb) = (nodes[i].0 - nodes[i - 1].0, nodes[i + 1].0 - nodes[i].0);
            let (wa, wb) = (2.0 * hb + ha, hb + 2.0 * ha);
            (wa + wb) / (wa / a + wb / b)
        })
        .collect();
    let mut i = 0;
    (0..size)
        .map(|j| {
            let d = j as f64 / (size - 1) as f64;
            while i + 1 < last && d > nodes[i + 1].0 {
                i += 1;
            }
            let ((x0, y0), (x1, y1)) = (nodes[i], nodes[i + 1]);
            let h = x1 - x0;
            let t = ((d - x0) / h).clamp(0.0, 1.0);
            let (t2, t3) = (t * t, t * t * t);
            let y = y0 * (2.0 * t3 - 3.0 * t2 + 1.0)
                + y1 * (3.0 * t2 - 2.0 * t3)
                + h * (tangent[i] * (t3 - 2.0 * t2 + t) + tangent[i + 1] * (t3 - t2));
            y.clamp(0.0, 1.0) as f32
        })
        .collect()
}

// ------------------------------------------------------------------ styles

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VignetteStyle {
    HighlightPriority,
    ColorPriority,
    PaintOverlay,
}

/// What the vignette does to a pixel, given its place in [`VignettePlan::light`].
#[derive(Debug, Clone, PartialEq)]
pub struct VignetteOp {
    pub style: VignetteStyle,
    pub darken: bool,
    /// HighlightContrast 0..1 (the priority styles, darkening), and the level
    /// from which it keeps light.
    pub keep: f32,
    pub keep_from: f32,
    /// What lightening goes to: the sensor's white.
    pub white: f32,
    pub lum: [f32; 3],
}

/// The vignette as numbers (for other backends): its mask over the full
/// frame, what that does to the light, and to a pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct VignettePlan {
    pub mask: VignetteMask,
    /// Over the same distances as the mask's table. Darkening: the share of
    /// the light taken off. Lightening: how far a pixel goes to white.
    pub light: Vec<f32>,
    pub op: VignetteOp,
}

/// [`apply_vignette_in`]'s numbers for a full frame of `full` pixels, or
/// `None` when it does nothing.
pub fn vignette_plan(
    p: &Vignette,
    k: &EffectsStrengths,
    full: (usize, usize),
    white: f32,
) -> Option<VignettePlan> {
    let amount = (p.amount / 100.0).clamp(-1.0, 1.0);
    if amount == 0.0 || amount.is_nan() || full.0 == 0 || full.1 == 0 {
        return None;
    }
    let style = match p.style {
        2 => VignetteStyle::ColorPriority,
        3 => VignetteStyle::PaintOverlay,
        _ => VignetteStyle::HighlightPriority,
    };
    let mask = VignetteMask::new(full.0, full.1, p, k);
    let strength = |m: f32| light(style, amount, m as f64, k) as f32;
    // `clamp` passes NaN through; a malformed slider value means 0.
    let keep = if p.highlights.is_nan() || style == VignetteStyle::PaintOverlay {
        0.0
    } else {
        (p.highlights / 100.0).clamp(0.0, 1.0)
    };
    Some(VignettePlan {
        light: mask.table.iter().map(|m| strength(*m)).collect(),
        mask,
        op: VignetteOp {
            style,
            darken: amount < 0.0,
            keep: keep as f32,
            keep_from: k.vignette_keep_from as f32,
            white,
            lum: luminance_weights(),
        },
    })
}

/// The light taken off (darkening) or the share of the way to white
/// (lightening) at `amount` −1..1 where the mask is `m`. Lightroom mixes the
/// sRGB-encoded strengths: each is decoded first.
fn light(style: VignetteStyle, amount: f64, m: f64, k: &EffectsStrengths) -> f64 {
    let decode = |v: f64| srgb_decode(v.clamp(0.0, 1.0) as f32) as f64;
    let taken = match (amount < 0.0, style) {
        (false, _) => decode(amount) * decode(m),
        (true, VignetteStyle::PaintOverlay) => {
            (1.0 - decode(1.0 + amount)) * (1.0 - decode(1.0 - m))
        }
        (true, _) => {
            let q = k.vignette_dark_root.max(0.05);
            let x = 1.0 - (1.0 - m.powf(k.vignette_dark_mask_power)).powf(k.vignette_dark_power);
            1.0 - (1.0 - (1.0 - decode(1.0 + amount).powf(q)) * x).powf(1.0 / q)
        }
    };
    taken.clamp(0.0, 1.0)
}

impl VignetteOp {
    /// The share of the darkening that HighlightContrast gives back at `v`.
    #[inline]
    fn kept(&self, v: f32) -> f32 {
        self.keep * ((v - self.keep_from) / (1.0 - self.keep_from)).clamp(0.0, 1.0)
    }

    #[inline]
    pub(super) fn apply(&self, c: [f32; 3], light: f32) -> [f32; 3] {
        let colour = self.style == VignetteStyle::ColorPriority;
        let y = self.lum[0] * c[0] + self.lum[1] * c[1] + self.lum[2] * c[2];
        match (self.darken, colour) {
            (true, false) => c.map(|v| v * (1.0 - light * (1.0 - self.kept(v)))),
            (true, true) => {
                let scale = 1.0 - light * (1.0 - self.kept(y));
                c.map(|v| v * scale)
            }
            (false, false) => c.map(|v| v + (self.white - v).max(0.0) * light),
            (false, true) => {
                let to = y + (self.white - y).max(0.0) * light;
                // As much colour as light, while no channel passes white.
                let over = c[0].max(c[1]).max(c[2]) - y;
                let mut s = if y * LIGHTEN_CHROMA_LIMIT > to {
                    to / y
                } else {
                    LIGHTEN_CHROMA_LIMIT
                };
                if over > 1e-6 {
                    s = s.min((self.white - to).max(0.0) / over);
                }
                c.map(|v| (to + (v - y) * s).max(v))
            }
        }
    }
}

/// An older exposure curve with highlight protection, which only its tests
/// still use.
#[cfg(test)]
pub(super) fn protected_exposure(v: f32, g: f32, h: f32) -> f32 {
    let c = v.clamp(0.0, 1.0);
    // g > 0 and h <= 1 keep the denominator >= min(g, 1) > 0.
    let den = 1.0 + (g - 1.0) * h * c;
    let out = c * g / den;
    if v < 0.0 {
        out + v * g
    } else if v > 1.0 {
        let slope = g / (den * den);
        let slope = if g < 1.0 {
            slope.min(1.0)
        } else {
            slope.max(1.0)
        };
        out + (v - 1.0) * slope
    } else {
        out
    }
}

/// Post-crop vignette (see the module docs for the model) on an image whose
/// white is 1. No-op at amount 0.
pub fn apply_vignette(img: &mut Image, p: &Vignette, k: &EffectsStrengths) {
    let tile = Tile::of(img);
    apply_vignette_in(img, p, k, &tile, 1.0);
}

/// [`apply_vignette`] on a part (`tile`) of the output, placed in the full
/// frame, lightening towards `white`.
pub fn apply_vignette_in(
    img: &mut Image,
    p: &Vignette,
    k: &EffectsStrengths,
    tile: &Tile,
    white: f32,
) {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return;
    }
    let full = (tile.full_width, tile.full_height);
    let Some(VignettePlan { mask, light, op }) = vignette_plan(p, k, full, white) else {
        return;
    };
    img.rgb
        .par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.chunks_exact_mut(3).enumerate() {
                let d = mask.distance(tile.x + x, tile.y + y);
                let l = crate::local::lookup(&light, d);
                if l > 0.0 {
                    let out = op.apply([px[0], px[1], px[2]], l);
                    px.copy_from_slice(&out);
                }
            }
        });
}
