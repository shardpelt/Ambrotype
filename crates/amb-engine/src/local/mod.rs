// SPDX-License-Identifier: GPL-3.0-or-later
//! Texture and Clarity: one local Laplacian filter ([`laplacian`]), as
//! measured on Lightroom's own renders (ours, not Adobe's code; the fit is in
//! docs/lightroom-findings.md, "The local Laplacian behind Texture and
//! Clarity").
//!
//! It runs on scene-linear light, before the base tone curve, on
//! `u = log2(Y + floor)`, `Y` the ProPhoto luminance. What the filter adds to
//! `u` gives the pixel's change in stops ([`laplacian::Remap::stops`]), the
//! same for R, G and B, so hue and saturation stay.
//!
//! - **Texture** takes the finest levels of the pyramid, both ways alike:
//!   the same ones whatever the photo's size, so fewer on a shrunk copy
//!   ([`LocalStrengths::at_scale`]).
//! - **Positive Clarity** takes every level, up to the whole photo.
//! - **Negative Clarity** takes the fine and middle ones, with a remap wide
//!   enough to soften across strong edges, and leaves the deep shadows alone.
//!   Its floor is large, so it evens out light rather than stops and the
//!   photo doesn't get darker. Both fade out towards white.
//!
//! How many levels Clarity takes follows the photo's size ([`LocalStrengths`]
//! gives them at 24 MP). The last level counts in part, so a preview shows
//! what the export will.
//!
//! **Two halves.** The [`SPLIT`] finest levels are worked out on the picture
//! itself and reach a few pixels times their size. The rest come from a small
//! grid, each cell the mean light of a block of `2^SPLIT` pixels ([`Coarse`]).
//! A region render takes that half from a small copy of the whole photo, which
//! gives nearly the same means.
//!
//! A rendered picture has nothing above white, so there the change is limited
//! to the room its brightest channel has left; a raw's highlights are the base
//! curve's to roll off.
//!
//! The helpers on encoded luminance and the guided filter ([`guided`]) are
//! what Highlights and Shadows ([`crate::local_tone`]) work with.

use std::borrow::Cow;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::buffer::{Image, Tile, luminance_weights};

mod guided;
pub mod laplacian;

pub use guided::GuidedPlan;
pub(crate) use guided::{GuidedBase, guided_reach, scaled_radius};
use laplacian::{NO_BRIGHT, NO_DARK, Plane, Remap};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LocalContrast {
    pub texture: f64,
    pub clarity: f64,
}

impl LocalContrast {
    pub fn is_neutral(&self) -> bool {
        self.texture == 0.0 && self.clarity == 0.0
    }
}

/// Tunable constants, fitted to Lightroom Classic 16 on ten raws and the edges
/// chart (2026-12-13). Clarity's levels are counted at 24 MP (6000 × 4000) and
/// follow the photo's size; Texture's are counted in the photo's own pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalStrengths {
    /// Light added before the logarithm, so deep shadows and noise near
    /// black hardly count as detail. Negative Clarity has its own.
    pub floor: f32,
    /// Texture's range (stops), its levels, and its strength at ±100.
    pub texture_sigma: f32,
    pub texture_levels: f32,
    pub texture_gain: f32,
    /// Positive Clarity's, with the power its strength follows the slider by.
    pub clarity_sigma: f32,
    pub clarity_levels: f32,
    pub clarity_gain: f32,
    pub clarity_power: f32,
    /// Negative Clarity's, with its floor ([`Remap::of_light`]).
    pub clarity_soften_floor: f32,
    pub clarity_soften_sigma: f32,
    pub clarity_soften_levels: f32,
    pub clarity_soften: f32,
    pub clarity_soften_power: f32,
    /// Where Clarity fades by brightness ([`Remap::level`]): its negative
    /// side in the dark ([`Remap::dark`]), both near white
    /// ([`Remap::bright`]).
    pub clarity_soften_dark: [f32; 2],
    pub clarity_bright: [f32; 2],
    pub clarity_soften_bright: [f32; 2],
}

impl LocalStrengths {
    /// The same strengths for a copy of the photo whose pixels are `shrunk`
    /// of the photo's own wide ([`crate::raw::CameraImage::shrunk`]).
    pub fn at_scale(self, shrunk: f32) -> LocalStrengths {
        LocalStrengths {
            texture_levels: self.texture_levels - shrunk.max(1.0).log2(),
            ..self
        }
    }
}

