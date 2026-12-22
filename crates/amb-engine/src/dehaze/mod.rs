// SPDX-License-Identifier: GPL-3.0-or-later
//! Dehaze: remove (positive) or add (negative) atmospheric haze.
//!
//! Interface contract (pipeline/ depends on it):
//! - runs on the scene-linear ProPhoto image, after Exposure and before the base look;
//! - `amount` is the Camera Raw slider value in -100..100; no-op at 0;
//! - values may exceed 1.0 (scene-linear); output stays finite and non-negative.
//!
//! The model is He, Sun & Tang's dark channel prior (CVPR 2009 / PAMI 2011) on
//! the scene-linear image, where haze is `I = J·t + A·(1 − t)` (scene radiance
//! `J`, transmission `t`, airlight `A`). Lightroom Classic 16 fits it: one
//! airlight per photo and one transmission per pixel explain its renders of
//! ten raws to 0.3–0.9 ΔE00 median at ±50, the transmission following the
//! patch minimum below (trial, 2026-12-13, docs/lightroom-trial-plan.md, section 6,
//! 16). Its exact map and airlight are its own; the constants here are fitted:
//!
//! 1. **Estimate at low resolution.** A box-downscaled copy (long side about
//!    [`DehazeStrengths::estimate_long_side`]) carries all the statistics.
//! 2. **Airlight.** Dark channel = per-pixel minimum over RGB, then minimum over
//!    a square patch whose radius is a fraction of the short side (so the
//!    result does not depend on resolution). `A` has the mean colour of the
//!    brightest [`DehazeStrengths::airlight_fraction`] dark-channel pixels, and
//!    the same luminance ([`DehazeStrengths::airlight_level`]) unless the haze is
//!    brighter: in Lightroom's renders it doesn't follow the haze's. The search runs on a copy whose channels are capped at a high quantile
//!    ([`DehazeStrengths::airlight_cap_quantile`]): scene-linear data is
//!    unbounded, and a small sun, lamp or sunlit wall must not pass for haze.
//! 3. **Haze map.** `d = patch-min(min_c(I_c / A_c))` in 0..1, refined with a
//!    guided filter steered by encoded luminance. Its linear coefficients are
//!    upsampled bilinearly and applied to the full-resolution guide (He & Sun's
//!    fast guided filter), so the map follows full-resolution edges and leaves
//!    no low-resolution halos.
//! 4. **Positive amounts** recover `J = A + (I − A) / t` with `t = 1 − ω·d`.
//!    Only the part of each channel below `A` is stretched; anything brighter
//!    passes unchanged, so highlights are never multiplied by `1 / t`. Instead
//!    of clipping negatives, `t` is raised per pixel just enough for the
//!    darkest channel to keep a part of its value that shrinks with the amount
//!    ([`DehazeStrengths::shadow_keep`]): one `t` for all three channels, so
//!    hues stay consistent where shadows get crushed.
//! 5. **Negative amounts** add haze where there is some: `J = A + (I − A)·t`
//!    with `t = 1 / (1 + (e^(fog_gain·|amount|) − 1)·d)`. Black stays black.
//!
//! Non-finite input values are treated as 0 so one bad pixel cannot poison the
//! frame-wide statistics. Every constant lives in [`DehazeStrengths`].

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::buffer::{Image, Tile, luminance_weights};

