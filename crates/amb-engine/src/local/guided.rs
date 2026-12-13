// SPDX-License-Identifier: GPL-3.0-or-later
//! The edge-preserving base Highlights and Shadows work on: the fast
//! guided filter (He & Sun, 2015) with a plane as its own guide, at fractional
//! radii.

use std::borrow::Cow;

use rayon::prelude::*;

/// Smallest box half-width (pixels): the window never drops below two pixels,
/// even on tiny thumbnails.
const MIN_BOX_RADIUS: f32 = 0.5;

/// Rows per parallel block in the vertical box pass.
const BOX_ROW_BLOCK: usize = 64;

/// Upper bound on the subsampling factor.
const GUIDED_MAX_SUBSAMPLE: usize = 8;

/// Box half-width at `scale` for a half-width of `r_ref` pixels at the 24 MP
/// reference. The whole window (`2r + 1` pixels) scales with the image, so
/// small radii on previews keep the same extent relative to the picture.
pub(crate) fn scaled_radius(r_ref: f32, scale: f32) -> f32 {
    ((r_ref + 0.5) * scale - 0.5).max(MIN_BOX_RADIUS)
}

/// How far (pixels) a [`GuidedBase`] of `radius` reaches: two nested box
/// windows on the subsampled copy, plus the subsampling and the upsampling.
pub(crate) fn guided_reach(radius: f32, low_res_radius: f32) -> usize {
    let s = ((radius / low_res_radius.max(1.0)).round() as usize).clamp(1, GUIDED_MAX_SUBSAMPLE);
    let r = (((2.0 * radius + 1.0) / s as f32 - 1.0) / 2.0).max(MIN_BOX_RADIUS);
    (2 * (r.ceil() as usize + 1) + 2) * s
}

/// Edge-preserving base of a plane: the guided filter with the plane as its
/// own guide, fractional box radius `radius` (pixels; the window spans
/// `2 · radius + 1` of them) and regularisation `eps`, stored as
/// its linear coefficients (`base = A · src + B`). Radii above
/// `low_res_radius` use the fast guided filter (He & Sun, 2015): `A` and `B` are
/// found on a box-subsampled copy and bilinearly upsampled when a row is
/// evaluated, so edges stay as sharp as the input while cost and memory drop
/// with the square of the subsampling and no full-size base plane is stored.
pub(crate) struct GuidedBase {
    a: Vec<f32>,
    b: Vec<f32>,
    /// Subsampling factor and low-resolution size.
    s: usize,
    wl: usize,
    hl: usize,
    /// Horizontal interpolation (left, right, fraction) per full-res column.
    xs: Vec<(usize, usize, f32)>,
}

/// The numbers of a [`GuidedBase`] (for other backends too): `A` and `B`
/// are found on an `s`-times box-subsampled `wl × hl` copy with fractional
/// box radius `r` and regularisation `eps`, then bilinearly upsampled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuidedPlan {
    pub s: usize,
    pub r: f32,
    pub eps: f32,
    pub wl: usize,
    pub hl: usize,
}

impl GuidedPlan {
    pub(crate) fn new(w: usize, h: usize, radius: f32, eps: f32, low_res_radius: f32) -> Self {
        let eps = eps.max(1e-8);
        let s = ((radius / low_res_radius.max(1.0)).round() as usize)
            .clamp(1, GUIDED_MAX_SUBSAMPLE)
            .min(w.min(h).max(1));
        // The same window extent in low-resolution pixels (fractional, so the
        // filter scale varies continuously with `radius`).
        let r = (((2.0 * radius + 1.0) / s as f32 - 1.0) / 2.0).max(MIN_BOX_RADIUS);
        GuidedPlan {
            s,
            r,
            eps,
            wl: w.div_ceil(s),
            hl: h.div_ceil(s),
        }
    }
}

impl GuidedBase {
    pub(crate) fn new(
        src: &[f32],
        w: usize,
        h: usize,
        radius: f32,
        eps: f32,
        low_res_radius: f32,
    ) -> Self {
        let GuidedPlan { s, r, eps, wl, hl } = GuidedPlan::new(w, h, radius, eps, low_res_radius);
        let low = if s == 1 {
            Cow::Borrowed(src)
        } else {
            Cow::Owned(downsample(src, w, h, s))
        };
        let mean = frac_box_blur(&low, wl, hl, r);
        let squares: Vec<f32> = low.par_iter().map(|v| v * v).collect();
        let corr = frac_box_blur(&squares, wl, hl, r);
        drop(squares);
        let (a, b): (Vec<f32>, Vec<f32>) = mean
            .par_iter()
            .zip(corr.par_iter())
            .map(|(&m, &c)| {
                let var = (c - m * m).max(0.0);
                let a = var / (var + eps);
                (a, m - a * m)
            })
            .unzip();
        drop((mean, corr));
        let a = frac_box_blur(&a, wl, hl, r);
        let b = frac_box_blur(&b, wl, hl, r);
        let xs = (0..w).map(|x| Self::coord(x, s, wl)).collect();
        GuidedBase {
            a,
            b,
            s,
            wl,
            hl,
            xs,
        }
    }

