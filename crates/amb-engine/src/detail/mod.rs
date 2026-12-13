// SPDX-License-Identifier: GPL-3.0-or-later
//! Detail panel: sharpening and noise reduction.
//!
//! Interface contract (pipeline/ depends on it):
//! - both run on the display-linear ProPhoto image near the end of the
//!   pipeline (noise reduction first, then sharpening);
//! - parameters use Camera Raw units and ranges (see the field docs);
//! - each is an exact no-op at its neutral values (amount 0) and keeps values finite.
//!
//! **Model v1 (ours, not Adobe's).** Camera Raw's sharpening and noise
//! reduction are closed source; what is known (docs/research/05 §12–13) is that
//! sharpening works on luminance only, with an edge mask (Masking), and that noise
//! reduction is edge-preserving smoothing in an opponent space that adapts to
//! how noisy the image is (the same Color 25 default is used at every ISO).
//! Every operator here works on *encoded* values (the sRGB transfer, as for the
//! curves in pipeline/mod.rs), where shot noise and edge contrast are roughly
//! uniform, and writes back to the linear image as a luminance ratio
//! (sharpening, luminance NR) or with the luminance held fixed (colour NR), so
//! none of them shifts hue or puts colour fringes on edges.
//!
//! **Sharpening** (`Sharpness`, `SharpenRadius`, `SharpenDetail`, `SharpenEdgeMasking`),
//! fitted to Lightroom's renders (2026-12-13, sharpen.rs):
//! 1. `L` = encoded luminance. Undoing a Gaussian blur of `SharpenRadius` pixels
//!    multiplies each frequency by exp(c·(1 − G)), G the blur's response; c is in
//!    proportion to Amount, grows with Detail and falls with Radius. A polynomial
//!    of 2 to 5 blurs stands for the exponential.
//! 2. The change fades in the shadows and bends into a limit, at most about 0.17
//!    and less near white and black: halos stay small at any setting.
//! 3. *Masking* builds a mask from the gradient magnitude of a lightly blurred
//!    `L`, softened so it covers the overshoot shoulders of an edge. 0 sharpens
//!    everywhere (no mask is computed), 100 only the strongest edges.
//!
//! **Noise estimate** (both NR operators). There is no camera noise profile at
//! this stage, so the noise is measured on the image: over 16×16-pixel tiles,
//! the power of a fine-scale noise signal (Haar diagonal detail of `L` for
//! luminance; the residual left after chroma smoothing for colour), and per
//! band of encoded luminance a low percentile of the tile powers. Flat tiles
//! show pure noise and textured tiles read higher, so the percentile tracks the
//! noise and not the texture; clipped tiles are skipped. A small floor keeps the
//! sliders effective on very clean images. The colour residual sees all colour
//! structure finer than the filter, so when no tile is flat (colour texture
//! filling the frame) its estimate is capped by a multiple of one that is
//! blind to stripes, edges and gradients in any of four directions (the least
//! of the Haar diagonal and the two diagonal differences of 2×2 blocks, at
//! full and at low resolution). Fine random colour texture with no flat
//! area left anywhere cannot be told from colour noise and is treated as noise.
//!
//! **Luminance noise reduction** (`LuminanceSmoothing`, `...Detail`, `...Contrast`):
//! 1. Self-guided filters on `L` at two scales, 1 and 3 pixels. The guided
//!    filter's regularisation `eps` is `(gain · σ_noise(L))²`, so regions whose
//!    local variance is below a multiple of the measured noise are flattened and
//!    stronger edges kept; a higher *Detail* lowers the gain.
//! 2. The slider blends the smoothed picture in, as Lightroom's does.
//! 3. *Contrast* adds back a little of a low-pass of what was removed.
//!
//! **Colour noise reduction** (`ColorNoiseReduction`, `...Detail`, `...Smoothness`):
//! 1. Chroma = encoded R, G, B minus encoded luminance (three opponent channels).
//! 2. A box-downscaled copy (fixed factor 4) is smoothed with a guided filter
//!    steered by encoded luminance; the radius grows with the slider and
//!    Smoothness (both reach larger blotches). Its
//!    linear coefficients are upsampled and applied to the full-resolution
//!    luminance (He & Sun's fast guided filter), so smoothed chroma follows
//!    full-resolution luminance edges.
//! 3. *Detail* decides per pixel how much of the full-resolution residual `r`
//!    (original minus smoothed chroma) survives: a garrote
//!    `r·max(0, 1 − (τ/e)^p)`, where `e` is the RMS residual of the pixel's 8
//!    neighbours and `τ` a multiple of the measured residual noise that falls
//!    as Detail rises. Noise is removed; colour edges, thin colour lines and
//!    colour texture well above the noise (isoluminant red/green boundaries,
//!    grass against soil in a clean frame) are kept, while an isolated speckle,
//!    however saturated, has no support among its neighbours and goes. Detail
//!    0 keeps nothing (bleeds), high Detail lets some noise through.
//! 4. Each pixel is rebuilt from the new chroma and rescaled to its original
//!    linear luminance, so colour NR never changes brightness.
//!
//! All radii are in the photo's own pixels: noise and sharpening act at the
//! sensor's pixel scale, as Lightroom's do at 100%. On a shrunk copy (a preview)
//! they shrink with it.
//! None is rounded to whole pixels (box windows take fractional edge taps), so
//! every output changes continuously with its sliders. Non-finite pixels are left as they
//! are and cannot spread: they enter the filters as their neighbours' mean
//! (sharpening), a bounded stand-in (luminance NR) or not at all (colour NR).
//! Camera Raw's defaults (Sharpness 40, Color 25) run on every render, so the
//! default path is kept to a few streaming full-resolution passes with no
//! full-size blur: ≈1.0 s per 24 MP frame on 4 cores from cold (0.25 s
//! sharpening, 0.65 s colour NR), see `timing_24mp_defaults`; Luminance NR
//! (off by default) adds ≈1.4 s.
//! Every constant lives in [`DetailStrengths`] for the calibration harness to
//! fit against Lightroom sweeps (docs/lightroom-trial-plan.md).