impl Default for LocalStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: LocalStrengths = LocalStrengths {
    floor: 0.001,
    texture_sigma: 1.0,
    texture_levels: 4.55,
    texture_gain: 0.6,
    clarity_sigma: 1.0,
    clarity_levels: 10.55,
    clarity_gain: 0.94,
    clarity_power: 0.95,
    clarity_soften_floor: 0.3,
    clarity_soften_sigma: 2.5,
    clarity_soften_levels: 6.65,
    clarity_soften: 0.645,
    clarity_soften_power: 0.79,
    // Light of 0.002 and 0.09.
    clarity_soften_dark: [-1.725, -1.36],
    clarity_bright: [-2.4, -0.2],
    // Light of 0.46 and 0.97.
    clarity_soften_bright: [-0.4, 0.35],
};

/// Diagonal of the 24 MP (6000 × 4000) reference frame.
pub(crate) const REFERENCE_DIAGONAL: f32 = 7211.1025;

/// How many of the finest levels are worked out on the picture itself: all of
/// Texture's, and a region render starts on a multiple of `2^SPLIT` pixels.
pub const SPLIT: usize = 6;

/// Light beyond this (ten stops above white) or not finite is a broken pixel:
/// it passes through, and its neighbours see black there.
pub const MAX_LIGHT: f32 = 1024.0;

/// A slider moves this far at most, whatever a file says.
const MAX_SLIDER: f64 = 100.0;

/// Below this display-linear luminance a tone change fades from an RGB ratio
/// (hue preserving) to a neutral offset, so near-black noise is not amplified
/// into strong colour.
pub const RATIO_KNEE_Y: f32 = 1e-3;

/// Encoded luminance is clamped to ±this before filtering (and NaN replaced
/// by 0), so one non-finite or absurd pixel cannot poison the running sums of
/// the box filters across its row and column. Pixels at or beyond the bound
/// (encoded 4 ≈ 25× white) pass through unchanged.
pub const LEVEL_BOUND: f32 = 4.0;

/// The guided filters run on copies subsampled so that their box radius is
/// about this many low-resolution pixels (He & Sun's fast guided filter). More
/// = closer to the exact filter (less rim at hard edges), slower.
pub(crate) const GUIDED_LOW_RES_RADIUS: f32 = 10.0;

/// sRGB decode table on 0..1 (linear interpolation error < 1e-8).
pub(crate) const DECODE_LUT_SIZE: usize = 8193;

/// Image-size scale relative to the 24 MP reference (by diagonal).
pub fn reference_scale(width: usize, height: usize) -> f32 {
    (width as f32).hypot(height as f32) / REFERENCE_DIAGONAL
}

/// The remaps of `p` at `scale`, each with its strength per level.
fn remaps(p: &LocalContrast, k: &LocalStrengths, scale: f32) -> Vec<Remap> {
    let mut out = Vec::new();
    let sized = |levels: f32| (levels + scale.max(1e-6).log2()).clamp(0.0, 24.0);
    let plain = Remap {
        floor: k.floor.max(1e-6),
        of_light: false,
        sigma: 1.0,
        strength: Vec::new(),
        dark: NO_DARK,
        bright: NO_BRIGHT,
    };
    let mut add = |slider: f64, levels: f32, gain: f32, power: f32, remap: Remap| {
        let s = (slider.clamp(-MAX_SLIDER, MAX_SLIDER) / 100.0) as f32;
        let amount = gain * s.signum() * s.abs().powf(power);
        // The coarsest level counts in part, so the filter's reach grows
        // smoothly with the photo.
        let strength: Vec<f32> = (0..levels.ceil() as usize)
            .map(|i| amount * (levels - i as f32).min(1.0))
            .collect();
        if amount != 0.0 && !strength.is_empty() {
            out.push(Remap { strength, ..remap });
        }
    };
    if p.texture != 0.0 {
        let levels = k.texture_levels.clamp(0.0, SPLIT as f32);
        let remap = Remap {
            sigma: k.texture_sigma,
            ..plain.clone()
        };
        add(p.texture, levels, k.texture_gain, 1.0, remap);
    }
    if p.clarity > 0.0 {
        let (levels, gain, power) = (k.clarity_levels, k.clarity_gain, k.clarity_power);
        let remap = Remap {
            sigma: k.clarity_sigma,
            bright: k.clarity_bright,
            ..plain
        };
        add(p.clarity, sized(levels), gain, power, remap);
    } else if p.clarity < 0.0 {
        let levels = sized(k.clarity_soften_levels);
        let remap = Remap {
            floor: k.clarity_soften_floor.max(1e-6),
            of_light: true,
            sigma: k.clarity_soften_sigma,
            dark: k.clarity_soften_dark,
            bright: k.clarity_soften_bright,
            ..plain
        };
        add(
            p.clarity,
            levels,
            k.clarity_soften,
            k.clarity_soften_power,
            remap,
        );
    }
    out
}

