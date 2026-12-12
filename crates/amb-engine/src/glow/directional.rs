// SPDX-License-Identifier: GPL-3.0-or-later
//! Glow styles that spread light along a line: Motion (a smear in the colour
//! of the light) and Streak (long thin lines from the brightest points, in
//! neutral light). Both use [`directional_blur`].

use rayon::prelude::*;

use super::*;

/// Longest half-length, in pixels, blurred at full size; a longer one is
/// blurred on a smaller copy of the plane, so the cost stays flat.
const MAX_TAPS: f32 = 32.0;
/// Motion's strength at 100.
const MOTION_GAIN: f32 = 1.0;
/// Streak's strength at 100, and how much longer than Motion's its lines are.
const STREAK_GAIN: f32 = 0.5;
const STREAK_LENGTH: f32 = 3.0;
/// Softness 100 falls off as `exp(-FALLOFF * (x / half_length)^2)`.
const SOFT_FALLOFF: f32 = 3.0;

/// Where a 1-D kernel step goes in the image, for `angle` in degrees
/// (0 = along x, 90 = along y).
fn step(angle: f64) -> (f32, f32) {
    let a = (angle as f32).to_radians();
    (a.cos(), a.sin())
}

/// Bilinear read of `p` (`w` × `h`) at pixel-centre coordinates, edges held.
pub(super) fn sample(p: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let top = p[y0 * w + x0] * (1.0 - fx) + p[y0 * w + x1] * fx;
    let bot = p[y1 * w + x0] * (1.0 - fx) + p[y1 * w + x1] * fx;
    top * (1.0 - fy) + bot * fy
}

/// Blur `plane` along `angle` with a kernel of half-length `half_len`
/// pixels. `softness` 0..1: 0 is a flat, hard-ended kernel, 1 a gaussian
/// falloff. `origin` is the plane's top-left pixel in the full output, so a
/// region render lines its downscaled blocks up with the full render's.
pub(super) fn directional_blur(
    plane: &[f32],
    (w, h): (usize, usize),
    origin: (usize, usize),
    half_len: f32,
    angle: f64,
    softness: f32,
) -> Vec<f32> {
    let f = if half_len > MAX_TAPS {
        (half_len / MAX_TAPS).ceil() as usize
    } else {
        1
    };
    let (ox, oy) = (origin.0 % f, origin.1 % f);
    let (cw, ch) = ((w + ox).div_ceil(f), (h + oy).div_ceil(f));
    // Box-downscale, blocks aligned to the full output's grid.
    let mut sums = vec![0.0f32; cw * ch];
    let mut counts = vec![0.0f32; cw * ch];
    for y in 0..h {
        for x in 0..w {
            let i = ((y + oy) / f) * cw + (x + ox) / f;
            sums[i] += plane[y * w + x];
            counts[i] += 1.0;
        }
    }
    let coarse: Vec<f32> = sums.iter().zip(&counts).map(|(s, n)| s / n).collect();
    // The 1-D kernel in coarse pixels.
    let l = half_len / f as f32;
    let n = l.floor() as i32;
    let weights: Vec<f32> = (-n..=n)
        .map(|k| {
            let u = k as f32 / l.max(1e-6);
            1.0 + (((-SOFT_FALLOFF * u * u).exp()) - 1.0) * softness
        })
        .collect();
    let total: f32 = weights.iter().sum();
    let (dx, dy) = step(angle);
    let blurred: Vec<f32> = (0..cw * ch)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % cw) as f32, (i / cw) as f32);
            let mut acc = 0.0;
            for (j, wt) in weights.iter().enumerate() {
                let k = (j as i32 - n) as f32;
                acc += wt * sample(&coarse, cw, ch, x + k * dx, y + k * dy);
            }
            acc / total
        })
        .collect();
    // Bilinear back up to this plane's pixels.
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_exact_mut(w)
        .enumerate()
        .for_each(|(y, row)| {
            let v = (y + oy) as f32 / f as f32 + 0.5 / f as f32 - 0.5;
            for (x, o) in row.iter_mut().enumerate() {
                let u = (x + ox) as f32 / f as f32 + 0.5 / f as f32 - 0.5;
                *o = sample(&blurred, cw, ch, u, v);
            }
        });
    out
}

/// Motion's half-length and Streak's, in this image's pixels, from the
/// bloom radius at the same Size.
pub(super) fn lengths(bloom_sigma: f32) -> (f32, f32) {
    let l = 3.0 * bloom_sigma;
    (l, STREAK_LENGTH * l)
}

/// Add Motion (`img` smeared along Direction, in its own colour) and Streak
/// (neutral lines from the brightest points). `bloom_sigma` is the bloom
/// blur's sigma at this Size, pixels.
pub(super) fn apply_directional(img: &mut Image, g: &Glow, bloom_sigma: f32, tile: &Tile) {
    let (w, h) = (img.width, img.height);
    let lum = crate::buffer::luminance_weights();
    let (motion_len, streak_len) = lengths(bloom_sigma);
    let origin = (tile.x, tile.y);
    let softness = (g.softness.clamp(0.0, 100.0) / 100.0) as f32;
    let weight = |p: &[f32]| {
        let y = lum[0] * p[0] + lum[1] * p[1] + lum[2] * p[2];
        crate::math::smoothstep(range_threshold(BLOOM_THRESHOLD, g.range), 1.0, y)
    };
    let mut add = vec![0.0f32; w * h * 3];
    if g.motion > 0.0 {
        let k = MOTION_GAIN * (g.motion.clamp(0.0, 100.0) / 100.0) as f32;
        for c in 0..3 {
            let src: Vec<f32> = img
                .rgb
                .par_chunks_exact(3)
                .map(|p| p[c] * weight(p))
                .collect();
            let b = directional_blur(&src, (w, h), origin, motion_len, g.direction, softness);
            add.par_chunks_exact_mut(3)
                .zip(b.par_iter())
                .for_each(|(a, v)| a[c] += k * v);
        }
    }
    if g.streak > 0.0 {
        let k = STREAK_GAIN * (g.streak.clamp(0.0, 100.0) / 100.0) as f32;
        let src: Vec<f32> = img
            .rgb
            .par_chunks_exact(3)
            .map(|p| {
                let wt = weight(p);
                (lum[0] * p[0] + lum[1] * p[1] + lum[2] * p[2]) * wt * wt
            })
            .collect();
        let b = directional_blur(&src, (w, h), origin, streak_len, g.direction, softness);
        add.par_chunks_exact_mut(3)
            .zip(b.par_iter())
            .for_each(|(a, v)| a.iter_mut().for_each(|a| *a += k * v));
    }
    img.rgb
        .par_iter_mut()
        .zip(add.par_iter())
        .for_each(|(p, a)| *p += a);
}