use std::sync::OnceLock;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::buffer::{Image, luminance_weights};
use crate::filters::{gaussian_by, gaussian_reach};
use crate::math::points;

mod color_nr;
mod luminance_nr;
mod noise;
mod sharpen;
mod util;

pub use color_nr::*;
pub use luminance_nr::*;
use noise::*;
pub use sharpen::*;
use util::*;

/// `Sharpness` 0..150, `SharpenRadius` 0.5..3.0, `SharpenDetail` 0..100, `SharpenEdgeMasking` 0..100.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sharpening {
    pub amount: f64,
    pub radius: f64,
    pub detail: f64,
    pub masking: f64,
}

impl Default for Sharpening {
    /// Camera Raw's defaults for raw files.
    fn default() -> Self {
        Sharpening {
            amount: 40.0,
            radius: 1.0,
            detail: 25.0,
            masking: 0.0,
        }
    }
}

/// `LuminanceSmoothing`, `LuminanceNoiseReductionDetail`, `LuminanceNoiseReductionContrast`,
/// `ColorNoiseReduction`, `ColorNoiseReductionDetail`, `ColorNoiseReductionSmoothness`; all 0..100.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseReduction {
    pub luminance: f64,
    pub luminance_detail: f64,
    pub luminance_contrast: f64,
    pub color: f64,
    pub color_detail: f64,
    pub color_smoothness: f64,
    /// How many of the photo's own pixels one pixel of this picture stands for
    /// ([`crate::raw::CameraImage::shrunk`]): a preview is smoothed over the same
    /// part of the scene as the photo.
    pub shrunk: f64,
}

impl Default for NoiseReduction {
    /// Camera Raw's defaults for raw files.
    fn default() -> Self {
        NoiseReduction {
            luminance: 0.0,
            luminance_detail: 50.0,
            luminance_contrast: 0.0,
            color: 25.0,
            color_detail: 50.0,
            color_smoothness: 50.0,
            shrunk: 1.0,
        }
    }
}