/// What the coarse levels add over a whole photo, before [`Remap::stops`].
#[derive(Debug, Clone, PartialEq)]
pub struct Coarse {
    /// How many cells the photo spans, the last one in part.
    pub cells: [f32; 2],
    pub width: usize,
    pub height: usize,
    pub sums: Vec<f32>,
}

/// Texture and Clarity as numbers, for both backends: where the picture sits
/// in the photo, and what each half of the levels does.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalPlan {
    pub tile: Tile,
    /// Texture's and Clarity's, whichever are set.
    pub remaps: Vec<Remap>,
    /// Levels worked out on the picture ([`SPLIT`], fewer on a draft's); the
    /// ones after them on the grid.
    pub split: usize,
    /// The coarse half when it is known already (a region render's).
    pub given: Option<Coarse>,
    /// Limit brightening to the room below white (a rendered picture).
    pub limit: bool,
}

impl LocalPlan {
    /// The plan for a picture at `tile` of a photo whose size is `scale`
    /// times the reference, or `None` when it does nothing.
    pub fn new(
        p: &LocalContrast,
        k: &LocalStrengths,
        tile: &Tile,
        scale: f32,
        given: Option<&Coarse>,
        limit: bool,
    ) -> Option<LocalPlan> {
        let remaps = remaps(p, k, scale);
        if remaps.is_empty() || tile.full_width == 0 || tile.full_height == 0 {
            return None;
        }
        // A coarse half made for this photo at another size (a draft's) still
        // says where its levels start.
        let split = match given {
            Some(g) => {
                let cell = tile.full_width as f32 / g.cells[0].max(1e-3);
                (cell.max(1.0).log2().round() as usize).min(SPLIT)
            }
            None => SPLIT,
        };
        Some(LocalPlan {
            tile: *tile,
            remaps,
            split,
            given: given.cloned(),
            limit,
        })
    }

    /// How strong `remap`'s levels on the picture itself are.
    pub fn fine<'a>(&self, remap: &'a Remap) -> &'a [f32] {
        &remap.strength[..self.split.min(remap.strength.len())]
    }

    /// Whether `remap` has levels on the grid. Only Clarity does.
    pub fn is_coarse(&self, remap: &Remap) -> bool {
        remap.strength.len() > self.split
    }

    /// What the coarse levels add, from the mean light of the grid's cells
    /// (`width × height`); `None` when no level is that coarse.
    pub fn coarse_from(&self, light: &[f32], width: usize, height: usize) -> Option<Coarse> {
        let remap = self.remaps.iter().find(|r| self.is_coarse(r))?;
        let cell = (1usize << self.split) as f32;
        let u = Plane {
            w: width,
            h: height,
            v: light.iter().map(|&y| remap.level(y)).collect(),
        };
        Some(Coarse {
            cells: [
                self.tile.full_width as f32 / cell,
                self.tile.full_height as f32 / cell,
            ],
            width,
            height,
            sums: laplacian::change(&u, remap, &remap.strength[self.split..]).v,
        })
    }

    /// The grid's size for the whole photo.
    pub fn grid(&self) -> (usize, usize) {
        let cell = 1usize << self.split;
        (
            self.tile.full_width.div_ceil(cell),
            self.tile.full_height.div_ceil(cell),
        )
    }

    /// The coarse half measured on `light`, the luminance of the whole photo
    /// at any size; `None` when no level is that coarse.
    fn measure(&self, light: &Plane) -> Option<Coarse> {
        if light.v.is_empty() || !self.remaps.iter().any(|r| self.is_coarse(r)) {
            return None;
        }
        let (gw, gh) = self.grid();
        let cell = (1usize << self.split) as f32;
        let means = cell_means(
            light,
            (gw, cell * light.w as f32 / self.tile.full_width as f32),
            (gh, cell * light.h as f32 / self.tile.full_height as f32),
        );
        self.coarse_from(&means, gw, gh)
    }
}