/// Tunable constants, fitted to Lightroom Classic 16's renders of ten raws at
/// ±10, ±25, ±50, ±75 and ±100 (2026-12-13).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DehazeStrengths {
    /// Long side, in pixels, of the downscaled copy the haze is estimated on.
    pub estimate_long_side: f64,
    /// Dark-channel patch radius as a fraction of the image's short side.
    pub patch_radius: f64,
    /// Fraction of the brightest dark-channel pixels averaged into the airlight.
    pub airlight_fraction: f64,
    /// Per-channel quantile (0..1) of the estimate that caps every pixel before
    /// the airlight search, so a bright object smaller than `1 − quantile` of
    /// the frame (sun, lamp, sunlit wall, specular) cannot pass for haze.
    pub airlight_cap_quantile: f64,
    /// Share of the measured airlight colour kept (0 = neutral grey of the same
    /// luminance, 1 = as measured).
    pub airlight_saturation: f64,
    /// The airlight's luminance (scene-linear), whatever the haze's...
    pub airlight_level: f64,
    /// ...unless the haze itself is brighter than that: then this much above it
    /// (0.1 = 10 %), so a bright sky darkens and deepens too. Only when haze is
    /// removed: adding it leaves such a sky alone. No trial raw has such haze.
    pub airlight_headroom: f64,
    /// He's ω at +100: fraction of the estimated haze removed.
    pub omega: f64,
    /// How far ω runs ahead of the slider: ω(a) = a·(omega + omega_bend·(1 − a)).
    pub omega_bend: f64,
    /// Guided-filter radius for the haze map, as a fraction of the short side.
    pub refine_radius: f64,
    /// Guided-filter regularisation (guide = sqrt(luminance / airlight luminance)).
    pub refine_eps: f64,
    /// Lower bound on the transmission: caps the contrast gain in very hazy
    /// areas (sky) at `1 / min_transmission`.
    pub min_transmission: f64,
    /// Fraction of a pixel's darkest channel that haze removal keeps at +100,
    /// however much haze there is (a soft floor instead of clipping crushed
    /// shadows to zero); more at smaller amounts.
    pub shadow_keep: f64,
    /// Natural log of the darks' gain at −100.
    pub fog_gain: f64,
    /// Fraction of the change in mean lightness that haze removal undoes (0 =
    /// none, as Lightroom; 1 = all). It lifts each pixel by the factor raised to `1 − d` (haze
    /// map `d`), so the haziest areas keep their darkening.
    pub exposure_compensation: f64,
}

impl Default for DehazeStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: DehazeStrengths = DehazeStrengths {
    estimate_long_side: 1536.0,
    patch_radius: 0.0073,
    airlight_fraction: 0.025,
    airlight_cap_quantile: 0.99,
    airlight_saturation: 0.9,
    airlight_level: 0.7,
    airlight_headroom: 0.1,
    omega: 0.74,
    omega_bend: 0.24,
    refine_radius: 0.06,
    refine_eps: 1e-2,
    min_transmission: 0.05,
    shadow_keep: 0.18,
    fog_gain: 1.73,
    exposure_compensation: 0.0,
};

/// A darker airlight than this has no colour to go by (scene-linear).
const MIN_AIRLIGHT_Y: f32 = 1e-4;
/// Bounds on the exposure compensation factor, whatever the strengths say.
const MAX_COMPENSATION: f32 = 2.0;
/// Upper bound on `fog_gain` (a gain of 1000), whatever the strengths say.
const MAX_FOG_GAIN: f64 = 6.9;
/// How the share of the darkest channel kept falls with the amount a:
/// 1 / (1 + (1/shadow_keep − 1)·a^1.5).
const SHADOW_KEEP_POWER: f32 = 1.5;
/// Smallest regularisation of the haze map's guided filter, so a flat guide
/// (variance 0) cannot divide by zero.
const MIN_REFINE_EPS: f32 = 1e-6;

pub fn apply(img: &mut Image, amount: f64, k: &DehazeStrengths) {
    if amount == 0.0 || !amount.is_finite() || img.width == 0 || img.height == 0 {
        return;
    }
    sanitise(img);
    let est = Estimate::measure(img, k, (img.width, img.height));
    apply_with(img, amount, &est, k, &Tile::of(img));
}

/// Where a dehaze pass gets its haze estimate.
#[derive(Debug, Clone, Copy)]
pub enum Haze<'a> {
    /// Measure it on the image: a whole output (the full-size one, or a
    /// small render of it whose full size is `full`).
    Measure { full: (usize, usize) },
    /// Use one measured on the whole output before (for a region of it).
    Given(&'a Estimate),
}

/// Dehaze `img`, which holds `tile` of the output, with the estimate `haze`
/// says. A measured estimate is returned, laid out for the full output.
pub fn apply_haze(
    img: &mut Image,
    amount: f64,
    k: &DehazeStrengths,
    tile: &Tile,
    haze: Haze,
) -> Option<Estimate> {
    if amount == 0.0 || !amount.is_finite() || img.width == 0 || img.height == 0 {
        return None;
    }
    match haze {
        Haze::Given(est) => {
            apply_with(img, amount, est, k, tile);
            None
        }
        Haze::Measure { full } => {
            sanitise(img);
            let own = (img.width, img.height);
            let here = Estimate::measure(img, k, own);
            let kept = if full == own {
                here.clone()
            } else {
                Estimate::measure(img, k, full)
            };
            // Measured on this buffer, so laid out on it.
            apply_with(img, amount, &here, k, &Tile::of(img));
            Some(kept)
        }
    }
}