/// Tunable constants. Fitted later against Lightroom sweeps; these are starting
/// values. "Encoded" means sRGB-transfer-encoded luminance or chroma (0..1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailStrengths {
    /// Sharpening's strength as a multiple of Lightroom's.
    pub sharpen_gain: f64,
    /// Its Gaussian sigma, in pixels per pixel of `SharpenRadius`.
    pub sharpen_sigma_per_radius: f64,
    /// Masking: Gaussian pre-blur (pixels) before the gradient is taken.
    pub mask_blur_sigma: f64,
    /// Masking: Gaussian sigma (pixels) softening the mask so it covers an
    /// edge's overshoot shoulders.
    pub mask_smooth_sigma: f64,
    /// Largest luminance ratio applied to one pixel (sharpening and luminance
    /// NR); any further brightening is added as neutral grey, so near-black
    /// pixels do not have their colour noise multiplied.
    pub max_luminance_ratio: f64,

    /// Noise estimate: percentile (0..1) of the tile noise powers within one
    /// luminance band that is taken as that band's noise power. Low values
    /// pick the flattest tiles; textured tiles read higher.
    pub noise_percentile: f64,

    /// Luminance NR: noise sigma (encoded) added to the measured one, so the
    /// slider still smooths a very clean image.
    pub luminance_noise_floor: f64,
    /// Luminance NR: smoothing threshold at Detail 50 in multiples of the
    /// noise sigma. The guided filter's eps is the square of threshold · sigma.
    pub luminance_noise_gain: f64,
    /// Luminance NR Detail: what the threshold is multiplied by at Detail 0, and
    /// divided by at 100.
    pub luminance_detail_range: f64,
    /// Luminance NR: fine-scale guided-filter radius (the photo's own pixels).
    pub luminance_radius: f64,
    /// Luminance NR: coarse-scale radius as a multiple of the fine radius.
    pub luminance_coarse_radius: f64,
    /// Luminance NR: coarse-scale eps as a multiple of the fine eps.
    pub luminance_coarse_eps: f64,
    /// Luminance NR Contrast: Gaussian sigma (pixels) of the low-pass of the
    /// removed signal that is added back.
    pub luminance_contrast_sigma: f64,
    /// Luminance NR Contrast: share of that low-pass added back at Contrast 100
    /// (Lightroom's slider does next to nothing: 3 % of the change on edges).
    pub luminance_contrast_restore: f64,

    /// Colour NR: residual noise sigma (encoded chroma) added to the measured
    /// one, so a perfectly clean image still gets a non-zero Detail threshold.
    pub color_noise_floor: f64,
    /// Colour NR: ceiling on the measured residual noise sigma, in multiples of
    /// a second chroma noise estimate that is blind to texture running along
    /// the horizontal, vertical or diagonal directions (the least of three
    /// 2×2-block detail signals, at full resolution and on the downscaled
    /// chroma, which sees noise correlated over a few pixels). The residual
    /// holds colour texture too, so in a frame with no flat tiles its
    /// percentile reads texture; the ceiling keeps such texture. On real raws
    /// the second estimate reads ≈ 0.9–1.5× the residual one, so 2 leaves
    /// their noise estimate alone.
    pub color_noise_ceiling: f64,
    /// Colour NR: smoothing radius as a multiple of Lightroom's.
    pub color_radius: f64,
    /// Colour NR: guided-filter eps (encoded luminance squared). Luminance
    /// structure with a variance well above it steers the chroma.
    pub color_guide_eps: f64,
    /// Colour NR: largest |slope| of chroma against luminance the guided filter
    /// may use. Near weak luminance edges the slope can get large and would
    /// copy full-resolution luminance noise into the chroma.
    pub color_guide_max_slope: f64,
    /// Colour NR Detail: garrote threshold on the neighbourhood RMS residual, in
    /// residual noise sigmas, at Detail 100 ...
    pub color_detail_threshold: f64,
    /// ... times `(detail / 100)^-power` below that (nothing kept at Detail 0).
    pub color_detail_power: f64,
    /// Colour NR Detail: garrote exponent `p` in `r·max(0, 1 − (τ/|r|)^p)`; 2 is
    /// the classic non-negative garrote, larger values approach a hard
    /// threshold (edges kept more fully, noise just above `τ` too).
    pub color_garrote_power: f64,
    /// Colour NR Detail: relative rise of that threshold at Color 100.
    pub color_threshold_per_strength: f64,
    /// Colour NR: unused, kept so that older calibration files still load. It
    /// used to pick the downscale factor from the radius, which made the output
    /// jump where the factor changed; the factor is now `color_max_downscale`.
    pub color_low_res_radius: f64,
    /// Colour NR: downscale factor of the guided filter's low-resolution pass
    /// (rounded, 1..64, at most the image's smaller side). Fixed, so the output
    /// changes continuously with the sliders; the low-resolution radius is the
    /// full-resolution one divided by it (fractional box windows).
    pub color_max_downscale: f64,
}

