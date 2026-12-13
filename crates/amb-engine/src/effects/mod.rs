// SPDX-License-Identifier: GPL-3.0-or-later
//! Effects panel: post-crop vignette and grain.
//!
//! The vignette changes the light of the scene, just before the base tone
//! curve; grain runs last, on the display-linear ProPhoto image (nominally
//! 0..1). Parameters are Camera Raw slider values; each effect is an exact
//! no-op when its amount is 0, and grain is deterministic for a given seed and
//! image size.
//!
//! **Ours, not Adobe's**: measured on Lightroom Classic 16's renders
//! (docs/lightroom-trial-plan.md). The numbers are in [`EffectsStrengths`].
//!
//! *Vignette.* Each pixel has a distance `d`, 0 at the centre and 1 at the
//! frame's corners: `√((u² + v²)/2)` with `u, v` −1..1 edge to edge, an ellipse
//! with the frame's aspect. Roundness +100 makes it a circle, and Roundness
//! −100 a rectangle with round corners along the frame's edges. The mask is a
//! table over `d`, from what Lightroom's mask is at Midpoint 0, 50 and 100 and
//! at Feather 0, 50 and 100. All of it is in shares of the frame, so the
//! vignette is the same at every size.
//!
//! The mask then changes the linear light, by one of three styles:
//! - **Highlight Priority** (1): darkening multiplies the light, by the same
//!   at every brightness. HighlightContrast gives part of it back: nothing
//!   below a level of 0.175, all of it at white, channel by channel.
//! - **Color Priority** (2): the same on grey, but by the pixel's luminance, so
//!   its colour stays.
//! - **Paint Overlay** (3): a slightly different multiplier, and no
//!   HighlightContrast.
//!
//! Lightening is the same in all three: a share of the way to white, which for
//! a raw is the light at which the sensor's most raised channel clips
//! (`CameraToWorking::white`), well above the picture's white. Color Priority
//! goes there on luminance (ours: no render of a colour under it was made).
//!
//! *Grain.* As measured on Lightroom Classic 16's renders (the trial's flats,
//! ramp and raws, 2026-12-12): the sum of two independent noises, the same on
//! all three channels, added to the sRGB-encoded values with one deviation at
//! every tone, black and white included. With `G(s)` a Gaussian blur of `s`
//! pixels, they are `band·(G(s) − G(√2·s))`, weighted by `1 − Roughness`
//! (even grains of one size), and `soft·G(s)`, weighted by Roughness (clumps).
//! GrainSize and the photo's size set `s`, and `s` sets both strengths; that
//! is within 1% of Lightroom's spectrum at each size measured. The noise
//! itself is ours: an integer hash of `(x, y, seed)`.
//!
//! A render smaller than the 24 MP (6000 × 4000) reference is taken as a photo
//! of that size scaled down, so a small render (or preview) has the deviation
//! of the full render box-averaged to its size: exact expected variances,
//! computed from the blur kernels (the 2-D kernel's autocorrelation is a sum
//! of separable terms). With Film response (ours) the same field is applied
//! as a luminance ratio instead, weighted by the film's density.
//!
//! The field is computed tile by tile with a margin of procedural noise around
//! each tile, so it never touches a frame-sized plane: memory stays small, the
//! image is read and written once, and there are no clamped-edge streaks
//! along the frame borders. The blurs are tile-local separable passes over
//! whole rows (no edge clamping or transposes, buffers reused per thread).
//! Each pixel's grain depends only on `(x, y, seed)` and the settings, bit for
//! bit, not on the tiling.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::buffer::{Image, Tile, luminance_weights};
use crate::math::{srgb_decode, srgb_encode};

mod vignette;

pub use vignette::{
    LIGHTEN_CHROMA_LIMIT, VignetteMask, VignetteOp, VignettePlan, VignetteStyle, apply_vignette,
    apply_vignette_in, vignette_plan,
};

/// `PostCropVignetteAmount` -100..100, `...Midpoint` 0..100 (50), `...Roundness` -100..100 (0),
/// `...Feather` 0..100 (50), `...HighlightContrast` 0..100 (0), `...Style` 1 = Highlight
/// Priority, 2 = Color Priority, 3 = Paint Overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vignette {
    pub amount: f64,
    pub midpoint: f64,
    pub roundness: f64,
    pub feather: f64,
    pub highlights: f64,
    pub style: u8,
}

impl Default for Vignette {
    fn default() -> Self {
        Vignette {
            amount: 0.0,
            midpoint: 50.0,
            roundness: 0.0,
            feather: 50.0,
            highlights: 0.0,
            style: 1,
        }
    }
}

/// `GrainAmount` 0..100, `GrainSize` 0..100 (25), `GrainFrequency` (roughness) 0..100 (50).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grain {
    pub amount: f64,
    pub size: f64,
    pub roughness: f64,
    pub seed: u64,
    /// `amb:GrainFilm`: the grain follows the film's density (see
    /// [`film_tone_weight`]) instead of Lightroom's even midtone curve.
    pub film: bool,
}

impl Default for Grain {
    fn default() -> Self {
        Grain {
            amount: 0.0,
            size: 25.0,
            roughness: 50.0,
            seed: 0,
            film: false,
        }
    }
}

/// The models' numbers, each with what it was fitted to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectsStrengths {
    /// Radius of the rounded rectangle's corners at Roundness −100, as a share
    /// of half the frame's short side (Lightroom Classic 16's flat chart,
    /// 2026-12-13: 102 px of 768).
    pub vignette_corner_radius: f64,
    /// The priority styles' darkening. With `g` the light left at the corner,
    /// the light left at mask `m` is `(1 − (1 − g^root)·x)^(1/root)`, where
    /// `x = 1 − (1 − m^mask_power)^power`. Fitted to four charts at −15 to
    /// −100 (2026-12-13), to 0.013 in square-root light.
    pub vignette_dark_root: f64,
    pub vignette_dark_power: f64,
    pub vignette_dark_mask_power: f64,
    /// The level from which HighlightContrast keeps light (a line from 0 here
    /// to all of it at 1; three charts at 50 and 100, 2026-12-13).
    pub vignette_keep_from: f64,
    /// Grain blur sigma, the part that GrainSize sets, in pixels at Size 0 for
    /// a 24 MP photo. It scales with the photo's linear size.
    pub grain_sigma_min_px: f64,
    /// The same at GrainSize 100.
    pub grain_sigma_max_px: f64,
    /// Shape of the GrainSize → sigma mapping: `(size / 100)^exponent`.
    pub grain_size_exponent: f64,
    /// Grain blur sigma added at any GrainSize and photo size, in pixels.
    pub grain_sigma_floor_px: f64,
    /// Sigma of the blur the band-pass noise loses, relative to its own.
    pub grain_octave_ratio: f64,
    /// Band-pass noise at Roughness 0 and GrainAmount 100, in encoded units per
    /// unit of white noise, at a sigma of 1 px.
    pub grain_band: f64,
    /// It falls with the sigma to this power.
    pub grain_band_falloff: f64,
    /// Soft noise at Roughness 100 and GrainAmount 100, at a sigma of 0 px.
    pub grain_soft: f64,
    /// What each pixel of sigma adds to it.
    pub grain_soft_slope: f64,
    /// Film response only (ours): log-luminance deviation of the grain where
    /// the film shows it most, at GrainAmount 100.
    pub grain_strength: f64,
}

impl Default for EffectsStrengths {
    fn default() -> Self {
        EffectsStrengths {
            vignette_corner_radius: 0.133,
            vignette_dark_root: 0.736,
            vignette_dark_power: 1.313,
            vignette_dark_mask_power: 0.838,
            vignette_keep_from: 0.175,
            grain_sigma_min_px: 0.164,
            grain_sigma_max_px: 1.531,
            grain_size_exponent: 1.076,
            grain_sigma_floor_px: 0.393,
            grain_octave_ratio: std::f64::consts::SQRT_2,
            grain_band: 0.665,
            grain_band_falloff: 0.36,
            grain_soft: 0.12,
            grain_soft_slope: 0.199,
            grain_strength: 0.3,
        }
    }
}

/// Image area that the resolution-independent grain size is defined at (6000 × 4000).
const REFERENCE_PIXELS: f64 = 6000.0 * 4000.0;

// ------------------------------------------------------------------- grain

/// SplitMix64 finaliser: a fast, well-mixed 64-bit integer hash.
#[inline]
fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Variance of [`hash_noise`]: `(N² − 1) / (3·N²)` for its `N = 2^24` levels.
const WHITE_VARIANCE: f64 = (1.0 - 1.0 / (16_777_216.0 * 16_777_216.0)) / 3.0;

/// Uniform noise in (−1, 1) at integer coordinates (either sign, |x|, |y| < 2^31)
/// with mean exactly 0: the odd values `(2k + 1 − N) / N` for a 24-bit hash `k`,
/// all exact in f32. `seed_key` is `mix64` of the seed.
#[cfg(test)]
fn hash_noise(x: i64, y: i64, seed_key: u64) -> f32 {
    hash_noises(x, y, seed_key)[0]
}