/// Garbage pixels (NaN, ±inf) would poison the frame-wide statistics: treat
/// them as black.
fn sanitise(img: &mut Image) {
    img.rgb.par_iter_mut().for_each(|v| {
        if !v.is_finite() {
            *v = 0.0;
        }
    });
}

/// Dehaze `img`, a part (`tile`) of an output whose haze was measured as
/// `est` (over the whole output).
pub fn apply_with(img: &mut Image, amount: f64, est: &Estimate, k: &DehazeStrengths, tile: &Tile) {
    if amount == 0.0 || !amount.is_finite() || img.width == 0 || img.height == 0 {
        return;
    }
    let amount = (amount / 100.0).clamp(-1.0, 1.0) as f32;
    sanitise(img);
    let op = Recovery::new(amount, est, k);
    let comp = est.compensation(&op, k);
    let log_comp = comp.ln();
    let removing = op.omega > 0.0;
    let (w, sw, sh) = (img.width, est.sw, est.sh);
    let lum = luminance_weights();

    // Bilinear sampling positions of the low-resolution coefficient grid
    // (pixel centres aligned), computed once per column.
    let columns: Vec<(usize, usize, f32)> = (0..w)
        .map(|x| lerp_position(tile.x + x, est.factor, sw))
        .collect();
    img.rgb
        .par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let (y0, y1, wy) = lerp_position(tile.y + y, est.factor, sh);
            let (a0, a1) = (&est.coef_a[y0 * sw..][..sw], &est.coef_a[y1 * sw..][..sw]);
            let (b0, b1) = (&est.coef_b[y0 * sw..][..sw], &est.coef_b[y1 * sw..][..sw]);
            for (px, &(x0, x1, wx)) in row.chunks_exact_mut(3).zip(&columns) {
                let bilerp = |p: &[f32], q: &[f32]| {
                    let top = p[x0] + (p[x1] - p[x0]) * wx;
                    let bottom = q[x0] + (q[x1] - q[x0]) * wx;
                    top + (bottom - top) * wy
                };
                let p = [px[0], px[1], px[2]];
                let g = guide_value(p, lum, est.inv_airlight_y);
                let d = (bilerp(a0, a1) * g + bilerp(b0, b1)).clamp(0.0, 1.0);
                let out = op.apply(p, d);
                let gain = if removing {
                    (log_comp * (1.0 - d)).exp()
                } else {
                    comp
                };
                for (o, v) in px.iter_mut().zip(out) {
                    *o = (v * gain).max(0.0);
                }
            }
        });
}

/// Low-resolution statistics: airlight and the haze map's guided-filter
/// coefficients, over a whole output.
#[derive(Debug, Clone)]
pub struct Estimate {
    /// Integer downscale factor and the downscaled size.
    factor: usize,
    sw: usize,
    sh: usize,
    /// Downscaled RGB (interleaved) and its guide plane, kept for the exposure compensation.
    small: Vec<f32>,
    guide: Vec<f32>,
    airlight: [f32; 3],
    inv_airlight_y: f32,
    /// Fast-guided-filter coefficients: haze map d ≈ coef_a · guide + coef_b.
    coef_a: Vec<f32>,
    coef_b: Vec<f32>,
}

impl Estimate {
    /// Measure the haze of an output of size `full` on `img`: the output
    /// itself, or a smaller render of all of it (resampled to the grid the
    /// full-size output would be measured on).
    pub fn measure(img: &Image, k: &DehazeStrengths, full: (usize, usize)) -> Estimate {
        let factor = estimate_factor(full, k);
        let (small, sw, sh) = if (img.width, img.height) == full {
            downscale(img, factor)
        } else {
            let (sw, sh) = (full.0.div_ceil(factor), full.1.div_ceil(factor));
            (resample(img, sw, sh), sw, sh)
        };
        Estimate::from_small(small, sw, sh, factor, k)
    }