impl Default for DetailStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: DetailStrengths = DetailStrengths {
    sharpen_gain: 1.0,
    sharpen_sigma_per_radius: 1.0,
    mask_blur_sigma: 1.33,
    mask_smooth_sigma: 1.5,
    max_luminance_ratio: 4.0,

    noise_percentile: 0.15,

    luminance_noise_floor: 0.001,
    luminance_noise_gain: 2.2,
    luminance_detail_range: 2.0,
    luminance_radius: 1.0,
    luminance_coarse_radius: 3.0,
    luminance_coarse_eps: 0.1,
    luminance_contrast_sigma: 2.0,
    luminance_contrast_restore: 0.03,

    color_noise_floor: 0.002,
    color_noise_ceiling: 2.0,
    color_radius: 1.0,
    color_guide_eps: 1e-3,
    color_guide_max_slope: 2.0,
    color_detail_threshold: 1.25,
    color_detail_power: 1.0,
    color_garrote_power: 4.0,
    color_threshold_per_strength: 0.5,
    color_low_res_radius: 2.0,
    color_max_downscale: 4.0,
};

/// Linear luminance below which a pixel is too dark to scale; changes are
/// added as neutral grey instead (sharpening, luminance NR) or skipped (colour NR).
const MIN_SCALE_Y: f32 = 1e-6;

/// Encoded luminance is centred on this value inside the guided filters, which
/// keeps their running sums small and their variances accurate in `f32`.
const CENTRE: f32 = 0.5;

/// Linear luminance is clamped to ±this before it is encoded (and so are the
/// channels averaged by the colour-NR downscale): an extreme highlight then
/// acts like a bright point instead of swamping the running sums of the box
/// filters. Non-finite pixels are left as they are and skipped by the filters.
const MAX_LINEAR: f32 = 1e3;

/// Upper bounds on pixel quantities derived from [`DetailStrengths`], so a
/// runaway calibration value can neither exhaust memory nor stall a render.
const MAX_SHARPEN_SIGMA: f64 = 10.0;
const MAX_BLUR_SIGMA: f64 = 32.0;
const MAX_LUMINANCE_RADIUS: f64 = 64.0;
const MAX_COLOR_RADIUS: f64 = 256.0;
const MAX_DOWNSCALE: f64 = 64.0;

/// How far (pixels) noise reduction reaches: a pixel's result depends only on
/// the image within this distance, apart from the noise level, which is
/// measured over the whole image.
pub fn noise_reduction_reach(p: &NoiseReduction, k: &DetailStrengths) -> usize {
    let mut reach = 0;
    if p.luminance > 0.0 && p.luminance.is_finite() {
        let (r_fine, r_coarse) = luminance_radii(p, k);
        let guided = |r: f64| 2 * (r.ceil() as usize + 1);
        reach += guided(r_fine)
            + guided(r_coarse)
            + gaussian_reach(k.luminance_contrast_sigma.clamp(0.0, MAX_BLUR_SIGMA) as f32);
    }
    if p.color > 0.0 && p.color.is_finite() {
        let (radius, factor) = color_radius(p, k);
        let r_low = radius / factor as f64;
        reach += (2 * (r_low.ceil() as usize + 1) + 2) * factor + 2;
    }
    reach
}

/// Noise reduction: luminance first (it cleans the guide), then colour.
pub fn apply_noise_reduction(img: &mut Image, p: &NoiseReduction, k: &DetailStrengths) {
    if img.width == 0 || img.height == 0 {
        return;
    }
    if p.luminance > 0.0 && p.luminance.is_finite() {
        luminance_noise_reduction(img, p, k);
    }
    if p.color > 0.0 && p.color.is_finite() {
        color_noise_reduction(img, p, k);
    }
}

#[cfg(test)]
mod tests;