    /// Low-res sample j sits at the centre of block j, i.e. at full-res
    /// coordinate (j + 0.5) · s - 0.5. Returns (left, right, fraction).
    fn coord(x: usize, s: usize, n: usize) -> (usize, usize, f32) {
        let f = ((x as f32 + 0.5) / s as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let i0 = (f as usize).min(n - 1);
        (i0, (i0 + 1).min(n - 1), f - i0 as f32)
    }

    /// Base values of full-res row `y`, whose input values are `src_row`.
    pub(crate) fn row(&self, y: usize, src_row: &[f32], out: &mut [f32]) {
        let wl = self.wl;
        let (y0, y1, ty) = Self::coord(y, self.s, self.hl);
        let (a0, a1) = (&self.a[y0 * wl..][..wl], &self.a[y1 * wl..][..wl]);
        let (b0, b1) = (&self.b[y0 * wl..][..wl], &self.b[y1 * wl..][..wl]);
        for ((o, &i), &(x0, x1, tx)) in out.iter_mut().zip(src_row).zip(&self.xs) {
            let bilerp = |p0: &[f32], p1: &[f32]| {
                let top = p0[x0] + (p0[x1] - p0[x0]) * tx;
                let bottom = p1[x0] + (p1[x1] - p1[x0]) * tx;
                top + (bottom - top) * ty
            };
            *o = bilerp(a0, a1) * i + bilerp(b0, b1);
        }
    }
}

/// Full-size base plane (tests and diagnostics).
#[cfg(test)]
pub(super) fn guided_base(
    src: &[f32],
    w: usize,
    h: usize,
    radius: f32,
    eps: f32,
    low_res_radius: f32,
) -> Vec<f32> {
    let g = GuidedBase::new(src, w, h, radius, eps, low_res_radius);
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w)
        .enumerate()
        .for_each(|(y, row)| g.row(y, &src[y * w..(y + 1) * w], row));
    out
}

/// Separable box blur with a fractional radius `r`: a window of `2r + 1`
/// pixels whose two end taps are weighted by the fractional part of `r`,
/// clamped edges. Equals `filters::box_blur` at integer radii and varies
/// continuously in between. Running sums, so the cost does not grow with `r`.
pub(super) fn frac_box_blur(plane: &[f32], w: usize, h: usize, r: f32) -> Vec<f32> {
    debug_assert_eq!(plane.len(), w * h);
    if r <= 0.0 || plane.is_empty() {
        return plane.to_vec();
    }
    let n = r.floor() as isize;
    let f = r - n as f32;
    let norm = 1.0 / (2.0 * r + 1.0);
    let mut horiz = vec![0.0f32; plane.len()];
    horiz
        .par_chunks_mut(w)
        .zip(plane.par_chunks(w))
        .for_each(|(dst, src)| {
            let len = src.len() as isize;
            let at = |i: isize| src[i.clamp(0, len - 1) as usize];
            let mut sum: f32 = (-n..=n).map(at).sum();
            for (i, d) in dst.iter_mut().enumerate() {
                let i = i as isize;
                *d = (sum + f * (at(i - n - 1) + at(i + n + 1))) * norm;
                sum += at(i + n + 1) - at(i - n);
            }
        });
    // Vertical pass on whole rows: blocks of output rows in parallel, each
    // with its own running column sums (contiguous, vectorisable).
    let rows = |j: isize| {
        let j = j.clamp(0, h as isize - 1) as usize;
        &horiz[j * w..(j + 1) * w]
    };
    let mut out = vec![0.0f32; plane.len()];
    out.par_chunks_mut(w * BOX_ROW_BLOCK)
        .enumerate()
        .for_each(|(block, chunk)| {
            let y0 = (block * BOX_ROW_BLOCK) as isize;
            let mut sum = vec![0.0f32; w];
            for j in y0 - n..=y0 + n {
                sum.iter_mut().zip(rows(j)).for_each(|(s, &v)| *s += v);
            }
            for (dy, o) in chunk.chunks_exact_mut(w).enumerate() {
                let y = y0 + dy as isize;
                let (above, below) = (rows(y - n - 1), rows(y + n + 1));
                for (((o, &s), &a), &b) in o.iter_mut().zip(&sum).zip(above).zip(below) {
                    *o = (s + f * (a + b)) * norm;
                }
                let leaving = rows(y - n);
                for ((s, &add), &sub) in sum.iter_mut().zip(below).zip(leaving) {
                    *s += add - sub;
                }
            }
        });
    out
}

/// Box-average `s × s` blocks (partial blocks at the right and bottom edges
/// average the pixels they have).
fn downsample(src: &[f32], w: usize, h: usize, s: usize) -> Vec<f32> {
    let (wl, hl) = (w.div_ceil(s), h.div_ceil(s));
    let mut out = vec![0.0f32; wl * hl];
    out.par_chunks_mut(wl).enumerate().for_each(|(j, row)| {
        let (y0, y1) = (j * s, ((j + 1) * s).min(h));
        for (i, o) in row.iter_mut().enumerate() {
            let (x0, x1) = (i * s, ((i + 1) * s).min(w));
            let sum: f32 = (y0..y1)
                .map(|y| src[y * w + x0..y * w + x1].iter().sum::<f32>())
                .sum();
            *o = sum / ((x1 - x0) * (y1 - y0)) as f32;
        }
    });
    debug_assert_eq!(out.len(), wl * hl);
    out
}
