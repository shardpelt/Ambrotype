// SPDX-License-Identifier: GPL-3.0-or-later
//! The post-crop vignette: its mask over the frame and its three styles
//! (the maths is in the module docs of `effects`).

use super::*;

// ---------------------------------------------------------------- vignette

/// Separable vignette mask: `d^p = col[x] + row[y]`, then a renormalised smoothstep on `d`.
#[derive(Debug, Clone, PartialEq)]
pub struct VignetteMask {
    pub col: Vec<f32>,
    pub row: Vec<f32>,
    /// Superellipse exponent (2 takes a `sqrt` fast path).
    pub p: f32,
    pub inner: f32,
    pub outer: f32,
    /// The transition starts before the centre (`inner < 0`): add the mirrored
    /// profile `S(−d)` so the mask is even in `d`, hence flat at the centre.
    pub mirrored: bool,
    /// Profile value at the centre (`2·S(0)` when mirrored, else 0) and
    /// `1 / (1 − base)`: the mask is `(profile − base)·norm`.
    pub base: f32,
    pub norm: f32,
    /// `d^p` at or below which the mask is exactly 0 (negative when nothing can be skipped).
    pub q_skip: f32,
}

impl VignetteMask {
    pub(super) fn new(w: usize, h: usize, v: &Vignette, k: &EffectsStrengths) -> VignetteMask {
        let roundness = (v.roundness / 100.0).clamp(-1.0, 1.0);
        let circle = roundness.max(0.0);
        let rect = (-roundness).max(0.0);
        let p = 2.0 * (k.vignette_rect_exponent.max(2.0) / 2.0).powf(rect);
        let (wf, hf) = (w as f64, h as f64);
        // Axis scales: 1 for the frame-aspect ellipse; for the circle, equal pixel
        // scales (sqrt(w/h), sqrt(h/w) in the normalised units).
        let ax = 1.0 + ((wf / hf).sqrt() - 1.0) * circle;
        let ay = 1.0 + ((hf / wf).sqrt() - 1.0) * circle;
        let corner = ax.powf(p) + ay.powf(p);
        // Pixel-centre distance from the centre line, normalised so the frame edge is 1.
        // Computed from integers so mirrored pixels get bit-identical values.
        let term = |i: usize, n: usize, a: f64| -> f32 {
            let u = (2.0 * i as f64 - (n as f64 - 1.0)).abs() / n as f64;
            ((u * a).powf(p) / corner) as f32
        };
        let col = (0..w).map(|x| term(x, w, ax)).collect();
        let row = (0..h).map(|y| term(y, h, ay)).collect();

        // One pixel along the diagonal, in units of `d`.
        let px = 1.0 / (0.5 * (wf * wf + hf * hf).sqrt());
        // The transition centre stays strictly outside the centre of the frame
        // (also for fitted constants), so the mirrored profile below stays monotonic,
        // and 1.5 px inside the corner, so the hard edge of Feather 0 (half a pixel
        // either side) never falls outside the frame and Feather only softens it.
        let mid = (k.vignette_midpoint_min
            + (k.vignette_midpoint_max - k.vignette_midpoint_min)
                * (v.midpoint / 100.0).clamp(0.0, 1.0))
        .min(1.0 - 1.5 * px)
        .max(0.01);
        // Half-width of the transition; at least half a pixel (along the diagonal).
        let half = (0.5 * k.vignette_feather_width.max(0.0) * (v.feather / 100.0).clamp(0.0, 1.0))
            .max(0.5 * px);
        let inner = (mid - half) as f32;
        let outer = (mid + half) as f32;
        // S(d) + S(−d) is even and, because the transition centre is > 0, rises
        // monotonically from 2·S(0) < 1 to 1 (at d = outer).
        let mirrored = inner < 0.0;
        let base = if mirrored {
            2.0 * smoothstep(inner, outer, 0.0)
        } else {
            0.0
        };
        let q_skip = if mirrored {
            -1.0
        } else {
            (inner as f64).powf(p) as f32
        };
        VignetteMask {
            col,
            row,
            p: p as f32,
            inner,
            outer,
            mirrored,
            base,
            norm: 1.0 / (1.0 - base),
            q_skip,
        }
    }