/// Two independent noises like that, from the hash's two upper 24-bit parts.
#[inline]
fn hash_noises(x: i64, y: i64, seed_key: u64) -> [f32; 2] {
    let key = ((y as u32 as u64) << 32) | (x as u32 as u64);
    let z = mix64(
        key.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(seed_key),
    );
    [z >> 40, (z >> 16) & 0xFF_FFFF]
        .map(|k| (2 * k as i32 + 1 - (1 << 24)) as f32 * (1.0 / (1u32 << 24) as f32))
}

/// Grain blur sigma in pixels for a GrainSize, in a photo `scale` times as
/// large (linear) as the 24 MP reference.
fn grain_sigma(size: f64, scale: f32, k: &EffectsStrengths) -> f32 {
    let t = (size / 100.0).clamp(0.0, 1.0);
    let by_size = k.grain_sigma_min_px
        + (k.grain_sigma_max_px - k.grain_sigma_min_px) * t.powf(k.grain_size_exponent);
    (k.grain_sigma_floor_px + by_size * scale as f64).max(0.0) as f32
}

/// The image's linear size relative to the 24 MP reference.
fn grain_scale(w: usize, h: usize) -> f32 {
    ((w * h) as f64 / REFERENCE_PIXELS).sqrt() as f32
}

/// Safety bound on a grain blur sigma in pixels (Size 100 at 24 MP is 2 px), so extreme fitted constants or render sizes cannot ask for
/// a huge kernel.
const GRAIN_SIGMA_LIMIT_PX: f32 = 64.0;