    /// The estimate from the `sw × sh` copy (interleaved RGB, non-finite
    /// values already 0) of an output downscaled by `factor` (block
    /// averages, as `downscale` makes them).
    pub fn from_small(
        small: Vec<f32>,
        sw: usize,
        sh: usize,
        factor: usize,
        k: &DehazeStrengths,
    ) -> Estimate {
        let short = sw.min(sh) as f64;
        // A radius past the picture blurs no further, whatever the calibration says.
        let radius = |share: f64| ((share * short).round() as usize).clamp(1, sw.max(sh).max(1));
        let (patch, refine) = (radius(k.patch_radius), radius(k.refine_radius));
        let lum = luminance_weights();

        // Airlight: mean colour of the brightest dark-channel pixels, searched
        // on a copy whose channels are capped at a high quantile.
        let capped = cap_channels(&small, k.airlight_cap_quantile);
        let dark: Vec<f32> = capped
            .par_chunks_exact(3)
            .map(|p| p[0].min(p[1]).min(p[2]))
            .collect();
        let dark = min_filter(&dark, sw, sh, patch);
        let airlight = airlight(&capped, &dark, k);
        let airlight_y = dot(lum, airlight);
        let inv_airlight_y = 1.0 / airlight_y;
        let inv_airlight = airlight.map(|v| 1.0 / v);

        // Haze map: patch minimum of the airlight-normalised minimum channel.
        let normalised: Vec<f32> = small
            .par_chunks_exact(3)
            .map(|p| {
                (p[0] * inv_airlight[0])
                    .min(p[1] * inv_airlight[1])
                    .min(p[2] * inv_airlight[2])
                    .clamp(0.0, 1.0)
            })
            .collect();
        let haze = min_filter(&normalised, sw, sh, patch);
        let guide: Vec<f32> = small
            .par_chunks_exact(3)
            .map(|p| guide_value([p[0], p[1], p[2]], lum, inv_airlight_y))
            .collect();
        let eps = (k.refine_eps as f32).max(MIN_REFINE_EPS);
        let (coef_a, coef_b) = guided_coefficients(
            &guide,
            std::slice::from_ref(&haze),
            sw,
            sh,
            refine as f32,
            eps,
            f32::INFINITY,
        )
        .swap_remove(0);
        Estimate {
            factor,
            sw,
            sh,
            small,
            guide,
            airlight,
            inv_airlight_y,
            coef_a,
            coef_b,
        }
    }

    /// Exposure factor that undoes `exposure_compensation` of the change in mean
    /// lightness (cube root of luminance), measured on the downscaled copy.
    fn compensation(&self, op: &Recovery, k: &DehazeStrengths) -> f32 {
        let strength = k.exposure_compensation as f32;
        if strength == 0.0 || op.adding() {
            return 1.0;
        }
        let lum = luminance_weights();
        let n = self.sw * self.sh;
        let lightness = |p: [f32; 3]| (dot(lum, p).max(0.0) * self.inv_airlight_y).cbrt() as f64;
        let pixel = |i: usize| {
            [
                self.small[3 * i],
                self.small[3 * i + 1],
                self.small[3 * i + 2],
            ]
        };
        let before = deterministic_mean(n, |i| lightness(pixel(i)));
        let after = deterministic_mean(n, |i| {
            let d = (self.coef_a[i] * self.guide[i] + self.coef_b[i]).clamp(0.0, 1.0);
            lightness(op.apply(pixel(i), d).map(|v| v.max(0.0)))
        });
        if !(before > 1e-9 && after > 1e-9) {
            return 1.0;
        }
        let factor = ((before / after) as f32).powf(3.0 * strength);
        if factor.is_finite() {
            factor.clamp(1.0 / MAX_COMPENSATION, MAX_COMPENSATION)
        } else {
            1.0
        }
    }
}

/// The downscale factor the estimate of an output of size `full` is measured at.
pub fn estimate_factor(full: (usize, usize), k: &DehazeStrengths) -> usize {
    let long = full.0.max(full.1);
    let target = k.estimate_long_side.max(16.0) as usize;
    long.div_ceil(target).max(1)
}