    /// Mask in 0..1 at pixel (x, y); exactly 0 at the centre.
    #[inline]
    pub(super) fn at(&self, x: usize, y: usize) -> f32 {
        let q = self.col[x] + self.row[y];
        if q <= self.q_skip {
            return 0.0;
        }
        let d = if self.p == 2.0 {
            q.sqrt()
        } else {
            q.powf(1.0 / self.p)
        };
        let mut s = smoothstep(self.inner, self.outer, d);
        if self.mirrored {
            s += smoothstep(self.inner, self.outer, -d);
        }
        ((s - self.base) * self.norm).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VignetteStyle {
    HighlightPriority,
    ColorPriority,
    PaintOverlay,
}

/// Per-pixel tone operation of the vignette, given the mask value.
#[derive(Debug, Clone, PartialEq)]
pub struct VignetteOp {
    pub style: VignetteStyle,
    /// Signed exposure change at mask 1, in stops (priority styles).
    pub stops: f32,
    /// Highlight protection `h` in 0..1 (priority styles).
    pub protect: f32,
    /// The blend styles: opacity at mask 1, target (0 black, 1 white) and gamma.
    pub opacity: f32,
    pub target: f32,
    pub gamma: f32,
    /// Highlight Priority's exponent `k` (`1 − (1 − opacity·mask)^k`).
    pub power: f32,
    pub lum: [f32; 3],
}

/// The vignette as numbers (for other backends): its mask over the full
/// frame and its tone operation.
#[derive(Debug, Clone, PartialEq)]
pub struct VignettePlan {
    pub mask: VignetteMask,
    pub op: VignetteOp,
}

/// [`apply_vignette_in`]'s numbers for a full frame of `full` pixels, or
/// `None` when it does nothing.
pub fn vignette_plan(
    p: &Vignette,
    k: &EffectsStrengths,
    full: (usize, usize),
) -> Option<VignettePlan> {
    let amount = (p.amount / 100.0).clamp(-1.0, 1.0);
    if amount == 0.0 || amount.is_nan() || full.0 == 0 || full.1 == 0 {
        return None;
    }
    Some(VignettePlan {
        mask: VignetteMask::new(full.0, full.1, p, k),
        op: VignetteOp::new(p, k, amount),
    })
}

impl VignetteOp {
    fn new(v: &Vignette, k: &EffectsStrengths, amount: f64) -> VignetteOp {
        let style = match v.style {
            2 => VignetteStyle::ColorPriority,
            3 => VignetteStyle::PaintOverlay,
            _ => VignetteStyle::HighlightPriority,
        };
        let (stops, protect) = if amount < 0.0 {
            let base = match style {
                VignetteStyle::ColorPriority => k.vignette_color_priority_protect,
                _ => k.vignette_highlight_priority_protect,
            };
            // `clamp` passes NaN through; a malformed slider value means 0.
            let hc = if v.highlights.is_nan() {
                0.0
            } else {
                (v.highlights / 100.0).clamp(0.0, 1.0)
            };
            let h = base + (k.vignette_highlight_contrast_protect - base) * hc;
            (amount * k.vignette_dark_stops, h)
        } else {
            (amount * k.vignette_light_stops, k.vignette_lighten_shoulder)
        };
        let (opacity, gamma, power) = match style {
            VignetteStyle::HighlightPriority => (
                amount.abs(),
                k.vignette_blend_gamma,
                if amount < 0.0 {
                    k.vignette_dark_power
                } else {
                    k.vignette_light_power
                },
            ),
            _ => (
                amount.abs() * k.vignette_paint_opacity,
                k.vignette_paint_gamma,
                1.0,
            ),
        };
        // Lightening is not held back: Lightroom's +100 corner is white throughout.
        let protect = if style == VignetteStyle::HighlightPriority && amount > 0.0 {
            0.0
        } else {
            protect
        };
        VignetteOp {
            style,
            stops: stops as f32,
            protect: if protect.is_nan() {
                0.0
            } else {
                protect.clamp(0.0, 1.0) as f32
            },
            opacity: opacity.clamp(0.0, 1.0) as f32,
            target: if amount < 0.0 { 0.0 } else { 1.0 },
            gamma: gamma.max(0.1) as f32,
            power: power.max(0.1) as f32,
            lum: luminance_weights(),
        }
    }

    #[inline]
    fn apply(&self, c: [f32; 3], m: f32) -> [f32; 3] {
        match self.style {
            VignetteStyle::PaintOverlay => {
                let a = self.opacity * m;
                if self.target == 0.0 {
                    // `(e·(1 − a))^γ = v·(1 − a)^γ`: one pow per pixel, and
                    // out-of-range values scale like everything else.
                    let g = (1.0 - a).powf(self.gamma);
                    c.map(|v| v * g)
                } else {
                    let inv = 1.0 / self.gamma;
                    c.map(|v| {
                        let e = signed_pow(v, inv);
                        signed_pow(e + (1.0 - e) * a, self.gamma)
                    })
                }
            }
            VignetteStyle::HighlightPriority => {
                let a = 1.0 - (1.0 - self.opacity * m).max(0.0).powf(self.power);
                let inv = 1.0 / self.gamma;
                c.map(|v| {
                    // Above white, lightening leaves a value where it is.
                    if self.target == 1.0 && v >= 1.0 {
                        return v;
                    }
                    let e = signed_pow(v, inv);
                    let ec = e.clamp(0.0, 1.0);
                    let a = a * (1.0 - self.protect * ec * ec);
                    signed_pow(e + (self.target - e) * a, self.gamma)
                })
            }
            VignetteStyle::ColorPriority => {
                let g = (self.stops * m).exp2();
                let y = self.lum[0] * c[0] + self.lum[1] * c[1] + self.lum[2] * c[2];
                let mut scale = if y > 1e-9 {
                    protected_exposure(y, g, self.protect) / y
                } else {
                    g
                };
                if scale > 1.0 {
                    // Never push a channel past 1 (or further past it): clipping one
                    // channel would shift the hue this style exists to keep.
                    let max = c[0].max(c[1]).max(c[2]);
                    if max > 0.0 {
                        scale = scale.min((1.0 / max).max(1.0));
                    }
                }
                c.map(|v| v * scale)
            }
        }
    }
}

/// `|v|^e` with the sign of `v` (an odd extension, so negative values stay continuous).
#[inline]
fn signed_pow(v: f32, e: f32) -> f32 {
    v.abs().powf(e).copysign(v)
}

/// Exposure gain `g` with highlight protection `h` in 0..1:
/// `v·g / (1 + (g − 1)·h·v)` on 0..1 (slope `g` at black; white pinned for `h = 1`),
/// continued linearly outside 0..1. Identity for `g = 1`; monotonic and continuous.
///
/// Above 1 the continuation uses the curve's slope at 1 (`g / den²`), limited
/// to at most 1 when darkening and at least 1 when lightening: with strong
/// protection that slope is `1/g`, which would push a channel above 1 the
/// wrong way (a darkening vignette brightening it). Below 0 it is the plain
/// gain `g`, so out-of-gamut negatives scale like everything else.
#[inline]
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

/// Post-crop vignette (see the module docs for the model). No-op at amount 0.
pub fn apply_vignette(img: &mut Image, p: &Vignette, k: &EffectsStrengths) {
    let tile = Tile::of(img);
    apply_vignette_in(img, p, k, &tile);
}

/// [`apply_vignette`] on a part (`tile`) of the output, placed in the full frame.
pub fn apply_vignette_in(img: &mut Image, p: &Vignette, k: &EffectsStrengths, tile: &Tile) {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return;
    }
    let Some(VignettePlan { mask, op }) = vignette_plan(p, k, (tile.full_width, tile.full_height))
    else {
        return;
    };
    img.rgb
        .par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.chunks_exact_mut(3).enumerate() {
                let m = mask.at(tile.x + x, tile.y + y);
                if m > 0.0 {
                    let out = op.apply([px[0], px[1], px[2]], m);
                    px.copy_from_slice(&out);
                }
            }
        });
}