/// The mean of `p` over a grid of `(cells, pixels per cell)` each way
/// (fractional: a pixel on a border counts in part on both sides).
fn cell_means(p: &Plane, across: (usize, f32), down: (usize, f32)) -> Vec<f32> {
    // Each cell's first pixel and the weights from there.
    let spans = |(n, size): (usize, f32), len: usize| -> Vec<(usize, Vec<f32>)> {
        (0..n)
            .map(|j| {
                let a = (j as f32 * size).min(len as f32 - 0.01).max(0.0);
                let b = ((j + 1) as f32 * size).clamp(a + 0.005, len as f32);
                let (first, last) = (a as usize, (b.ceil() as usize).clamp(1, len));
                let w: Vec<f32> = (first..last)
                    .map(|x| ((b.min((x + 1) as f32) - a.max(x as f32)) / (b - a)).max(0.0))
                    .collect();
                (first, w)
            })
            .collect()
    };
    let (xs, ys) = (spans(across, p.w), spans(down, p.h));
    let mut out = vec![0.0f32; xs.len() * ys.len()];
    out.par_chunks_mut(xs.len())
        .zip(&ys)
        .for_each(|(row, (y0, wy))| {
            for (dy, &wy) in wy.iter().enumerate() {
                let src = &p.v[(y0 + dy) * p.w..][..p.w];
                for (o, (x0, wx)) in row.iter_mut().zip(&xs) {
                    *o += wy * src[*x0..].iter().zip(wx).map(|(v, w)| v * w).sum::<f32>();
                }
            }
        });
    out
}