/// The per-pixel numbers of [`apply_with`] once the haze is measured (for
/// other backends): the recovery or fog operator, the exposure
/// compensation, and the haze map's coefficients on the `sw × sh` grid.
#[derive(Debug, Clone)]
pub struct ApplyNumbers {
    pub omega: f32,
    pub min_transmission: f32,
    pub shadow_keep: f32,
    pub airlight: [f32; 3],
    pub inv_airlight: [f32; 3],
    /// Adding haze: the transmission is 1 / (1 + fog·d); 0 when removing it.
    pub fog: f32,
    /// Exposure compensation; per pixel `comp^(1 − d)` when removing haze.
    pub comp: f32,
    pub inv_airlight_y: f32,
    pub factor: usize,
    pub sw: usize,
    pub sh: usize,
    pub coef_a: Vec<f32>,
    pub coef_b: Vec<f32>,
}

/// [`ApplyNumbers`] for slider `amount` (−100..100; not 0) and estimate `est`.
pub fn apply_numbers(amount: f64, est: &Estimate, k: &DehazeStrengths) -> ApplyNumbers {
    let amount = (amount / 100.0).clamp(-1.0, 1.0) as f32;
    let op = Recovery::new(amount, est, k);
    let comp = est.compensation(&op, k);
    ApplyNumbers {
        omega: op.omega,
        min_transmission: op.min_transmission,
        shadow_keep: op.shadow_keep,
        airlight: op.airlight,
        inv_airlight: op.inv_airlight,
        fog: op.fog,
        comp,
        inv_airlight_y: est.inv_airlight_y,
        factor: est.factor,
        sw: est.sw,
        sh: est.sh,
        coef_a: est.coef_a.clone(),
        coef_b: est.coef_b.clone(),
    }
}

/// The per-pixel haze removal / fog operator for one slider value.
struct Recovery {
    /// Positive: ω·amount (haze removed). Zero when adding fog.
    omega: f32,
    min_transmission: f32,
    shadow_keep: f32,
    airlight: [f32; 3],
    inv_airlight: [f32; 3],
    /// Negative: e^(fog_gain·|amount|) − 1. 0 when removing haze.
    fog: f32,
}

impl Recovery {
    fn new(amount: f32, est: &Estimate, k: &DehazeStrengths) -> Recovery {
        let removing = amount > 0.0;
        let keep = (k.shadow_keep as f32).clamp(0.01, 0.99);
        // Adding haze leaves a bright sky where it is: without the headroom
        // that lets removing it darken one. The haze map was made with it.
        let level = 1.0 / est.inv_airlight_y;
        let room = if removing {
            1.0
        } else {
            let plain = level / (1.0 + k.airlight_headroom as f32);
            (plain.max(k.airlight_level as f32) / level).min(1.0)
        };
        let airlight = est.airlight.map(|v| v * room);
        Recovery {
            omega: if removing {
                let bend = k.omega_bend as f32 * (1.0 - amount);
                (amount * (k.omega as f32 + bend)).clamp(0.0, 1.0)
            } else {
                0.0
            },
            min_transmission: (k.min_transmission as f32).clamp(0.01, 1.0),
            shadow_keep: 1.0 / (1.0 + (1.0 / keep - 1.0) * amount.max(0.0).powf(SHADOW_KEEP_POWER)),
            airlight,
            inv_airlight: airlight.map(|v| 1.0 / v),
            fog: if removing {
                0.0
            } else {
                (k.fog_gain.clamp(0.0, MAX_FOG_GAIN) as f32 * -amount).exp_m1() / room
            },
        }
    }

    /// Whether this adds haze rather than removing it.
    fn adding(&self) -> bool {
        self.fog > 0.0
    }