/// Normalised Gaussian kernel of radius `ceil(3σ)`, as its centre tap followed
/// by one side (`k[t]` is the weight at offset ±t). `[1]` for σ = 0.
fn gaussian_half_kernel(sigma: f32) -> Vec<f32> {
    let sigma = sigma.clamp(0.0, GRAIN_SIGMA_LIMIT_PX) as f64;
    let r = (3.0 * sigma).ceil() as usize;
    if r == 0 {
        return vec![1.0];
    }
    let w: Vec<f64> = (0..=r)
        .map(|t| (-((t * t) as f64) / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum = w[0] + 2.0 * w[1..].iter().sum::<f64>();
    w.iter().map(|&v| (v / sum) as f32).collect()
}

/// `S = Σ_d A(d)·T(d)` for two half kernels `x`, `y`: `A` is their cross-correlation
/// and `T` the autocorrelation of a box `l` pixels wide normalised to sum 1,
/// `T(d) ∝ max(l − |d|, 0)` (exact box averaging for integer `l`, a delta for `l <= 1`).
fn box_correlation(x: &[f32], y: &[f32], l: f64) -> f64 {
    let full =
        |h: &[f32]| -> Vec<f64> { h.iter().rev().chain(&h[1..]).map(|&v| v as f64).collect() };
    let (fx, fy) = (full(x), full(y));
    let (rx, ry) = (x.len() as isize - 1, y.len() as isize - 1);
    // Σ_{d ∈ Z} max(l − |d|, 0) = l + 2·(n·l − n(n + 1)/2), n = number of d >= 1 below l.
    let n = (l.ceil() - 1.0).max(0.0);
    let norm = l + 2.0 * (n * l - n * (n + 1.0) / 2.0);
    let mut s = 0.0;
    for d in -(rx + ry)..=(rx + ry) {
        let t = (l - d.unsigned_abs() as f64).max(0.0);
        if t == 0.0 {
            continue;
        }
        // A(d) = Σ_i x(i)·y(i + d), offsets from the kernel centres.
        let a: f64 = (-rx..=rx)
            .filter(|i| (i + d).abs() <= ry)
            .map(|i| fx[(i + rx) as usize] * fy[(i + d + ry) as usize])
            .sum();
        s += a * t;
    }
    s / norm
}

/// Variance (per unit white-noise variance) of the field `F⊗F − c·G⊗G` averaged
/// over `l × l` boxes; `l <= 1` is the per-pixel variance `Σ kernel²`. The
/// 2-D kernel's autocorrelation is a sum of separable terms, so this is
/// `S_ff² − 2c·S_fg² + c²·S_gg²` with the 1-D sums of [`box_correlation`].
fn box_variance(fine: &[f32], coarse: &[f32], c: f64, l: f64) -> f64 {
    let sff = box_correlation(fine, fine, l);
    if c == 0.0 {
        return sff * sff;
    }
    let sfg = box_correlation(fine, coarse, l);
    let sgg = box_correlation(coarse, coarse, l);
    (sff * sff - 2.0 * c * sfg * sfg + c * c * sgg * sgg).max(0.0)
}

/// Smallest tile edge of the grain field; tiles grow with the margin so the
/// procedural border stays a modest fraction of the work.
const GRAIN_TILE_MIN: usize = 256;

/// What resizing adds to the grain's blur in a scaled-down render, as a sigma
/// in its pixels: neighbouring pixels of Lightroom Classic 16's 1024 px exports
/// of a 30 MP raw are correlated by 0.19 (2026-12-12). Less than that when the
/// render is hardly smaller than the photo.
const GRAIN_RESIZE_BLUR_PX: f32 = 0.47;

/// The grain field `n(x, y)` at GrainAmount 100, in sRGB-encoded units:
/// zero-mean, a function of `(x, y, seed)` and the settings only:
/// `fine ⊗ (band·a + soft·b) − coarse ⊗ (band·a)` with white noises `a` and
/// `b`. Computed in tiles (see the module docs).
#[derive(Debug, Clone, PartialEq)]
pub struct GrainField {
    /// Gaussian half kernels of `s` and `√2·s` (pixels at this render size).
    pub fine: Vec<f32>,
    pub coarse: Vec<f32>,
    /// Weights of the noises `a` (band-pass) and `b` (soft).
    pub band: f32,
    pub soft: f32,
    /// Procedural noise border around each tile: the blurs' reach.
    pub margin: usize,
    /// The field's expected variance.
    pub variance: f32,
    /// The expected variance before scaling down (the same when not).
    pub native_variance: f32,
    /// The white noise's hash key (`hash_noises`).
    pub seed_key: u64,
}

impl GrainField {
    /// `sigma`: the blur `s` in pixels of the photo at its own size; `shrink`:
    /// this render's linear size relative to that (at most 1).
    fn new(sigma: f32, shrink: f32, roughness: f32, seed: u64, k: &EffectsStrengths) -> GrainField {
        let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
        let sigma = finite(sigma, 0.0).clamp(0.0, GRAIN_SIGMA_LIMIT_PX);
        let shrink = if shrink > 0.0 {
            finite(shrink, 1.0).min(1.0)
        } else {
            1.0
        };
        let r = finite(roughness, 0.5).clamp(0.0, 1.0) as f64;
        let ratio = k.grain_octave_ratio.max(1.0) as f32;
        let s = sigma as f64;
        let mut band = (1.0 - r) * k.grain_band * s.max(0.1).powf(-k.grain_band_falloff);
        let mut soft = r * (k.grain_soft + k.grain_soft_slope * s);
        let (mut fine, mut coarse) = (
            gaussian_half_kernel(sigma),
            gaussian_half_kernel(sigma * ratio),
        );
        // Each noise's variance per unit of white noise and weight.
        let (mut vb, mut vs) = (
            box_variance(&fine, &coarse, 1.0, 1.0),
            box_variance(&fine, &coarse, 0.0, 1.0),
        );
        let native_variance = band * band * vb + soft * soft * vs;
        if shrink < 1.0 {
            // The photo's grain averaged over `1/shrink`-pixel boxes.
            let l = 1.0 / shrink as f64;
            let averaged = [1.0, 0.0].map(|c| box_variance(&fine, &coarse, c, l));
            let resized = GRAIN_RESIZE_BLUR_PX * (1.0 - shrink * shrink).sqrt();
            let at = |sigma: f32| gaussian_half_kernel((sigma * shrink).hypot(resized));
            fine = at(sigma);
            coarse = at(sigma * ratio);
            vb = box_variance(&fine, &coarse, 1.0, 1.0);
            vs = box_variance(&fine, &coarse, 0.0, 1.0);
            let to = |averaged: f64, v: f64| {
                if v > 1e-20 {
                    (averaged / v).sqrt()
                } else {
                    0.0
                }
            };
            band *= to(averaged[0], vb);
            soft *= to(averaged[1], vs);
        }
        let margin = fine.len().max(if band != 0.0 { coarse.len() } else { 0 }) - 1;
        let unit = WHITE_VARIANCE.sqrt();
        GrainField {
            fine,
            coarse,
            band: (band / unit) as f32,
            soft: (soft / unit) as f32,
            margin,
            variance: (band * band * vb + soft * soft * vs) as f32,
            native_variance: native_variance as f32,
            seed_key: mix64(seed ^ 0x6772_6169_6E5F_7631), // "grain_v1"
        }
    }

    /// Tile edge for this field's margin.
    fn tile_size(&self) -> usize {
        GRAIN_TILE_MIN.max(6 * self.margin)
    }

    /// The field over `[x0, x0 + tw) × [y0, y0 + th)`, row-major, into
    /// `out`. The noise around the tile is generated too, so the blurs never
    /// clamp, and every value is summed in the same order whatever the tiling,
    /// so adjacent tiles join bit-identically.
    fn tile_into(
        &self,
        (x0, y0, tw, th): (usize, usize, usize, usize),
        scratch: &mut GrainScratch,
        out: &mut Vec<f32>,
    ) {
        let m = self.margin;
        let (pw, ph) = (tw + 2 * m, th + 2 * m);
        let GrainScratch {
            noise,
            banded,
            fine,
            coarse,
        } = scratch;
        let with_band = self.band != 0.0;
        noise.clear();
        banded.clear();
        let x_start = x0 as i64 - m as i64;
        for j in 0..ph {
            let y = (y0 + j) as i64 - m as i64;
            for i in 0..pw as i64 {
                let [a, b] = hash_noises(x_start + i, y, self.seed_key);
                let a = self.band * a;
                noise.push(a + self.soft * b);
                if with_band {
                    banded.push(a);
                }
            }
        }
        // Horizontal passes: every padded row, the tile's columns only.
        let horizontal = |white: &[f32], kernel: &[f32], dst: &mut Vec<f32>| {
            dst.resize(ph * tw, 0.0);
            for (src, d) in white.chunks_exact(pw).zip(dst.chunks_exact_mut(tw)) {
                blur_taps(d, kernel, 1.0, false, |t| {
                    &src[(m as isize + t) as usize..][..tw]
                });
            }
        };
        horizontal(noise, &self.fine, fine);
        if with_band {
            horizontal(banded, &self.coarse, coarse);
        }
        let (fine, coarse): (&[f32], &[f32]) = (fine, coarse);
        // Vertical passes, adding whole rows: `fine − coarse`.
        out.resize(tw * th, 0.0);
        for (j, d) in out.chunks_exact_mut(tw).enumerate() {
            let row = move |t: isize| ((j + m) as isize + t) as usize * tw;
            blur_taps(d, &self.fine, 1.0, false, move |t| &fine[row(t)..][..tw]);
            if with_band {
                blur_taps(d, &self.coarse, -1.0, true, move |t| {
                    &coarse[row(t)..][..tw]
                });
            }
        }
    }

    /// [`GrainField::tile_into`] with fresh buffers.
    #[cfg(test)]
    fn tile(&self, x0: usize, y0: usize, tw: usize, th: usize) -> Vec<f32> {
        let mut out = Vec::new();
        self.tile_into((x0, y0, tw, th), &mut GrainScratch::default(), &mut out);
        out
    }
}

/// Per-thread buffers of [`GrainField::tile_into`], reused from tile to tile.
#[derive(Default)]
struct GrainScratch {
    /// `band·a + soft·b`, and `band·a` alone.
    noise: Vec<f32>,
    banded: Vec<f32>,
    fine: Vec<f32>,
    coarse: Vec<f32>,
}

/// One separable blur pass over a row: `dst = scale·Σ_t k[|t|]·src(t)` for
/// `t` in `−r..=r` (`+=` when `add`), mirrored taps summed first. `src(t)` is
/// the input shifted by `t` (pixels or rows), at least `dst.len()` long. Plain
/// slice loops, so the compiler vectorises them.
#[inline]
fn blur_taps<'a>(
    dst: &mut [f32],
    k: &[f32],
    scale: f32,
    add: bool,
    src: impl Fn(isize) -> &'a [f32],
) {
    let n = dst.len();
    let k0 = k[0] * scale;
    let centre = &src(0)[..n];
    if add {
        dst.iter_mut().zip(centre).for_each(|(d, &v)| *d += k0 * v);
    } else {
        dst.iter_mut().zip(centre).for_each(|(d, &v)| *d = k0 * v);
    }
    for (t, &kt) in k.iter().enumerate().skip(1) {
        let kt = kt * scale;
        let (lo, hi) = (&src(-(t as isize))[..n], &src(t as isize)[..n]);
        dst.iter_mut()
            .zip(lo.iter().zip(hi))
            .for_each(|(d, (&a, &b))| *d += kt * (a + b));
    }
}

/// CIE lightness L* / 100 from relative luminance Y (both nominally 0..1).
#[inline]
fn lightness(y: f32) -> f32 {
    const EPS: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    if y > EPS {
        1.16 * y.cbrt() - 0.16
    } else {
        y * KAPPA / 100.0
    }
}

/// Film response (`amb:GrainFilm`), **ours**, from how a print shows a
/// negative's grain: the grain's density noise grows with the square root of
/// the negative's density (Selwyn's law; the negative is densest where the
/// print is light), and the paper turns density noise into print noise in
/// proportion to its contrast at that tone, an S-curve, steepest in the
/// midtones and flat at black and paper white. So grain peaks in the light
/// midtones and fades into the deepest shadows and the brightest highlights.
/// Normalised to 1 at its peak.
fn film_tone_weight(y: f32) -> f32 {
    fn raw(l: f32) -> f32 {
        // The negative's density above base, 0..1 across the print's tones.
        let density = (l + 0.1) / 1.1;
        density.sqrt() * (4.0 * l * (1.0 - l)).clamp(0.0, 1.0)
    }
    // The peak, found once.
    static PEAK: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    let peak = *PEAK.get_or_init(|| {
        (0..=1000)
            .map(|i| raw(i as f32 / 1000.0))
            .fold(0.0, f32::max)
    });
    raw(lightness(y.clamp(0.0, 1.0))) / peak
}

/// Entries of the tone-weight table over luminance 0..1 (linearly interpolated;
/// the weight is smooth there, so the error is far below a visible level).
const GRAIN_WEIGHT_LUT: usize = 4096;

/// Per-pixel grain application: added to the encoded channels, or, with Film
/// response, a monochrome luminance ratio.
#[derive(Debug, Clone, PartialEq)]
pub struct GrainOp {
    /// Scale of the field: GrainAmount as a fraction, or with Film response the
    /// log deviation at full weight per unit of field.
    pub strength: f32,
    /// Expected variance of the field (see [`GrainField`]).
    pub variance: f32,
    /// Film response: [`film_tone_weight`] at `i / GRAIN_WEIGHT_LUT`,
    /// `i = 0..=GRAIN_WEIGHT_LUT`, plus a repeated last entry so interpolation
    /// at 1 stays in bounds.
    pub film: Option<Vec<f32>>,
    pub lum: [f32; 3],
}

/// Grain as numbers (for other backends): its field and how it is applied.
#[derive(Debug, Clone, PartialEq)]
pub struct GrainPlan {
    pub field: GrainField,
    pub op: GrainOp,
}

/// [`apply_grain_in`]'s numbers for a full frame of `full` pixels, or
/// `None` when it does nothing.
pub fn grain_plan(p: &Grain, k: &EffectsStrengths, full: (usize, usize)) -> Option<GrainPlan> {
    let amount = (p.amount / 100.0).clamp(0.0, 1.0);
    if amount == 0.0 || amount.is_nan() || full.0 == 0 || full.1 == 0 {
        return None;
    }
    let scale = grain_scale(full.0, full.1);
    let field = GrainField::new(
        grain_sigma(p.size, scale.max(1.0), k),
        scale,
        (p.roughness / 100.0) as f32,
        p.seed,
        k,
    );
    if field.variance <= 0.0 || field.variance.is_nan() {
        return None;
    }
    let op = if p.film {
        let native = (field.native_variance as f64).sqrt();
        let strength = amount * k.grain_strength.max(0.0) / native;
        GrainOp::new(strength as f32, field.variance, true)
    } else {
        GrainOp::new(amount as f32, field.variance, false)
    };
    (op.strength != 0.0).then_some(GrainPlan { field, op })
}

impl GrainOp {
    fn new(strength: f32, variance: f32, film: bool) -> GrainOp {
        GrainOp {
            strength,
            variance,
            film: film.then(|| {
                (0..=GRAIN_WEIGHT_LUT + 1)
                    .map(|i| film_tone_weight(i as f32 / GRAIN_WEIGHT_LUT as f32))
                    .collect()
            }),
            lum: luminance_weights(),
        }
    }

    #[inline]
    fn apply(&self, px: &mut [f32], n: f32) {
        let Some(weight) = &self.film else {
            let n = self.strength * n;
            px.iter_mut()
                .for_each(|v| *v = srgb_decode((srgb_encode(v.max(0.0)) + n).max(0.0)));
            return;
        };
        let y = self.lum[0] * px[0] + self.lum[1] * px[1] + self.lum[2] * px[2];
        if y.is_nan() || y <= 0.0 {
            return;
        }
        let t = y.min(1.0) * GRAIN_WEIGHT_LUT as f32;
        let i = t as usize;
        let weight = weight[i] + (weight[i + 1] - weight[i]) * (t - i as f32);
        let a = self.strength * weight;
        // Log-normal ratio: E[ratio] = 1 for Gaussian n of variance V, never negative.
        let ratio = (a * n - 0.5 * a * a * self.variance).exp();
        px.iter_mut().for_each(|v| *v *= ratio);
    }
}

/// Film-like grain (see the module docs for the model). No-op at amount 0.
pub fn apply_grain(img: &mut Image, p: &Grain, k: &EffectsStrengths) {
    let tile = Tile::of(img);
    apply_grain_in(img, p, k, &tile);
}

/// [`apply_grain`] on a part (`tile`) of the output: the same grain as the
/// full render has there.
pub fn apply_grain_in(img: &mut Image, p: &Grain, k: &EffectsStrengths, tile: &Tile) {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return;
    }
    let Some(GrainPlan { field, op }) = grain_plan(p, k, (tile.full_width, tile.full_height))
    else {
        return;
    };
    // Bands of tile rows in parallel; tiles within a band in turn, each applied
    // while its field is still in cache.
    let size = field.tile_size();
    img.rgb
        .par_chunks_mut(size * w * 3)
        .enumerate()
        .for_each(|(band_index, band)| {
            let y0 = band_index * size;
            let th = band.len() / (3 * w);
            let mut scratch = GrainScratch::default();
            let mut n = Vec::new();
            for x0 in (0..w).step_by(size) {
                let tw = size.min(w - x0);
                field.tile_into((tile.x + x0, tile.y + y0, tw, th), &mut scratch, &mut n);
                for (j, n_row) in n.chunks_exact(tw).enumerate() {
                    let row = &mut band[(j * w + x0) * 3..][..tw * 3];
                    for (px, &nv) in row.chunks_exact_mut(3).zip(n_row) {
                        op.apply(px, nv);
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::vignette::protected_exposure;
    use super::*;
    use crate::filters::gaussian_blur;

    fn k() -> EffectsStrengths {
        EffectsStrengths::default()
    }

    fn flat(w: usize, h: usize, v: f32) -> Image {
        Image::from_fn(w, h, |_, _| [v, v, v])
    }

    /// A busy, coloured test image with values across 0..1.
    fn busy(w: usize, h: usize) -> Image {
        Image::from_fn(w, h, |x, y| {
            let t = (x as f32 * 0.37 + y as f32 * 0.11).sin() * 0.5 + 0.5;
            [t, 0.6 * t + 0.1, (1.0 - t) * 0.8]
        })
    }

    fn vig(amount: f64) -> Vignette {
        Vignette {
            amount,
            ..Default::default()
        }
    }

    #[test]
    fn film_grain_follows_density() {
        // By print lightness: none at black and white, a peak in the light
        // midtones, more in a light tone than in the matching dark one.
        let at = |l: f32| {
            // Luminance for CIE lightness l (linear below L 0.08).
            let y = if l > 0.08 {
                ((l + 0.16) / 1.16).powi(3)
            } else {
                l * 100.0 * 27.0 / 24389.0
            };
            film_tone_weight(y)
        };
        assert!(at(0.0) < 1e-3 && at(1.0) < 1e-3, "{} {}", at(0.0), at(1.0));
        let peak = (1..100)
            .map(|i| i as f32 / 100.0)
            .max_by(|a, b| at(*a).total_cmp(&at(*b)))
            .unwrap();
        assert!((0.52..0.65).contains(&peak), "peak at L {peak}");
        assert!((at(peak) - 1.0).abs() < 0.01);
        assert!(at(0.75) > at(0.25) * 1.2, "{} vs {}", at(0.75), at(0.25));
    }

    fn grain(amount: f64) -> Grain {
        Grain {
            amount,
            seed: 7,
            ..Default::default()
        }
    }

    fn vignetted(img: &Image, v: &Vignette) -> Image {
        let mut out = img.clone();
        apply_vignette(&mut out, v, &k());
        out
    }

    /// The grain field over `[0, w) × [0, h)` at an explicit sigma, scaled to
    /// unit deviation.
    fn grain_field(w: usize, h: usize, sigma: f32, r: f32, seed: u64) -> Vec<f32> {
        let field = GrainField::new(sigma, 1.0, r, seed, &k());
        let unit = field.variance.sqrt();
        field.tile(0, 0, w, h).iter().map(|v| v / unit).collect()
    }

    fn grained(img: &Image, g: &Grain) -> Image {
        let mut out = img.clone();
        apply_grain(&mut out, g, &k());
        out
    }

    fn all_finite(img: &Image) -> bool {
        img.rgb.iter().all(|v| v.is_finite())
    }

    fn mean(v: &[f32]) -> f64 {
        v.iter().map(|&x| x as f64).sum::<f64>() / v.len() as f64
    }

    fn std(v: &[f32]) -> f64 {
        let m = mean(v);
        (v.iter().map(|&x| (x as f64 - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }

    // ----------------------------------------------------------- vignette

    #[test]
    fn vignette_amount_zero_is_exact_noop() {
        let img = busy(41, 29);
        for style in 1..=3 {
            let v = Vignette {
                amount: 0.0,
                style,
                feather: 0.0,
                roundness: -100.0,
                highlights: 100.0,
                ..Default::default()
            };
            assert_eq!(vignetted(&img, &v).rgb, img.rgb);
        }
    }

    #[test]
    fn highlight_priority_corners_move_as_lightrooms() {
        // A dark grey corner (linear 0.045) under the default style, against
        // Lightroom Classic 16's corners of two trial raws (2026-12-12): -25
        // left it at 0.014 to 0.016, -50 at 0.003 to 0.004, +25 lifted it to
        // 0.39 to 0.55, and +100 made it white.
        let (w, h) = (101, 67);
        let corner = |amount: f64| vignetted(&flat(w, h, 0.045), &vig(amount)).get(0, 0)[1];
        let (m25, m50, p25, p100) = (corner(-25.0), corner(-50.0), corner(25.0), corner(100.0));
        assert!((0.012..0.019).contains(&m25), "-25: {m25}");
        assert!((0.002..0.006).contains(&m50), "-50: {m50}");
        assert!((0.39..0.55).contains(&p25), "+25: {p25}");
        assert!(p100 > 0.99, "+100: {p100}");
    }

    #[test]
    fn the_vignette_is_lightrooms() {
        // Lightroom Classic 16's flat and level charts (session
        // 11-detail-effects and 1a-synthetic, 2026-12-13), in linear light.
        let mask = |midpoint: f64, feather: f64, roundness: f64, x: usize, y: usize| {
            let v = Vignette {
                midpoint,
                feather,
                roundness,
                ..vig(-60.0)
            };
            VignetteMask::new(2049, 1537, &v, &k()).at(x, y)
        };
        let close = |got: f32, want: f32, by: f32| {
            assert!((got - want).abs() < by, "{got} for {want}");
        };
        // Along the diagonal, at a share `d` of the way to the corner.
        let along = |midpoint, feather, d: f64| {
            let at = |half: f64| (half * (1.0 + d)).round() as usize;
            mask(midpoint, feather, 0.0, at(1024.0), at(768.0))
        };
        for (d, want) in [
            (0.398, 0.033),
            (0.598, 0.225),
            (0.797, 0.764),
            (0.948, 0.988),
        ] {
            close(along(50.0, 50.0, d), want, 0.01);
        }
        for (d, want) in [(0.297, 0.109), (0.497, 0.508), (0.797, 0.973)] {
            close(along(0.0, 50.0, d), want, 0.012);
        }
        for (d, want) in [(0.698, 0.024), (0.897, 0.161), (0.948, 0.357)] {
            close(along(100.0, 50.0, d), want, 0.012);
        }
        for (d, want) in [(0.497, 0.057), (0.698, 0.302), (0.897, 0.757)] {
            close(along(50.0, 100.0, d), want, 0.012);
        }
        assert!(along(50.0, 0.0, 0.70) < 0.01 && along(50.0, 0.0, 0.715) > 0.99);
        // Roundness -100: 20 and 50 px in from the middle of a side, and from
        // a corner both ways.
        close(mask(50.0, 50.0, -100.0, 20, 768), 0.174, 0.015);
        close(mask(50.0, 50.0, -100.0, 50, 768), 0.020, 0.01);
        close(mask(50.0, 50.0, -100.0, 20, 20), 0.770, 0.015);
        close(mask(50.0, 50.0, -100.0, 130, 130), 0.0, 0.001);

        // What is left of grey at -60 where the mask is 0.469 and 0.95, and
        // HighlightContrast's share, by style.
        let left = |style: u8, highlights: f64, level: f32, m: f32| {
            let v = Vignette {
                style,
                highlights,
                ..vig(-60.0)
            };
            let p = vignette_plan(&v, &k(), (2049, 1537), 1.0).unwrap();
            let i = p.mask.table.iter().position(|t| *t >= m).unwrap();
            p.op.apply([level; 3], p.light[i])[1] / level
        };
        for level in [0.02, 0.2, 0.9] {
            close(left(2, 0.0, level, 0.469), 0.385, 0.02);
            close(left(2, 0.0, level, 0.95), 0.147, 0.02);
            close(left(3, 0.0, level, 0.469), 0.340, 0.02);
        }
        // At 0.35 it gives back 0.21 of the darkening, at 0.7 0.64.
        for (level, share) in [(0.1, 0.0), (0.348, 0.21), (0.7, 0.637)] {
            let plain = left(1, 0.0, level, 0.469);
            let kept = |hc: f64| (left(1, hc, level, 0.469) - plain) / (1.0 - plain);
            close(kept(100.0), share, 0.01);
            close(kept(50.0), share / 2.0, 0.01);
        }
        // Lightening adds light towards the sensor's white: at +50 on a raw
        // whose white is 3.93, where the mask is 0.63, black rises to 0.29.
        let p = vignette_plan(&vig(50.0), &k(), (2049, 1537), 3.93).unwrap();
        let i = p.mask.table.iter().position(|t| *t >= 0.635).unwrap();
        close(p.op.apply([0.0; 3], p.light[i])[1], 0.0774 * 3.93, 0.01);
    }

    #[test]
    fn vignette_centre_unchanged_corners_darker_or_brighter() {
        let (w, h) = (101, 67);
        let img = flat(w, h, 0.4);
        for style in 1..=3 {
            for (amount, darker) in [(-60.0, true), (60.0, false)] {
                let out = vignetted(
                    &img,
                    &Vignette {
                        style,
                        ..vig(amount)
                    },
                );
                assert_eq!(
                    out.get(w / 2, h / 2),
                    img.get(w / 2, h / 2),
                    "style {style}"
                );
                for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                    let c = out.get(x, y)[1];
                    if darker {
                        assert!(c < 0.4 * 0.6, "style {style} amount {amount}: {c}");
                    } else {
                        assert!(
                            c > 0.4 * 1.4 && c <= 1.0,
                            "style {style} amount {amount}: {c}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn vignette_is_four_fold_symmetric() {
        for (w, h) in [(64, 40), (65, 41), (30, 47)] {
            let img = flat(w, h, 0.5);
            for (style, roundness, feather) in [(1, 0.0, 50.0), (2, -100.0, 0.0), (3, 70.0, 100.0)]
            {
                let out = vignetted(
                    &img,
                    &Vignette {
                        style,
                        roundness,
                        feather,
                        midpoint: 30.0,
                        ..vig(-70.0)
                    },
                );
                for y in 0..h {
                    for x in 0..w {
                        let p = out.get(x, y);
                        assert_eq!(p, out.get(w - 1 - x, y));
                        assert_eq!(p, out.get(x, h - 1 - y));
                        assert_eq!(p, out.get(w - 1 - x, h - 1 - y));
                    }
                }
            }
        }
    }

    #[test]
    fn vignette_darkening_grows_monotonically_towards_the_corner() {
        let (w, h) = (120, 80);
        let out = vignetted(&flat(w, h, 0.5), &vig(-80.0));
        let mut last = f32::MAX;
        for i in 0..40 {
            // Along the diagonal from the centre to the top-left corner.
            let v = out.get(59 - (i * 59 / 39), 39 - (i * 39 / 39))[0];
            assert!(v <= last + 1e-6, "step {i}: {v} > {last}");
            last = v;
        }
    }

    #[test]
    fn larger_midpoint_confines_the_effect() {
        let (w, h) = (120, 80);
        let img = flat(w, h, 0.5);
        let darkening = |midpoint: f64| -> (f64, usize) {
            let out = vignetted(
                &img,
                &Vignette {
                    midpoint,
                    ..vig(-80.0)
                },
            );
            let lost: f64 = img
                .rgb
                .iter()
                .zip(&out.rgb)
                .map(|(a, b)| (a - b) as f64)
                .sum();
            let touched = img
                .rgb
                .chunks(3)
                .zip(out.rgb.chunks(3))
                .filter(|(a, b)| (a[0] - b[0]).abs() > 1e-4)
                .count();
            (lost, touched)
        };
        let (lost_lo, touched_lo) = darkening(10.0);
        let (lost_mid, touched_mid) = darkening(50.0);
        let (lost_hi, touched_hi) = darkening(90.0);
        assert!(
            lost_lo > lost_mid && lost_mid > lost_hi,
            "{lost_lo} {lost_mid} {lost_hi}"
        );
        assert!(touched_lo > touched_mid && touched_mid > touched_hi);
        // At Midpoint 0 the effect reaches far into the frame, but never the centre.
        let out = vignetted(
            &flat(121, 81, 0.5),
            &Vignette {
                midpoint: 0.0,
                feather: 100.0,
                ..vig(-100.0)
            },
        );
        assert_eq!(out.get(60, 40), [0.5, 0.5, 0.5]);
        assert!(out.get(75, 40)[0] < 0.5);
    }

    #[test]
    fn vignette_is_flat_at_the_centre_even_when_the_transition_starts_before_it() {
        // Midpoint 0 with Feather 100 starts the smoothstep before the centre.
        // The mirrored profile makes the darkening grow quadratically there
        // (doubling the distance quadruples it), not linearly like a cone.
        let mask = VignetteMask::new(
            2001,
            1335,
            &Vignette {
                midpoint: 0.0,
                feather: 100.0,
                ..vig(-100.0)
            },
            &k(),
        );
        assert!(mask.mirrored);
        let (cx, cy) = (1000, 667);
        assert_eq!(mask.at(cx, cy), 0.0);
        let (m1, m2) = (mask.at(cx + 20, cy), mask.at(cx + 40, cy));
        assert!(m1 > 0.0 && m2 / m1 > 3.5, "{m1} {m2}");
        // It still rises monotonically all the way to the corner, reaching ~1.
        let mut last = 0.0;
        for i in 0..=1000 {
            let m = mask.at(cx + i, cy + i * 667 / 1000);
            assert!(m >= last && m <= 1.0, "step {i}: {m} < {last}");
            last = m;
        }
        assert!(last > 0.95, "{last}");
    }

    #[test]
    fn feather_controls_edge_sharpness() {
        let (w, h) = (201, 135);
        let img = flat(w, h, 0.5);
        let max_step = |feather: f64| -> f32 {
            let out = vignetted(
                &img,
                &Vignette {
                    feather,
                    ..vig(-100.0)
                },
            );
            // Largest jump between neighbours along the diagonal, which every
            // Midpoint crosses (the default's edge passes the sides' middles).
            let at = |x: usize| out.get(x, x * (h - 1) / (w - 1))[0];
            (1..w)
                .map(|x| (at(x) - at(x - 1)).abs())
                .fold(0.0, f32::max)
        };
        let hard = max_step(0.0);
        let mid = max_step(50.0);
        let soft = max_step(100.0);
        assert!(hard > 0.1, "hard edge step {hard}");
        assert!(hard > 4.0 * mid && mid > soft, "{hard} {mid} {soft}");
    }

    #[test]
    fn highlight_contrast_protects_bright_corners() {
        let (w, h) = (90, 60);
        for style in [1, 2] {
            let corner = |value: f32, highlights: f64| -> f32 {
                let out = vignetted(
                    &flat(w, h, value),
                    &Vignette {
                        style,
                        highlights,
                        ..vig(-80.0)
                    },
                );
                out.get(0, 0)[1]
            };
            let bright_plain = corner(0.9, 0.0);
            let bright_protected = corner(0.9, 100.0);
            assert!(
                bright_protected > bright_plain + 0.2,
                "{bright_plain} {bright_protected}"
            );
            // The protection is mostly for bright areas: dark corners are darkened nearly as much.
            let dark_gain = corner(0.05, 100.0) / corner(0.05, 0.0);
            let bright_gain = bright_protected / bright_plain;
            assert!(bright_gain > dark_gain, "{bright_gain} {dark_gain}");
            // HighlightContrast does nothing for positive amounts.
            let pos = |hc: f64| {
                vignetted(
                    &flat(w, h, 0.3),
                    &Vignette {
                        style,
                        highlights: hc,
                        ..vig(60.0)
                    },
                )
                .rgb
            };
            assert_eq!(pos(0.0), pos(100.0));
        }
        // Paint Overlay has no highlight control.
        let paint = |hc: f64| {
            vignetted(
                &flat(w, h, 0.9),
                &Vignette {
                    style: 3,
                    highlights: hc,
                    ..vig(-80.0)
                },
            )
            .rgb
        };
        assert_eq!(paint(0.0), paint(100.0));
    }

    #[test]
    fn paint_overlay_keeps_negative_values_continuous() {
        // Out-of-gamut negative channels scale with the overlay instead of
        // snapping to 0 inside the mask.
        let img = Image::from_fn(80, 60, |_, _| [-0.02, 0.3, 0.5]);
        let out = vignetted(
            &img,
            &Vignette {
                style: 3,
                ..vig(-60.0)
            },
        );
        for p in out.rgb.chunks(3) {
            assert!(p[0] < 0.0 && p[0] >= -0.02, "{p:?}");
            assert!((p[0] / p[1] + 0.02 / 0.3).abs() < 1e-5, "{p:?}");
        }
    }

    #[test]
    fn roundness_moves_between_rectangle_ellipse_and_circle() {
        let (w, h) = (150, 100);
        let img = flat(w, h, 0.5);
        let out = |roundness: f64| {
            vignetted(
                &img,
                &Vignette {
                    roundness,
                    ..vig(-80.0)
                },
            )
        };
        let darkening = |o: &Image, x: usize, y: usize| 0.5 - o.get(x, y)[0];
        // Ellipse: the frame's own aspect, so the left and top edge midpoints match.
        let e = out(0.0);
        let (left, top) = (darkening(&e, 0, h / 2), darkening(&e, w / 2, 0));
        assert!((left - top).abs() < 0.01, "{left} {top}");
        // Circle: the long sides are further from the centre, so darker.
        let c = out(100.0);
        assert!(darkening(&c, 0, h / 2) > darkening(&c, w / 2, 0) + 0.03);
        // Rounded rectangle: edges are nearly as dark as the corners.
        let r = out(-100.0);
        let ratio = |o: &Image| darkening(o, w / 2, 0) / darkening(o, 0, 0);
        assert!(ratio(&r) > ratio(&e) + 0.1, "{} {}", ratio(&r), ratio(&e));
    }

    #[test]
    fn paint_overlay_reaches_black_and_white() {
        let (w, h) = (80, 60);
        let img = busy(w, h);
        let hard = |amount: f64| Vignette {
            style: 3,
            feather: 0.0,
            ..vig(amount)
        };
        let black = vignetted(&img, &hard(-100.0));
        let white = vignetted(&img, &hard(100.0));
        for c in black.get(0, 0) {
            assert!(c.abs() < 1e-6, "{c}");
        }
        for c in white.get(w - 1, h - 1) {
            assert!((c - 1.0).abs() < 1e-5, "{c}");
        }
    }

    #[test]
    fn color_priority_preserves_chromaticity() {
        let img = Image::from_fn(60, 40, |_, _| [0.5, 0.3, 0.1]);
        for amount in [-90.0, 70.0] {
            let out = vignetted(
                &img,
                &Vignette {
                    style: 2,
                    highlights: 50.0,
                    ..vig(amount)
                },
            );
            let p = out.get(0, 0);
            assert!((p[0] / p[1] - 5.0 / 3.0).abs() < 1e-4, "{p:?}");
            assert!((p[2] / p[1] - 1.0 / 3.0).abs() < 1e-4, "{p:?}");
            assert!(p[0] <= 1.0);
        }
    }

    #[test]
    fn vignette_is_resolution_independent() {
        let small = vignetted(&flat(60, 40, 0.5), &vig(-70.0));
        let large = vignetted(&flat(600, 400, 0.5), &vig(-70.0));
        for (fx, fy) in [(0.1, 0.1), (0.25, 0.5), (0.5, 0.2), (0.9, 0.8)] {
            let a = small.get((fx * 60.0) as usize, (fy * 40.0) as usize)[0];
            let b = large.get((fx * 600.0) as usize + 4, (fy * 400.0) as usize + 4)[0];
            assert!((a - b).abs() < 0.02, "({fx},{fy}) {a} vs {b}");
        }
    }

    #[test]
    fn vignette_stays_finite_on_edge_cases() {
        let cases = [
            flat(1, 1, 0.5),
            flat(2, 3, 0.5),
            flat(3, 2, 1.0),
            flat(17, 9, 0.0),
            flat(16, 16, 1.0),
            Image::from_fn(13, 7, |x, y| {
                [(x as f32 - 3.0) * 0.3, y as f32 * 0.4, -0.05]
            }),
        ];
        for img in &cases {
            for style in 1..=3 {
                for amount in [-100.0, -1.0, 1.0, 100.0] {
                    for (roundness, feather, midpoint) in
                        [(-100.0, 0.0, 0.0), (0.0, 50.0, 50.0), (100.0, 100.0, 100.0)]
                    {
                        let v = Vignette {
                            amount,
                            roundness,
                            feather,
                            midpoint,
                            highlights: 100.0,
                            style,
                        };
                        let out = vignetted(img, &v);
                        assert!(all_finite(&out), "{v:?} {}x{}", img.width, img.height);
                        assert_eq!(out.rgb, vignetted(img, &v).rgb, "deterministic");
                    }
                }
            }
        }
        // A 1x1 image is all centre: untouched.
        assert_eq!(vignetted(&cases[0], &vig(-100.0)).rgb, cases[0].rgb);
    }

    #[test]
    fn protected_exposure_is_monotonic_and_continuous() {
        for &(g, h) in &[
            (0.2f32, 0.0f32),
            (0.2, 1.0),
            (0.5, 0.3),
            (4.0, 1.0),
            (1.0, 0.7),
        ] {
            let mut last = f32::MIN;
            for i in -50..=150 {
                let v = i as f32 / 100.0;
                let y = protected_exposure(v, g, h);
                assert!(y.is_finite() && y >= last, "g {g} h {h} v {v}");
                last = y;
            }
            assert!((protected_exposure(0.0, g, h)).abs() < 1e-7);
        }
        assert_eq!(protected_exposure(0.37, 1.0, 0.5), 0.37);
        assert!((protected_exposure(1.0, 0.25, 1.0) - 1.0).abs() < 1e-6);
        assert!((protected_exposure(0.5, 0.25, 0.0) - 0.125).abs() < 1e-7);
    }

    #[test]
    fn priority_styles_move_values_above_one_the_right_way() {
        // Channels above 1 reach this stage (no clipping before effects): a darkening
        // vignette must never raise them and a lightening one never lower them.
        for &h in &[0.0f32, 0.3, 0.7, 1.0] {
            for &(g, darken) in &[(0.177f32, true), (0.5, true), (2.0, false), (4.0, false)] {
                for i in -50..=300 {
                    let v = i as f32 / 100.0;
                    let y = protected_exposure(v, g, h);
                    if v >= 0.0 && darken {
                        assert!(y <= v + 1e-6, "g {g} h {h}: {v} -> {y}");
                    } else if v >= 0.0 {
                        assert!(y >= v - 1e-6, "g {g} h {h}: {v} -> {y}");
                    } else {
                        // Negative (out-of-gamut) values scale like a gain.
                        assert!((y - v * g).abs() < 1e-6, "g {g} h {h}: {v} -> {y}");
                    }
                }
            }
        }
        let img = Image::from_fn(40, 30, |_, _| [1.2, 0.3, 0.1]);
        for style in [1, 2] {
            for (amount, darker) in [(-100.0, true), (100.0, false)] {
                let out = vignetted(
                    &img,
                    &Vignette {
                        style,
                        feather: 0.0,
                        highlights: 100.0,
                        ..vig(amount)
                    },
                );
                let p = out.get(0, 0);
                if darker {
                    assert!(
                        p[0] <= 1.2 && p[1] <= 0.3 && p[2] <= 0.1,
                        "style {style}: {p:?}"
                    );
                } else {
                    assert!(
                        p[0] >= 1.2 && p[1] >= 0.3 && p[2] >= 0.1,
                        "style {style}: {p:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn nan_highlight_contrast_stays_finite() {
        let img = flat(30, 20, 0.6);
        for style in [1, 2] {
            let out = vignetted(
                &img,
                &Vignette {
                    style,
                    highlights: f64::NAN,
                    ..vig(-80.0)
                },
            );
            assert!(all_finite(&out), "style {style}");
            assert!(out.get(0, 0)[0] < 0.6);
        }
    }

    #[test]
    fn hard_edge_stays_inside_the_frame_at_every_midpoint() {
        // Amount -100 always darkens the corner, whatever Midpoint, Feather and
        // Roundness: Feather only softens the edge, it never switches it on.
        for (w, h) in [(600, 400), (6000, 4000), (31, 17)] {
            for midpoint in [0.0, 50.0, 100.0] {
                for feather in [0.0, 1.0, 10.0, 100.0] {
                    for roundness in [-100.0, 0.0, 100.0] {
                        let v = Vignette {
                            midpoint,
                            feather,
                            roundness,
                            ..vig(-100.0)
                        };
                        let m = VignetteMask::new(w, h, &v, &k()).at(0, 0);
                        assert!(m > 0.5, "{w}x{h} {v:?}: corner mask {m}");
                        if feather == 0.0 {
                            assert!(m > 0.99, "{w}x{h} {v:?}: corner mask {m}");
                        }
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------- grain

    #[test]
    fn grain_amount_zero_is_exact_noop() {
        let img = busy(37, 23);
        assert_eq!(grained(&img, &grain(0.0)).rgb, img.rgb);
    }

    #[test]
    fn grain_is_deterministic_and_seeded() {
        let img = flat(64, 48, 0.3);
        let a = grained(&img, &grain(60.0));
        let b = grained(&img, &grain(60.0));
        assert_eq!(a.rgb, b.rgb);
        let c = grained(
            &img,
            &Grain {
                seed: 8,
                ..grain(60.0)
            },
        );
        let differing = a.rgb.iter().zip(&c.rgb).filter(|(x, y)| x != y).count();
        assert!(differing > a.rgb.len() * 9 / 10, "{differing}");
    }

    #[test]
    fn grain_preserves_mean_brightness() {
        let ramp = Image::from_fn(400, 300, |x, _| {
            let v = x as f32 / 399.0;
            [v, v * 0.8, v * 0.6]
        });
        for img in [flat(300, 200, 0.18), flat(300, 200, 0.6), ramp] {
            for (size, roughness) in [(25.0, 50.0), (0.0, 0.0), (100.0, 100.0)] {
                let out = grained(
                    &img,
                    &Grain {
                        size,
                        roughness,
                        ..grain(100.0)
                    },
                );
                // The mean of the encoded values, which the grain is added to.
                let encoded =
                    |i: &Image| mean(&i.rgb.iter().map(|&v| srgb_encode(v)).collect::<Vec<_>>());
                let (m0, m1) = (encoded(&img), encoded(&out));
                assert!(((m1 - m0) / m0).abs() < 0.005, "{m0} -> {m1}");
            }
        }
    }

    #[test]
    fn grain_deviation_grows_with_amount() {
        let img = flat(200, 150, 0.2);
        let devs: Vec<f64> = [10.0, 25.0, 50.0, 100.0]
            .iter()
            .map(|&a| std(&grained(&img, &grain(a)).rgb))
            .collect();
        assert!(devs[0] > 0.0);
        for pair in devs.windows(2) {
            assert!(pair[1] > pair[0] * 1.5, "{devs:?}");
        }
    }

    /// Neighbour-difference energy relative to the total variance (2 for white noise).
    fn high_frequency_ratio(v: &[f32], w: usize) -> f64 {
        let m = mean(v);
        let var: f64 = v.iter().map(|&x| (x as f64 - m).powi(2)).sum::<f64>() / v.len() as f64;
        let mut diff = 0.0;
        let mut count = 0;
        for row in v.chunks(w) {
            for x in 1..w {
                diff += ((row[x] - row[x - 1]) as f64).powi(2);
                count += 1;
            }
        }
        diff / count as f64 / var
    }

    #[test]
    fn larger_grain_has_less_high_frequency_energy() {
        // Through the public path: 1200 x 800 is 0.2x the reference's linear size.
        let (w, h) = (1200, 800);
        let img = flat(w, h, 0.18);
        let hf = |size: f64| {
            let out = grained(
                &img,
                &Grain {
                    size,
                    ..grain(50.0)
                },
            );
            high_frequency_ratio(&out.luminance(), w)
        };
        let (small, large) = (hf(0.0), hf(100.0));
        assert!(large < 0.7 * small, "{small} {large}");
        // On the field itself, at explicit sigmas.
        let field = |sigma| high_frequency_ratio(&grain_field(300, 200, sigma, 0.5, 3), 300);
        let (f1, f2, f4) = (field(1.0), field(2.0), field(4.0));
        assert!(f1 > f2 && f2 > f4, "{f1} {f2} {f4}");
    }

    #[test]
    fn roughness_adds_coarse_structure() {
        // Low-frequency share: variance left after a wide blur of the unit-variance field.
        let coarse_share = |r: f32| {
            let f = grain_field(256, 256, 1.5, r, 11);
            let blurred = gaussian_blur(&f, 256, 256, 6.0);
            std(&blurred)
        };
        assert!(coarse_share(1.0) > 2.0 * coarse_share(0.0));
    }

    #[test]
    fn grain_field_is_normalised() {
        // Normalised by its expected variance, so the sample statistics match up
        // to sampling error, across both blur paths (exact kernel and box passes).
        for (sigma, r) in [(0.0, 0.5), (0.6, 0.0), (1.2, 0.5), (2.0, 1.0), (4.5, 0.3)] {
            let f = grain_field(600, 400, sigma, r, 42);
            assert!(
                mean(&f).abs() < 0.03,
                "sigma {sigma} r {r}: mean {}",
                mean(&f)
            );
            assert!(
                (std(&f) - 1.0).abs() < 0.03,
                "sigma {sigma} r {r}: std {}",
                std(&f)
            );
        }
        // The noise itself has mean exactly 0 and the documented variance.
        let key = mix64(5);
        let white: Vec<f32> = (0..200_000)
            .map(|i| hash_noise(i % 500, i / 500, key))
            .collect();
        assert!(mean(&white).abs() < 0.005);
        assert!((std(&white).powi(2) - WHITE_VARIANCE).abs() < 0.005);
        assert!(white.iter().all(|&v| v > -1.0 && v < 1.0));
        assert_eq!(hash_noise(-3, -7, key), hash_noise(-3, -7, key));
        assert_ne!(hash_noise(-3, 7, key), hash_noise(3, 7, key));
    }

    #[test]
    fn grain_tiles_join_seamlessly() {
        // The field depends only on (x, y, seed): any tiling gives the same values.
        // Every value is summed in the same order, so the tiles are bit-identical.
        for (sigma, scale, r) in [
            (1.0, 1.0, 0.5),
            (0.0, 1.0, 0.0),
            (3.5, 1.0, 0.0),
            (2.0, 0.3, 1.0),
        ] {
            let field = GrainField::new(sigma, scale, r, 9, &k());
            let (w, h) = (90, 70);
            let whole = field.tile(5, 11, w, h);
            let (sx, sy) = (37, 23);
            for (x0, y0, tw, th) in [(0, 0, sx, sy), (sx, 0, w - sx, sy), (0, sy, sx, h - sy)] {
                let part = field.tile(5 + x0, 11 + y0, tw, th);
                for j in 0..th {
                    for i in 0..tw {
                        let (a, b) = (part[j * tw + i], whole[(y0 + j) * w + x0 + i]);
                        assert_eq!(a, b, "sigma {sigma} ({i},{j})");
                    }
                }
            }
        }
    }

    #[test]
    fn grain_has_no_edge_streaks() {
        // Edge clamping would inflate the deviation along the borders; the
        // procedural margin keeps the border statistics the same as inside.
        let (w, h) = (400, 300);
        for sigma in [1.0, 4.0] {
            let f = grain_field(w, h, sigma, 0.0, 17);
            let border: Vec<f32> = (0..h).flat_map(|y| [f[y * w], f[y * w + w - 1]]).collect();
            let inner: Vec<f32> = (0..h).map(|y| f[y * w + w / 2]).collect();
            let ratio = std(&border) / std(&inner);
            assert!((ratio - 1.0).abs() < 0.25, "sigma {sigma}: {ratio}");
        }
    }

    #[test]
    fn grain_blur_matches_the_reference_gaussian() {
        // The tile-local blur is the same Gaussian as `filters::gaussian_blur`
        // (exact-kernel path) away from the clamped frame edges.
        for (sigma, r) in [(0.8f32, 0.0f32), (1.2, 0.5), (2.5, 1.0)] {
            let field = GrainField::new(sigma, 1.0, r, 21, &k());
            let (w, h, m) = (60usize, 50usize, field.margin);
            let (pw, ph) = (w + 2 * m, h + 2 * m);
            let noise: Vec<[f32; 2]> = (0..pw * ph)
                .map(|i| {
                    hash_noises(
                        (i % pw) as i64 - m as i64,
                        (i / pw) as i64 - m as i64,
                        field.seed_key,
                    )
                })
                .collect();
            let banded: Vec<f32> = noise.iter().map(|n| field.band * n[0]).collect();
            let mixed: Vec<f32> = noise
                .iter()
                .map(|n| field.band * n[0] + field.soft * n[1])
                .collect();
            let fine = gaussian_blur(&mixed, pw, ph, sigma);
            let coarse = gaussian_blur(&banded, pw, ph, sigma * std::f32::consts::SQRT_2);
            let tile = field.tile(0, 0, w, h);
            for y in 0..h {
                for x in 0..w {
                    let i = (y + m) * pw + x + m;
                    let expected = fine[i] - coarse[i];
                    let got = tile[y * w + x];
                    assert!(
                        (got - expected).abs() < 1e-4,
                        "sigma {sigma} ({x},{y}): {got} {expected}"
                    );
                }
            }
        }
    }

    /// Box average of a `w × h` plane over `f × f` blocks.
    fn box_down(v: &[f32], w: usize, h: usize, f: usize) -> Vec<f32> {
        let (dw, dh) = (w / f, h / f);
        let mut out = vec![0.0f32; dw * dh];
        for y in 0..dh * f {
            for x in 0..dw * f {
                out[(y / f) * dw + x / f] += v[y * w + x] / (f * f) as f32;
            }
        }
        out
    }

    #[test]
    fn grain_strength_is_resolution_independent() {
        // A render at a reduced size has the grain of the reference render box-averaged
        // to that size (what a viewer sees when the full render is scaled down).
        let k = k();
        for size in [0.0, 25.0, 100.0] {
            let sigma_ref = grain_sigma(size, 1.0, &k);
            for r in [0.0f32, 0.5, 1.0] {
                let full = GrainField::new(sigma_ref, 1.0, r, 5, &k);
                let reference = full.tile(0, 0, 1024, 1024);
                let expected = (full.variance as f64).sqrt();
                assert!(
                    (std(&reference) / expected - 1.0).abs() < 0.05,
                    "size {size} r {r}"
                );
                for f in [2usize, 4] {
                    let averaged = std(&box_down(&reference, 1024, 1024, f));
                    let field = GrainField::new(sigma_ref, 1.0 / f as f32, r, 6, &k);
                    let n = 1024 / f;
                    let direct = std(&field.tile(0, 0, n, n));
                    assert!(
                        (direct / averaged - 1.0).abs() < 0.1,
                        "size {size} r {r} 1/{f}: direct {direct} vs averaged reference {averaged}"
                    );
                    // The field's own variance is the one the grain op is told about.
                    assert!((direct / (field.variance as f64).sqrt() - 1.0).abs() < 0.06);
                }
            }
        }
        // Through the public path, with grain coarse enough (10 px at the reference)
        // that the larger test render still resolves it: the small render matches
        // the larger one averaged down to the same size.
        let coarse = EffectsStrengths {
            grain_sigma_min_px: 10.0,
            ..k
        };
        let g = Grain {
            size: 0.0,
            ..grain(100.0)
        };
        let render = |w, h| {
            let mut img = flat(w, h, 0.18);
            apply_grain(&mut img, &g, &coarse);
            img.luminance()
        };
        let (large, small) = (render(1200, 800), render(300, 200));
        let (a, b) = (std(&box_down(&large, 1200, 800, 4)), std(&small));
        assert!((b / a - 1.0).abs() < 0.15, "{a} {b}");
    }

    /// Deviation of the encoded values.
    fn encoded_std(img: &Image) -> f64 {
        std(&img.rgb.iter().map(|&v| srgb_encode(v)).collect::<Vec<_>>())
    }

    #[test]
    fn grain_is_the_same_on_every_channel_and_at_every_tone() {
        // Lightroom adds one noise to the encoded red, green and blue, as strong
        // in the shadows as in the midtones and the highlights.
        let coloured = Image::from_fn(120, 80, |_, _| [0.4, 0.2, 0.1]);
        let out = grained(&coloured, &grain(50.0));
        let before = [0.4, 0.2, 0.1].map(srgb_encode);
        for p in out.rgb.chunks(3) {
            let n = [0, 1, 2].map(|c| srgb_encode(p[c]) - before[c]);
            assert!((n[0] - n[1]).abs() < 1e-4 && (n[2] - n[1]).abs() < 1e-4);
        }
        let dev = |v: f32| encoded_std(&grained(&flat(120, 80, v), &grain(50.0)));
        let (dark, mid, bright) = (dev(0.01), dev(0.18), dev(0.8));
        assert!((dark / mid - 1.0).abs() < 0.02, "{dark} {mid}");
        assert!((bright / mid - 1.0).abs() < 0.02, "{bright} {mid}");
    }

    #[test]
    fn grain_is_as_strong_and_as_large_as_lightrooms() {
        // Lightroom Classic 16 at Amount 100 (trial, 2026-12-12): deviation of
        // the encoded values and correlation of neighbouring pixels, by the
        // photo's size in pixels, GrainSize and Roughness.
        for (w, h, size, roughness, deviation, neighbours) in [
            (2048, 1536, 0.0, 50.0, 0.180, -0.17),
            (2048, 1536, 50.0, 50.0, 0.089, 0.30),
            (2048, 1536, 100.0, 50.0, 0.0615, 0.65),
            (2048, 1536, 25.0, 0.0, 0.220, -0.09),
            (2048, 1536, 25.0, 100.0, 0.1305, 0.35),
            (6048, 4024, 25.0, 50.0, 0.066, 0.57),
            (6720, 4480, 25.0, 50.0, 0.063, 0.63),
        ] {
            let k = k();
            let sigma = grain_sigma(size, grain_scale(w, h), &k);
            let f = GrainField::new(sigma, 1.0, roughness / 100.0, 3, &k).tile(0, 0, 512, 512);
            let got = (std(&f), 1.0 - high_frequency_ratio(&f, 512) / 2.0);
            assert!(
                (got.0 / deviation - 1.0).abs() < 0.05 && (got.1 - neighbours).abs() < 0.05,
                "{w}x{h} size {size} roughness {roughness}: {got:?}"
            );
        }
    }

    #[test]
    fn shrunken_grain_is_as_soft_as_lightrooms_exports() {
        // Lightroom's 1024 px exports of a 30 MP and a 25 MP raw at the default
        // Size and Roughness: neighbouring pixels are correlated by 0.19.
        for (scale, shrink) in [(1.12f32, 1024.0 / 6720.0), (1.02, 1024.0 / 6000.0)] {
            let sigma = grain_sigma(25.0, scale, &k());
            let f = GrainField::new(sigma, shrink, 0.5, 3, &k()).tile(0, 0, 512, 512);
            let neighbours = 1.0 - high_frequency_ratio(&f, 512) / 2.0;
            assert!((neighbours - 0.19).abs() < 0.03, "{shrink}: {neighbours}");
        }
    }

    #[test]
    fn grain_size_scales_with_resolution() {
        // Lightroom's grain grows with the photo, from a blur every size has.
        let k = k();
        assert_eq!(grain_scale(6000, 4000), 1.0);
        let by_size = |scale| grain_sigma(25.0, scale, &k) - k.grain_sigma_floor_px as f32;
        assert!((by_size(1.0) / by_size(0.5) - 2.0).abs() < 1e-5);
        assert!(grain_sigma(100.0, 1.0, &k) > grain_sigma(25.0, 1.0, &k));
    }

    #[test]
    fn grain_stays_finite_on_edge_cases() {
        let cases = [
            flat(1, 1, 0.5),
            flat(2, 3, 0.5),
            flat(3, 2, 0.0),
            flat(31, 17, 0.0),
            flat(31, 17, 1.0),
            Image::from_fn(9, 5, |x, y| [(x as f32 - 3.0) * 0.4, y as f32 * 0.5, -0.02]),
        ];
        for img in &cases {
            for (size, roughness) in [(0.0, 0.0), (25.0, 50.0), (100.0, 100.0)] {
                let g = Grain {
                    size,
                    roughness,
                    ..grain(100.0)
                };
                let out = grained(img, &g);
                assert!(all_finite(&out), "{g:?} {}x{}", img.width, img.height);
                assert_eq!(out.rgb, grained(img, &g).rgb, "deterministic");
            }
        }
        // Black and white get grain too, as in Lightroom, and never go below 0.
        let (black, white) = (
            grained(&cases[3], &grain(100.0)),
            grained(&cases[4], &grain(100.0)),
        );
        assert!(black.rgb.iter().all(|&v| v >= 0.0) && black.rgb.iter().any(|&v| v > 0.0));
        assert!(white.rgb.iter().any(|&v| v < 1.0));
    }

    #[test]
    fn strengths_round_trip_through_json() {
        let k = k();
        let json = serde_json::to_string(&k).unwrap();
        assert_eq!(serde_json::from_str::<EffectsStrengths>(&json).unwrap(), k);
        let partial: EffectsStrengths = serde_json::from_str(r#"{"grain_strength": 0.5}"#).unwrap();
        assert_eq!(partial.grain_strength, 0.5);
        assert_eq!(partial.vignette_dark_root, k.vignette_dark_root);
    }

    /// Timing on a 24 MP frame: `cargo test --release -p amb-engine -- --ignored --nocapture effects`.
    #[test]
    #[ignore]
    fn effects_timing_24mp() {
        let mut img = busy(6000, 4000);
        for style in 1..=3 {
            let t = std::time::Instant::now();
            apply_vignette(
                &mut img,
                &Vignette {
                    style,
                    roundness: if style == 2 { -50.0 } else { 0.0 },
                    ..vig(-50.0)
                },
                &k(),
            );
            println!(
                "vignette style {style}: {:.0} ms",
                t.elapsed().as_secs_f64() * 1e3
            );
        }
        for size in [25.0, 100.0] {
            let t = std::time::Instant::now();
            apply_grain(
                &mut img,
                &Grain {
                    size,
                    ..grain(50.0)
                },
                &k(),
            );
            println!(
                "grain size {size}: {:.0} ms",
                t.elapsed().as_secs_f64() * 1e3
            );
        }
        assert!(all_finite(&img));
    }
}
