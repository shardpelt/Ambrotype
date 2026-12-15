// SPDX-License-Identifier: GPL-3.0-or-later
//! Sharpening: a deconvolution of the encoded luminance with a soft limit and
//! an edge mask.
//!
//! Ours, not Adobe's: fitted on 2026-12-13 to Lightroom Classic 16's renders of
//! an edge chart, a noise chart and two raws at full size
//! (docs/lightroom-trial-plan.md, section 6, 12).

use super::*;
use crate::math::smoothstep;

/// Undoing a blur of `SharpenRadius` pixels multiplies each frequency by
/// exp(c · (1 − G)), G the blur's own response. c is Amount / 100 × (the first
/// number + the second × (Detail / 25) ^ the third) × Radius ^ [`RADIUS_POWER`].
const STRENGTH: [f64; 3] = [0.508, 1.368, 0.336];
const RADIUS_POWER: f64 = -0.835;
/// c stays at or below this: 55 times the finest detail.
const MAX_STRENGTH: f64 = 4.0;
/// Passes of the blur for c up to 1, up to 2, and above (at most
/// [`MAX_PASSES`]): the exponential as a polynomial.
const PASSES: [usize; 2] = [2, 3];
const MAX_PASSES: usize = 5;

/// How far (encoded) a pixel may brighten: the first number, or the second ×
/// its distance from white when that is less.
const BRIGHTEN: [f32; 2] = [0.159, 0.706];
/// How far it may darken: the first number, or the second × its distance from
/// the third.
const DARKEN: [f32; 3] = [0.173, 0.505, 0.107];
/// How sharply a change bends into those limits.
const KNEE: f32 = 1.591;
/// Below the first (encoded) tone, sharpening fades towards black with the
/// second as the power.
const SHADOWS: [f32; 2] = [0.266, 1.275];

/// A smaller change (encoded) is the arithmetic's own error on a flat area; it
/// is far below a 16-bit step.
const MIN_CHANGE: f32 = 1e-6;

/// Where the edge mask reaches 1 (encoded gradient per pixel): the first ×
/// Masking / 100, plus the second × its third power.
const MASK_EDGE: [f64; 3] = [0.0256, 0.094, 3.8];

/// Sharpening as numbers (for other backends): the blur `kernel`, what each
/// pass adds of the encoded luminance (`coefficients`, the last pass first;
/// see [`sharpen_plan`]), the luminance ratio cap, and the edge mask when
/// Masking is on. `limits` are [`BRIGHTEN`], [`DARKEN`], [`KNEE`], [`SHADOWS`].
#[derive(Debug, Clone, PartialEq)]
pub struct SharpenPlan {
    pub kernel: Vec<f32>,
    pub coefficients: Vec<f32>,
    pub limits: [f32; 8],
    pub max_ratio: f32,
    pub mask: Option<EdgeMaskPlan>,
}

/// The sharpening mask: smoothstep from 0 to `edge` of the gradient magnitude
/// of the luminance blurred by `blur`, then blurred by `smooth`.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeMaskPlan {
    pub blur: crate::filters::GaussianPlan,
    pub smooth: crate::filters::GaussianPlan,
    pub edge: f32,
}

impl Sharpening {
    /// The same sharpening on a copy of the photo whose pixels are `shrunk` of
    /// the photo's own across: its radius shrinks with the photo, at the same
    /// strength, so the copy looks as the full-size render does when shrunk.
    pub fn at_scale(self, shrunk: f32) -> Sharpening {
        let shrunk = f64::from(shrunk);
        if shrunk <= 1.0 {
            return self;
        }
        Sharpening {
            amount: self.amount.min(150.0) * shrunk.powf(RADIUS_POWER),
            radius: slider(self.radius, 1.0, 0.5, 3.0) / shrunk,
            ..self
        }
    }
}

/// A blur below this many pixels is none at all ([`gaussian_kernel`]).
const MIN_SIGMA: f64 = 0.3;

/// The strength c of [`STRENGTH`], 0 when sharpening does nothing.
fn strength(p: &Sharpening, k: &DetailStrengths) -> f64 {
    if !p.amount.is_finite() || p.amount <= 0.0 {
        return 0.0;
    }
    let radius = slider(p.radius, 1.0, 0.0, 3.0);
    if sigma(p, k) < MIN_SIGMA {
        return 0.0;
    }
    let detail = slider(p.detail, 25.0, 0.0, 100.0) / 25.0;
    let [base, gain, power] = STRENGTH;
    let c = p.amount.min(150.0) / 100.0
        * k.sharpen_gain.max(0.0)
        * (base + gain * detail.powf(power))
        * radius.powf(RADIUS_POWER);
    if c.is_finite() {
        c.min(MAX_STRENGTH)
    } else {
        0.0
    }
}

