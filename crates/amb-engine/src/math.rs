// SPDX-License-Identifier: GPL-3.0-or-later
//! Small numeric helpers shared by the pipeline's stages.

use rayon::prelude::*;

/// 0 below `e0`, 1 above `e1`, a smooth S between. Equal edges give a
/// step at `e0`.
#[inline]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if e1 <= e0 {
        return if x >= e0 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// [`smoothstep`] in `f64`.
#[inline]
pub fn smoothstep_f64(e0: f64, e1: f64, x: f64) -> f64 {
    if e1 <= e0 {
        return if x >= e0 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `rgb` (interleaved, `width × height`) shrunk by averaging blocks of
/// `factor × factor`; a picture thinner than `factor` keeps one pixel there
/// (its whole width or height is the block). Returns the new size and pixels.
pub(crate) fn block_average(
    rgb: &[f32],
    width: usize,
    height: usize,
    factor: usize,
) -> (usize, usize, Vec<f32>) {
    let factor = factor.max(1);
    let (w, h) = ((width / factor).max(1), (height / factor).max(1));
    let mut out = vec![0.0f32; w * h * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        let (y0, y1) = (y * factor, (y * factor + factor).min(height));
        for x in 0..w {
            let (x0, x1) = (x * factor, (x * factor + factor).min(width));
            let mut acc = [0.0f32; 3];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = (sy * width + sx) * 3;
                    acc[0] += rgb[i];
                    acc[1] += rgb[i + 1];
                    acc[2] += rgb[i + 2];
                }
            }
            let n = ((y1 - y0) * (x1 - x0)).max(1) as f32;
            row[x * 3..x * 3 + 3].copy_from_slice(&acc.map(|v| v / n));
        }
    });
    (w, h, out)
}

/// Linear light to the sRGB transfer curve (0..1 to 0..1).
#[inline]
pub(crate) fn srgb_encode(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Weighted sum of a pixel's three channels (luminance with `w` its weights).
#[inline]
pub(crate) fn dot(w: [f32; 3], p: &[f32]) -> f32 {
    w[0] * p[0] + w[1] * p[1] + w[2] * p[2]
}

/// The sRGB transfer curve back to linear light.
#[inline]
pub(crate) fn srgb_decode(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Hue (degrees), saturation and value; `None` for black and for greys, which
/// have no hue.
pub(crate) fn to_hsv(c: [f32; 3]) -> Option<(f32, f32, f32)> {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    if !(max > 0.0 && d > 0.0) {
        return None;
    }
    let sextant = if max == c[0] {
        (c[1] - c[2]) / d
    } else if max == c[1] {
        2.0 + (c[2] - c[0]) / d
    } else {
        4.0 + (c[0] - c[1]) / d
    };
    Some((sextant * 60.0, d / max, max))
}

/// [`to_hsv`] back to the three channels.
pub(crate) fn from_hsv(hue: f32, sat: f32, value: f32) -> [f32; 3] {
    let h = (hue / 60.0).rem_euclid(6.0);
    // How far each channel's own hue is from this one, 0 (none) to 1 (full).
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + h).rem_euclid(6.0);
        value * (1.0 - sat * k.min(4.0 - k).clamp(0.0, 1.0))
    })
}

/// Bilinear source position of full-resolution index `i` in a grid downscaled
/// by `f` with `n` cells (cell centres aligned): (lower, upper, weight of upper).
pub(crate) fn lerp_position(i: usize, f: usize, n: usize) -> (usize, usize, f32) {
    let s = ((i as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (n - 1) as f32);
    let lo = (s.floor() as usize).min(n - 1);
    (lo, (lo + 1).min(n - 1), s - lo as f32)
}

/// Block-averaged copy of an interleaved RGB image (about `target` samples).
pub(crate) fn downsample(
    rgb: &[f32],
    w: usize,
    h: usize,
    target: usize,
) -> (Vec<[f64; 3]>, usize, usize) {
    let block = (((w * h) as f64 / target as f64).sqrt().round() as usize).max(1);
    let (bw, bh) = ((w / block).max(1), (h / block).max(1));
    let blocks: Vec<[f64; 3]> = (0..bw * bh)
        .into_par_iter()
        .map(|i| {
            let (bx, by) = (i % bw, i / bw);
            let mut acc = [0.0f64; 3];
            let mut n = 0.0f64;
            for y in by * block..((by + 1) * block).min(h) {
                for x in bx * block..((bx + 1) * block).min(w) {
                    let p = &rgb[(y * w + x) * 3..(y * w + x) * 3 + 3];
                    for c in 0..3 {
                        acc[c] += f64::from(p[c]);
                    }
                    n += 1.0;
                }
            }
            acc.map(|v| v / n.max(1.0))
        })
        .collect();
    (blocks, bw, bh)
}

pub(crate) fn percentile(values: &mut [f64], q: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let i = ((values.len() - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize;
    *values.select_nth_unstable_by(i, f64::total_cmp).1
}

/// The line through `table`'s points at `x`; its end values beyond them.
pub(crate) fn points(table: &[(f64, f64)], x: f64) -> f64 {
    let (first, last) = (table[0], table[table.len() - 1]);
    match table.windows(2).find(|p| x < p[1].0) {
        Some(p) if x > first.0 => {
            let t = (x - p[0].0) / (p[1].0 - p[0].0);
            p[0].1 + (p[1].1 - p[0].1) * t
        }
        Some(_) => first.1,
        None => last.1,
    }
}

/// Sums over rectangles, for box means.
pub(crate) struct Integral {
    w: usize,
    h: usize,
    s: Vec<f64>,
}

impl Integral {
    pub(crate) fn new(f: &[f32], w: usize, h: usize) -> Integral {
        let mut s = vec![0.0f64; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0.0;
            for x in 0..w {
                row += f[y * w + x] as f64;
                s[(y + 1) * (w + 1) + x + 1] = s[y * (w + 1) + x + 1] + row;
            }
        }
        Integral { w, h, s }
    }

    /// The sum and count over the square of half-side `r` around (x, y),
    /// cut at the edges.
    pub(crate) fn square(&self, x: usize, y: usize, r: usize) -> (f64, f64) {
        let (x0, y0) = (x.saturating_sub(r), y.saturating_sub(r));
        let (x1, y1) = ((x + r + 1).min(self.w), (y + r + 1).min(self.h));
        let at = |x: usize, y: usize| self.s[y * (self.w + 1) + x];
        (
            at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0),
            ((x1 - x0) * (y1 - y0)) as f64,
        )
    }

    pub(crate) fn ring_mean(&self, x: usize, y: usize, outer: usize, inner: usize) -> f64 {
        let (so, no) = self.square(x, y, outer);
        let (si, ni) = self.square(x, y, inner);
        (so - si) / (no - ni).max(1.0)
    }
}

#[cfg(test)]
mod integral_tests {
    use super::Integral;

    #[test]
    fn ring_mean_of_a_flat_plane_is_the_plane_and_edges_are_cut() {
        let plane = vec![0.25f32; 20 * 10];
        let t = Integral::new(&plane, 20, 10);
        for (x, y) in [(0, 0), (10, 5), (19, 9)] {
            assert!((t.ring_mean(x, y, 4, 1) - 0.25).abs() < 1e-12);
        }
        assert_eq!(t.square(0, 0, 2), (0.25 * 9.0, 9.0));
    }
}