    /// Pixel `p` with haze map value `d` (0..1) → dehazed or fogged pixel (before
    /// exposure compensation and the final non-negativity clamp).
    fn apply(&self, p: [f32; 3], d: f32) -> [f32; 3] {
        if self.adding() {
            let haze = 1.0 - 1.0 / (1.0 + self.fog * d);
            return [0, 1, 2].map(|c| {
                let v = p[c].max(0.0);
                v + (self.airlight[c] - v).max(0.0) * haze
            });
        }
        let mut t = (1.0 - self.omega * d).max(self.min_transmission);
        // Soft shadow floor: J_c >= keep·I_c for every channel needs
        // t >= (1 − m) / (1 − keep·m) with m the pixel's smallest I_c / A_c.
        let m = (p[0] * self.inv_airlight[0])
            .min(p[1] * self.inv_airlight[1])
            .min(p[2] * self.inv_airlight[2]);
        if m < 1.0 {
            t = t.max((1.0 - m) / (1.0 - self.shadow_keep * m));
        }
        let inv_t = 1.0 / t.min(1.0);
        // Only the part of each channel below the airlight is stretched; what
        // lies above it (highlights brighter than the haze) passes unchanged.
        [0, 1, 2].map(|c| {
            let a = self.airlight[c];
            let below = p[c].min(a) - a;
            a + below * inv_t + (p[c] - a).max(0.0)
        })
    }
}

/// [`crate::math::dot`] of a pixel held as an array.
fn dot(w: [f32; 3], p: [f32; 3]) -> f32 {
    crate::math::dot(w, &p)
}

/// Guide for the haze map: luminance relative to the airlight, square-root
/// encoded so shadow edges count, and scale-invariant (Exposure does not change it).
fn guide_value(p: [f32; 3], lum: [f32; 3], inv_airlight_y: f32) -> f32 {
    (dot(lum, p).max(0.0) * inv_airlight_y).sqrt()
}

/// Airlight: the mean colour of the pixels whose dark channel is in the top
/// `airlight_fraction`, a little neutralised, at `airlight_level`.
fn airlight(small: &[f32], dark: &[f32], k: &DehazeStrengths) -> [f32; 3] {
    let n = dark.len();
    let top = ((k.airlight_fraction.clamp(0.0, 1.0) * n as f64).ceil() as usize).clamp(1, n);
    let mut sorted = dark.to_vec();
    let (_, &mut threshold, _) = sorted.select_nth_unstable_by(n - top, |a, b| a.total_cmp(b));
    let mut sum = [0.0f64; 3];
    let mut count = 0usize;
    for (p, &dc) in small.chunks_exact(3).zip(dark) {
        if dc >= threshold {
            for c in 0..3 {
                sum[c] += p[c].max(0.0) as f64;
            }
            count += 1;
        }
    }
    let mean = sum.map(|s| (s / count.max(1) as f64) as f32);
    let mean = if mean.iter().all(|v| v.is_finite()) {
        mean
    } else {
        [0.0; 3]
    };
    let y = dot(luminance_weights(), mean);
    let level = (k.airlight_level as f32).max(1e-3);
    let sat = (k.airlight_saturation as f32).clamp(0.0, 1.0);
    if y <= MIN_AIRLIGHT_Y {
        // Too dark to trust the colour.
        return [level; 3];
    }
    let level = level.max(y * (1.0 + k.airlight_headroom as f32));
    // Neutralise towards the grey of equal luminance (ProPhoto Y of (1,1,1) is 1),
    // keeping every channel well away from zero so I / A stays bounded.
    mean.map(|v| (1.0 + (v / y - 1.0) * sat).max(0.1) * level)
}

/// Copy of the interleaved RGB `small` with every channel clipped at its own
/// `quantile` over the frame (scale-equivariant). A bright object covering
/// less than `1 − quantile` of the frame then looks like the frame's typical
/// bright colour (in a landscape, the sky) instead of standing out.
fn cap_channels(small: &[f32], quantile: f64) -> Vec<f32> {
    let n = small.len() / 3;
    if n == 0 || quantile >= 1.0 {
        return small.to_vec();
    }
    let rank = ((quantile.max(0.0) * (n - 1) as f64).round() as usize).min(n - 1);
    let cap: [f32; 3] = [0, 1, 2].map(|c| {
        let mut v: Vec<f32> = small.iter().skip(c).step_by(3).copied().collect();
        let (_, &mut q, _) = v.select_nth_unstable_by(rank, |a, b| a.total_cmp(b));
        q
    });
    let mut out = small.to_vec();
    out.par_chunks_exact_mut(3).for_each(|p| {
        for c in 0..3 {
            p[c] = p[c].min(cap[c]);
        }
    });
    out
}

use crate::filters::{downscale, guided_coefficients};
use crate::math::lerp_position;

mod filters;
#[cfg(test)]
mod tests;

use filters::{deterministic_mean, min_filter, resample};