/// How many blurs a strength takes.
fn passes(c: f64) -> usize {
    match c {
        c if c <= 1.0 => PASSES[0],
        c if c <= 2.0 => PASSES[1],
        _ => MAX_PASSES,
    }
}

/// The polynomial a₁h + a₂h² + … of `n` terms nearest exp(c·h) − 1 over
/// 0..1, through Chebyshev's points: a₁ first.
fn exponential(c: f64, n: usize) -> Vec<f64> {
    let points: Vec<f64> = (0..n)
        .map(|i| 0.5 - 0.5 * ((2 * i + 1) as f64 * std::f64::consts::PI / (2 * n) as f64).cos())
        .collect();
    // Newton's divided differences of (exp(c·h) − 1) / h ...
    let mut d: Vec<f64> = points.iter().map(|&h| (c * h).exp_m1() / h).collect();
    for j in 1..n {
        for i in (j..n).rev() {
            d[i] = (d[i] - d[i - 1]) / (points[i] - points[i - j]);
        }
    }
    // ... expanded into powers of h.
    let mut a = vec![0.0; n];
    for i in (0..n).rev() {
        for j in (1..n).rev() {
            a[j] = a[j - 1] - points[i] * a[j];
        }
        a[0] = d[i] - points[i] * a[0];
    }
    a
}

/// The blur's sigma in pixels.
fn sigma(p: &Sharpening, k: &DetailStrengths) -> f64 {
    let radius = slider(p.radius, 1.0, 0.0, 3.0);
    (radius * k.sharpen_sigma_per_radius.max(0.0)).min(MAX_SHARPEN_SIGMA)
}

/// [`apply_sharpening`]'s numbers, or `None` when it does nothing.
///
/// With H(v) = v − blur(v) and L the encoded luminance, the change is
/// H(a₁L + H(a₂L + … H(aₙL))): `coefficients` is aₙ … a₁.
pub fn sharpen_plan(p: &Sharpening, k: &DetailStrengths) -> Option<SharpenPlan> {
    let c = strength(p, k);
    if c <= 0.0 {
        return None;
    }
    let masking = slider(p.masking, 0.0, 0.0, 100.0) / 100.0;
    let mut coefficients: Vec<f32> = exponential(c, passes(c))
        .into_iter()
        .map(|a| a as f32)
        .collect();
    coefficients.reverse();
    let ([b0, b1], [d0, d1, d2], [s0, s1]) = (BRIGHTEN, DARKEN, SHADOWS);
    Some(SharpenPlan {
        kernel: gaussian_kernel(sigma(p, k) as f32),
        coefficients,
        limits: [b0, b1, d0, d1, d2, KNEE, s0, s1],
        max_ratio: k.max_luminance_ratio.max(1.0) as f32,
        mask:
            (masking > 0.0).then(|| EdgeMaskPlan {
                blur: crate::filters::gaussian_plan(
                    k.mask_blur_sigma.clamp(0.0, MAX_BLUR_SIGMA) as f32
                ),
                smooth: crate::filters::gaussian_plan(
                    k.mask_smooth_sigma.clamp(0.0, MAX_BLUR_SIGMA) as f32,
                ),
                edge: (MASK_EDGE[0] * masking + MASK_EDGE[1] * masking.powf(MASK_EDGE[2])) as f32,
            }),
    })
}

/// How far (pixels) sharpening reaches.
pub fn sharpening_reach(p: &Sharpening, k: &DetailStrengths) -> usize {
    let c = strength(p, k);
    if c <= 0.0 {
        return 0;
    }
    let mask = if slider(p.masking, 0.0, 0.0, 100.0) > 0.0 {
        gaussian_reach(k.mask_blur_sigma.clamp(0.0, MAX_BLUR_SIGMA) as f32)
            + 1
            + gaussian_reach(k.mask_smooth_sigma.clamp(0.0, MAX_BLUR_SIGMA) as f32)
    } else {
        0
    };
    let blur = (3.0 * sigma(p, k)).ceil() as usize * passes(c);
    blur.max(mask) + 1
}

/// `x`, a change to the encoded luminance `l`, faded in the shadows and bent
/// into its limits.
pub(super) fn limited(x: f32, l: f32, limits: &[f32; 8]) -> f32 {
    let [up, up_slope, down, down_slope, floor, knee, shadow, power] = *limits;
    let x = if l < shadow {
        x * (l.max(0.0) / shadow).powf(power)
    } else {
        x
    };
    let limit = if x > 0.0 {
        up.min(up_slope * (1.0 - l))
    } else {
        down.min(down_slope * (l - floor))
    };
    if limit <= 0.0 {
        return 0.0;
    }
    x / (1.0 + (x.abs() / limit).powf(knee)).powf(1.0 / knee)
}