/// Cubic B-spline samples and weights of pixel `x` (of the whole photo,
/// `full` pixels) on a grid of `n` samples spanning `cells` cells.
#[inline]
fn spline(x: usize, full: usize, cells: f32, n: usize) -> ([usize; 4], [f32; 4]) {
    let c = (x as f32 + 0.5) * cells / full as f32 - 0.5;
    let i = c.floor();
    let f = c - i;
    let g = 1.0 - f;
    let at = |d: i32| (i as i32 + d).clamp(0, n as i32 - 1) as usize;
    (
        [at(-1), at(0), at(1), at(2)],
        [
            g * g * g / 6.0,
            (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0,
            (3.0 * g * g * g - 6.0 * g * g + 4.0) / 6.0,
            f * f * f / 6.0,
        ],
    )
}

impl Coarse {
    /// Add it to `row`, row `y` of the picture at `tile`.
    fn add_row(&self, tile: &Tile, y: usize, row: &mut [f32]) {
        let (ys, wy) = spline(tile.y + y, tile.full_height, self.cells[1], self.height);
        // The grid's four rows blended, then along the row.
        let line: Vec<f32> = (0..self.width)
            .map(|x| {
                (0..4)
                    .map(|j| wy[j] * self.sums[ys[j] * self.width + x])
                    .sum()
            })
            .collect();
        for (x, d) in row.iter_mut().enumerate() {
            let (xs, wx) = spline(tile.x + x, tile.full_width, self.cells[0], self.width);
            *d += (0..4).map(|i| wx[i] * line[xs[i]]).sum::<f32>();
        }
    }
}

/// Luminance for the filter: 0 for what isn't light.
fn light(px: &[f32], lw: [f32; 3]) -> f32 {
    let y = lw[0] * px[0] + lw[1] * px[1] + lw[2] * px[2];
    if y.is_finite() && y < MAX_LIGHT {
        y.max(0.0)
    } else {
        0.0
    }
}

fn light_plane(img: &Image) -> Plane {
    let lw = luminance_weights();
    Plane {
        w: img.width,
        h: img.height,
        v: img.rgb.par_chunks(3).map(|c| light(c, lw)).collect(),
    }
}

/// `2^stops` for a pixel whose brightest channel is `max`, kept to the room
/// below white when `limit` is set.
fn gain(stops: f32, max: f32, limit: bool, lut: &[f32]) -> f32 {
    let g = stops.exp2();
    if !limit || stops <= 0.0 || max <= 0.0 {
        return g;
    }
    if max >= 1.0 {
        return 1.0;
    }
    let e = srgb_encode(max);
    decode_level(lut, e + headroom_limit(e, srgb_encode(max * g) - e)) / max
}

/// Apply Texture and Clarity in place to a rendered picture (display-linear,
/// white at 1), as large as its photo.
pub fn apply(img: &mut Image, p: &LocalContrast, k: &LocalStrengths) {
    apply_in(img, p, k, &Tile::of(img), None, true);
}

/// As [`apply`], with an explicit spatial scale (1.0 = the 24 MP reference).
/// Useful for previews of a larger original and for tests on small images.
pub fn apply_scaled(img: &mut Image, p: &LocalContrast, k: &LocalStrengths, scale: f32) {
    let k = &k.at_scale(1.0 / scale.max(1e-6));
    if let Some(plan) = LocalPlan::new(p, k, &Tile::of(img), scale, None, true) {
        apply_plan(img, &plan);
    }
}

/// Apply Texture and Clarity to `img` at `tile` of its photo. `given`: the
/// coarse half, as [`measure`] found it on the whole photo. `limit`: a
/// rendered picture ([`LocalPlan::limit`]).
pub fn apply_in(
    img: &mut Image,
    p: &LocalContrast,
    k: &LocalStrengths,
    tile: &Tile,
    given: Option<&Coarse>,
    limit: bool,
) {
    if let Some(plan) = plan(p, k, tile, (img.width, img.height), given, limit) {
        apply_plan(img, &plan);
    }
}

/// [`apply_in`]'s plan for a picture of this size.
pub fn plan(
    p: &LocalContrast,
    k: &LocalStrengths,
    tile: &Tile,
    size: (usize, usize),
    given: Option<&Coarse>,
    limit: bool,
) -> Option<LocalPlan> {
    let scale = tile.scale();
    // A part of a photo whose whole nobody measured stands for itself.
    let tile = match given {
        Some(_) => *tile,
        None => Tile::whole(size.0, size.1),
    };
    LocalPlan::new(p, k, &tile, scale, given, limit)
}

/// The coarse half of `p`'s change, measured on `img`: a whole photo, or a
/// small copy of the one that is `full` pixels.
pub fn measure(
    img: &Image,
    p: &LocalContrast,
    k: &LocalStrengths,
    full: (usize, usize),
) -> Option<Coarse> {
    let tile = Tile::whole(full.0, full.1);
    LocalPlan::new(p, k, &tile, tile.scale(), None, false)?.measure(&light_plane(img))
}

/// Run `plan` on the CPU.
pub fn apply_plan(img: &mut Image, plan: &LocalPlan) {
    if img.pixel_count() == 0 {
        return;
    }
    let w = img.width;
    let light = light_plane(img);
    let coarse = match &plan.given {
        Some(g) => Some(Cow::Borrowed(g)),
        None => plan.measure(&light).map(Cow::Owned),
    };
    let mut change = vec![0.0f32; light.v.len()];
    for remap in &plan.remaps {
        let u = Plane {
            v: light.v.par_iter().map(|&y| remap.level(y)).collect(),
            ..light
        };
        let mut sum = laplacian::change(&u, remap, plan.fine(remap));
        let coarse = coarse.as_ref().filter(|_| plan.is_coarse(remap));
        change
            .par_chunks_mut(w)
            .zip(sum.v.par_chunks_mut(w))
            .zip(light.v.par_chunks(w))
            .enumerate()
            .for_each(|(y, ((change, sum), light))| {
                if let Some(c) = coarse {
                    c.add_row(&plan.tile, y, sum);
                }
                for ((d, &s), &y) in change.iter_mut().zip(sum.iter()).zip(light) {
                    *d += remap.stops(y, s);
                }
            });
    }
    let lut: Vec<f32> = (0..DECODE_LUT_SIZE)
        .map(|i| srgb_decode(i as f32 / (DECODE_LUT_SIZE - 1) as f32))
        .collect();
    let lw = luminance_weights();
    img.rgb
        .par_chunks_mut(3 * w)
        .zip(change.par_chunks(w))
        .for_each(|(row, change)| {
            for (px, &stops) in row.chunks_exact_mut(3).zip(change) {
                let y = lw[0] * px[0] + lw[1] * px[1] + lw[2] * px[2];
                if stops == 0.0 || !px.iter().all(|c| c.is_finite()) || y.abs() >= MAX_LIGHT {
                    continue;
                }
                let g = gain(stops, px[0].max(px[1]).max(px[2]), plan.limit, &lut);
                px.iter_mut().for_each(|c| *c *= g);
            }
        });
}

/// How far (pixels) Texture and Clarity reach at `scale`, once the coarse
/// half is known ([`measure`]).
pub fn reach(p: &LocalContrast, k: &LocalStrengths, scale: f32) -> usize {
    let fine = remaps(p, k, scale).iter().map(|r| r.strength.len()).max();
    laplacian::reach(fine.unwrap_or(0).min(SPLIT))
}

/// Whether part of a photo needs [`measure`] on the whole for `p`: Clarity's
/// levels go up to the photo's size, Texture's stay fine.
pub fn needs_whole(p: &LocalContrast) -> bool {
    p.clarity != 0.0
}

/// Encoded luminance for filtering: finite and within ±[`LEVEL_BOUND`].
pub(crate) fn filter_level(y: f32) -> f32 {
    let v = srgb_encode(y);
    if v.is_nan() {
        0.0
    } else {
        v.clamp(-LEVEL_BOUND, LEVEL_BOUND)
    }
}

/// sRGB decode of an encoded level, by table on 0..1.
pub(crate) fn decode_level(lut: &[f32], v: f32) -> f32 {
    if (0.0..=1.0).contains(&v) {
        lookup(lut, v)
    } else {
        srgb_decode(v)
    }
}

/// Largest luminance a brightening by `d` (encoded) may reach without pushing
/// the brightest channel past white: the luminance ratio scales every channel,
/// so a saturated colour with a mid-grey luminance would otherwise clip in
/// one channel (and the caller's clamp would shift its hue). The brightest
/// channel gets the same headroom limit as luminance, in its own encoded
/// level. Neutral pixels (and the near-black offset range) are not limited.
pub(crate) fn channel_cap(px: &[f32], lw: [f32; 3], d: f32, lut: &[f32]) -> f32 {
    let y = lw[0] * px[0] + lw[1] * px[1] + lw[2] * px[2];
    let m = px[0].max(px[1]).max(px[2]);
    if y < RATIO_KNEE_Y || m <= y {
        return f32::INFINITY;
    }
    let mc = srgb_encode(m);
    y * (decode_level(lut, mc + headroom_limit(mc, d)) / m)
}

/// Scale a working-space pixel to luminance `y_new`: by the RGB ratio (hue and
/// saturation preserving) above [`RATIO_KNEE_Y`], blending to a neutral offset
/// towards black. Both give luminance exactly `y_new`.
pub(crate) fn apply_luminance(px: &mut [f32], lw: [f32; 3], y_new: f32) {
    let y = lw[0] * px[0] + lw[1] * px[1] + lw[2] * px[2];
    if y >= RATIO_KNEE_Y {
        let ratio = y_new / y;
        px.iter_mut().for_each(|c| *c *= ratio);
    } else {
        let t = (y / RATIO_KNEE_Y).max(0.0);
        let ratio = if y > 0.0 { y_new / y } else { 1.0 };
        let offset = y_new - y;
        px.iter_mut().for_each(|c| {
            let shifted = *c + offset;
            *c = shifted + t * (*c * ratio - shifted);
        });
    }
}

/// Smooth saturation `x / sqrt(1 + x²)`: slope 1 at 0, tends to ±1. A cheaper
/// stand-in for tanh (no transcendental call in the per-pixel loop).
fn sat(x: f32) -> f32 {
    x / (1.0 + x * x).sqrt()
}

/// Soft-limit a change `d` of encoded luminance `l` to the room left before
/// white (for brightening) or black (for darkening): `room · sat(d / room)`.
/// Slope 1 for small changes, never crossing 0 or 1.
pub(crate) fn headroom_limit(l: f32, d: f32) -> f32 {
    let room = if d > 0.0 { 1.0 - l } else { l };
    if room <= 0.0 {
        0.0
    } else {
        room * sat(d / room)
    }
}

pub(crate) use crate::math::{srgb_decode, srgb_encode};

pub(crate) fn lookup(lut: &[f32], v: f32) -> f32 {
    let pos = v.clamp(0.0, 1.0) * (lut.len() - 1) as f32;
    let i = (pos as usize).min(lut.len() - 2);
    let f = pos - i as f32;
    lut[i] + (lut[i + 1] - lut[i]) * f
}

#[cfg(test)]
mod fit_tests;
#[cfg(test)]
mod tests;