pub fn apply_sharpening(img: &mut Image, p: &Sharpening, k: &DetailStrengths) {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return;
    }
    let Some(plan) = sharpen_plan(p, k) else {
        return;
    };
    let t = transfer();
    let lw = luminance_weights();

    // 1. Encoded luminance, and its change before any limit.
    let mut l = encoded_luminance(img, 0.0);
    stand_in(&mut l, img);
    let mut change = high_pass(&l, w, h, &plan.kernel);
    let first = plan.coefficients[0];
    change.par_iter_mut().for_each(|v| *v *= first);
    for &a in &plan.coefficients[1..] {
        change
            .par_iter_mut()
            .zip(&l)
            .for_each(|(v, &l)| *v += a * l);
        change = high_pass(&change, w, h, &plan.kernel);
    }

    // 2. Edge mask (Masking > 0 only).
    let mask = plan.mask.as_ref().map(|m| edge_mask(&l, w, h, m));

    // 3. The limited change as a luminance ratio.
    img.rgb
        .par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.chunks_exact_mut(3).enumerate() {
                let i = y * w + x;
                let lv = l[i];
                let mut d = limited(change[i], lv, &plan.limits);
                if let Some(m) = &mask {
                    d *= m[i];
                }
                let y_old = dot(lw, &*px);
                if d.abs() < MIN_CHANGE || !y_old.is_finite() {
                    continue;
                }
                // Change in linear luminance through the same transfer both ways,
                // so tiny changes stay tiny (no round-trip error).
                let y_new = (y_old + t.decode(lv + d) - t.decode(lv)).max(y_old.min(0.0));
                set_luminance(px, y_old, y_new, plan.max_ratio);
            }
        });
}

/// Gives each non-finite pixel of `img` the mean level of its finite
/// neighbours, so no halo is drawn round it.
fn stand_in(l: &mut [f32], img: &Image) {
    let (w, h) = (img.width, img.height);
    let lw = luminance_weights();
    let finite = |i: usize| dot(lw, &img.rgb[i * 3..i * 3 + 3]).is_finite();
    let broken: Vec<usize> = (0..w * h).into_par_iter().filter(|i| !finite(*i)).collect();
    for i in broken {
        let (x, y) = (i % w, i / w);
        let (mut sum, mut n) = (0.0f32, 0.0f32);
        for v in y.saturating_sub(1)..(y + 2).min(h) {
            for u in x.saturating_sub(1)..(x + 2).min(w) {
                if finite(v * w + u) {
                    sum += l[v * w + u];
                    n += 1.0;
                }
            }
        }
        if n > 0.0 {
            l[i] = sum / n;
        }
    }
}

/// `v` less its blur by `kernel`.
fn high_pass(v: &[f32], w: usize, h: usize, kernel: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    let buffers = || (vec![0.0f32; w], vec![0.0f32; w + 2 * (kernel.len() / 2)]);
    out.par_chunks_mut(w)
        .enumerate()
        .for_each_init(buffers, |(tmp, pad), (y, row)| {
            convolve_row(v, w, h, y, kernel, tmp, pad, row);
            for (o, &v) in row.iter_mut().zip(&v[y * w..]) {
                *o = v - *o;
            }
        });
    out
}

/// Sharpening mask from encoded luminance: smoothstep of the gradient magnitude
/// of a lightly blurred copy up to an edge set by Masking, softened.
pub(super) fn edge_mask(l: &[f32], w: usize, h: usize, m: &EdgeMaskPlan) -> Vec<f32> {
    let blurred = gaussian_by(l, w, h, &m.blur);
    let mut raw = vec![0.0f32; w * h];
    raw.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
        let row = &blurred[y * w..(y + 1) * w];
        let up = &blurred[y.saturating_sub(1) * w..][..w];
        let down = &blurred[(y + 1).min(h - 1) * w..][..w];
        for (x, o) in out.iter_mut().enumerate() {
            let gx = 0.5 * (row[(x + 1).min(w - 1)] - row[x.saturating_sub(1)]);
            let gy = 0.5 * (down[x] - up[x]);
            *o = smoothstep(0.0, m.edge, (gx * gx + gy * gy).sqrt());
        }
    });
    gaussian_by(&raw, w, h, &m.smooth)
}
