// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared single-channel image filters: box blur, Gaussian blur, the guided
//! filter and its coefficients (Detail and Dehaze), and the RGB box downscale
//! they run it on. Planes are row-major, `w * h` values; edges are clamped.
//! Cost is independent of the radius (running sums), so large radii (Clarity,
//! Dehaze) stay cheap on 50+ MP images.

use rayon::prelude::*;

use crate::buffer::Image;

/// Linear luminance is clamped to ±this before it is encoded (and so are the
/// channels averaged by the colour-NR downscale): an extreme highlight then
/// acts like a bright point instead of swamping the running sums of the box
/// filters. Non-finite pixels are left as they are and skipped by the filters.
pub(crate) const MAX_LINEAR: f32 = 1e3;

/// The widest Gaussian (pixels): past any picture, and its box sizes still
/// fit their integers.
const MAX_SIGMA: f32 = 1e4;

/// Transpose a `w × h` plane into `h × w`.
pub(crate) fn transpose(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; src.len()];
    const B: usize = 32;
    out.par_chunks_mut(h * B)
        .enumerate()
        .for_each(|(bx, chunk)| {
            // chunk holds output rows x in [bx*B, bx*B+B), each of length h.
            let x0 = bx * B;
            let rows = chunk.len() / h;
            for y in 0..h {
                for dx in 0..rows {
                    chunk[dx * h + y] = src[y * w + x0 + dx];
                }
            }
        });
    out
}

/// Box blur of one row with radius `r` (window 2r+1), clamped edges, running
/// sum. A non-finite value counts as 0: in the sum it would never leave.
fn box_row(src: &[f32], dst: &mut [f32], r: usize) {
    let n = src.len();
    if n == 0 {
        return;
    }
    if r == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let at = |i: isize| {
        let v = src[i.clamp(0, n as isize - 1) as usize];
        if v.is_finite() { v } else { 0.0 }
    };
    let win = (2 * r + 1) as f32;
    let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
    for (i, d) in dst.iter_mut().enumerate() {
        *d = sum / win;
        let i = i as isize;
        sum += at(i + r as isize + 1) - at(i - r as isize);
    }
}

fn box_rows(src: &[f32], w: usize, r: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; src.len()];
    out.par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(d, s)| box_row(s, d, r));
    out
}

/// Separable box blur with radius `r` (window (2r+1)²).
pub fn box_blur(plane: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    assert_eq!(plane.len(), w * h);
    if r == 0 || plane.is_empty() {
        return plane.to_vec();
    }
    let horiz = box_rows(plane, w, r);
    let t = transpose(&horiz, w, h);
    let vert = box_rows(&t, h, r);
    transpose(&vert, h, w)
}

/// Gaussian blur with standard deviation `sigma` (pixels). Small sigmas use an
/// exact separable kernel; larger ones three box passes (error < 3%).
/// How far (pixels) [`gaussian_blur`] at `sigma` reaches.
pub(crate) fn gaussian_reach(sigma: f32) -> usize {
    if sigma < 0.3 || !sigma.is_finite() {
        0
    } else {
        (3.0 * sigma).ceil() as usize + 3
    }
}

/// How [`gaussian_blur`] blurs at a given sigma (for other backends too).
#[derive(Debug, Clone, PartialEq)]
pub enum GaussianPlan {
    /// No blur (sigma below 0.3).
    Identity,
    /// A normalised kernel of odd length `2r + 1`, applied along rows then
    /// columns, edges clamped.
    Kernel(Vec<f32>),
    /// Three box blurs with these integer radii, one after the other.
    Boxes([usize; 3]),
}

pub fn gaussian_plan(sigma: f32) -> GaussianPlan {
    if !sigma.is_finite() || sigma < 0.3 {
        return GaussianPlan::Identity;
    }
    if sigma <= 3.0 {
        return exact_gaussian_plan(sigma);
    }
    let sigma = sigma.min(MAX_SIGMA);
    // Three box passes approximating a Gaussian (Kovesi's box sizes).
    let n = 3.0f32;
    let w_ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - n * (wl * wl) as f32 - 4.0 * n * wl as f32 - 3.0 * n)
        / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round() as i32;
    GaussianPlan::Boxes(std::array::from_fn(|i| {
        let size = if (i as i32) < m { wl } else { wu };
        ((size - 1) / 2).max(0) as usize
    }))
}

/// The true kernel out to 3 sigma, whatever it costs: for small planes where
/// three boxes are too far off.
pub(crate) fn exact_gaussian_plan(sigma: f32) -> GaussianPlan {
    if sigma.is_nan() || sigma < 0.3 {
        return GaussianPlan::Identity;
    }
    let r = (3.0 * sigma).ceil() as isize;
    let mut k: Vec<f32> = (-r..=r)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let s: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= s);
    GaussianPlan::Kernel(k)
}

pub fn gaussian_blur(plane: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    gaussian_by(plane, w, h, &gaussian_plan(sigma))
}

/// [`gaussian_blur`] as `plan` says.
pub fn gaussian_by(plane: &[f32], w: usize, h: usize, plan: &GaussianPlan) -> Vec<f32> {
    assert_eq!(plane.len(), w * h);
    if plane.is_empty() {
        return plane.to_vec();
    }
    let k = match plan.clone() {
        GaussianPlan::Identity => return plane.to_vec(),
        GaussianPlan::Boxes(radii) => {
            let mut out = plane.to_vec();
            for r in radii {
                out = box_blur(&out, w, h, r);
            }
            return out;
        }
        GaussianPlan::Kernel(k) => k,
    };
    {
        let r = (k.len() / 2) as isize;
        let conv_rows = |src: &[f32], width: usize| -> Vec<f32> {
            let mut out = vec![0.0f32; src.len()];
            out.par_chunks_mut(width)
                .zip(src.par_chunks(width))
                .for_each(|(d, s)| {
                    let n = s.len() as isize;
                    for (i, dv) in d.iter_mut().enumerate() {
                        let mut acc = 0.0;
                        for (j, kv) in k.iter().enumerate() {
                            let idx = (i as isize + j as isize - r).clamp(0, n - 1) as usize;
                            acc += kv * s[idx];
                        }
                        *dv = acc;
                    }
                });
            out
        };
        let horiz = conv_rows(plane, w);
        let t = transpose(&horiz, w, h);
        let vert = conv_rows(&t, h);
        transpose(&vert, h, w)
    }
}

/// Guided filter (He, Sun & Tang, 2010): edge-preserving smoothing of `src`
/// steered by `guide`. `radius` is the box radius in pixels; `eps` the
/// regularisation (larger = smoother, in units of the signal squared).
pub fn guided_filter(
    guide: &[f32],
    src: &[f32],
    w: usize,
    h: usize,
    radius: usize,
    eps: f32,
) -> Vec<f32> {
    assert_eq!(guide.len(), w * h);
    assert_eq!(src.len(), w * h);
    let mean = |p: &[f32]| box_blur(p, w, h, radius);
    let mean_i = mean(guide);
    let mean_p = mean(src);
    let ii: Vec<f32> = guide.par_iter().map(|v| v * v).collect();
    let ip: Vec<f32> = guide
        .par_iter()
        .zip(src.par_iter())
        .map(|(a, b)| a * b)
        .collect();
    let corr_i = mean(&ii);
    let corr_ip = mean(&ip);
    let (a, b): (Vec<f32>, Vec<f32>) = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let var_i = corr_i[k] - mean_i[k] * mean_i[k];
            let cov_ip = corr_ip[k] - mean_i[k] * mean_p[k];
            let a = cov_ip / (var_i + eps);
            (a, mean_p[k] - a * mean_i[k])
        })
        .unzip();
    let mean_a = mean(&a);
    let mean_b = mean(&b);
    (0..w * h)
        .into_par_iter()
        .map(|k| mean_a[k] * guide[k] + mean_b[k])
        .collect()
}

/// Guided-filter coefficients (He, Sun & Tang) of several sources sharing one
/// guide: per source the box-averaged `(a, b)` with `q ≈ a · guide + b`, ready
/// to be upsampled and applied to a full-resolution guide. `|a|` is capped at
/// `max_slope` (with `b` recomputed, so local means are still reproduced).
pub(crate) fn guided_coefficients(
    guide: &[f32],
    srcs: &[Vec<f32>],
    w: usize,
    h: usize,
    r: f32,
    eps: f32,
    max_slope: f32,
) -> Vec<(Vec<f32>, Vec<f32>)> {
    let mean_i = box_blur_frac(guide, w, h, r);
    let ii: Vec<f32> = guide.par_iter().map(|v| v * v).collect();
    let var_i: Vec<f32> = box_blur_frac(&ii, w, h, r)
        .par_iter()
        .zip(&mean_i)
        .map(|(c, m)| (c - m * m).max(0.0))
        .collect();
    srcs.iter()
        .map(|src| {
            let mean_p = box_blur_frac(src, w, h, r);
            let ip: Vec<f32> = guide.par_iter().zip(src).map(|(a, b)| a * b).collect();
            let corr_ip = box_blur_frac(&ip, w, h, r);
            let (a, b): (Vec<f32>, Vec<f32>) = (0..w * h)
                .into_par_iter()
                .map(|i| {
                    let cov = corr_ip[i] - mean_i[i] * mean_p[i];
                    let a = (cov / (var_i[i] + eps)).clamp(-max_slope, max_slope);
                    (a, mean_p[i] - a * mean_i[i])
                })
                .unzip();
            (box_blur_frac(&a, w, h, r), box_blur_frac(&b, w, h, r))
        })
        .collect()
}

/// Separable box blur of radius `r` (pixels, fractional): the window holds
/// the `2⌊r⌋ + 1` nearest samples at full weight and the next one on each side
/// at weight `r − ⌊r⌋`, so the result changes continuously with `r`. Edges
/// clamped, running sums (cost independent of `r`); the vertical pass runs on
/// bands of rows, so no transposes are needed.
pub(crate) fn box_blur_frac(plane: &[f32], w: usize, h: usize, r: f32) -> Vec<f32> {
    debug_assert_eq!(plane.len(), w * h);
    // Radii beyond the larger side (runaway calibration values only) are capped there.
    let r = if r.is_nan() {
        0.0
    } else {
        r.min(w.max(h) as f32)
    };
    if r <= 0.0 || plane.is_empty() {
        return plane.to_vec();
    }
    let ri = r.floor() as usize;
    let f = r - ri as f32;
    let norm = ((2 * ri + 1) as f32 + 2.0 * f).recip();
    let mut horiz = vec![0.0f32; plane.len()];
    horiz
        .par_chunks_mut(w)
        .zip(plane.par_chunks(w))
        .for_each(|(dst, src)| {
            let n = src.len() as isize;
            let at = |i: isize| src[i.clamp(0, n - 1) as usize];
            let (ri, rn) = (ri as isize, ri as isize + 1);
            let mut sum: f32 = (-ri..=ri).map(at).sum();
            for (i, d) in dst.iter_mut().enumerate() {
                let i = i as isize;
                *d = (sum + f * (at(i - rn) + at(i + rn))) * norm;
                sum += at(i + rn) - at(i - ri);
            }
        });
    let band = (4 * ri).max(64);
    let mut out = vec![0.0f32; plane.len()];
    out.par_chunks_mut(band * w)
        .enumerate()
        .for_each(|(b, dst)| {
            let row = |y: isize| {
                let y = y.clamp(0, h as isize - 1) as usize;
                &horiz[y * w..(y + 1) * w]
            };
            let (ri, rn) = (ri as isize, ri as isize + 1);
            let y0 = (b * band) as isize;
            let mut sum = vec![0.0f32; w];
            for j in -ri..=ri {
                sum.iter_mut().zip(row(y0 + j)).for_each(|(s, &v)| *s += v);
            }
            for (dy, d) in dst.chunks_exact_mut(w).enumerate() {
                let y = y0 + dy as isize;
                let (above, below) = (row(y - rn), row(y + rn));
                for (((d, &s), &a), &b) in d.iter_mut().zip(&sum).zip(above).zip(below) {
                    *d = (s + f * (a + b)) * norm;
                }
                let (enter, leave) = (row(y + rn), row(y - ri));
                for ((s, &e), &l) in sum.iter_mut().zip(enter).zip(leave) {
                    *s += e - l;
                }
            }
        });
    out
}

/// Box-average downscale by an integer factor (partial blocks at the right and
/// bottom edges average what they cover). Non-finite pixels are left out and
/// channels clamped to ±[`MAX_LINEAR`], so one bad pixel cannot poison the
/// guided filter's running sums.
pub(crate) fn downscale(img: &Image, f: usize) -> (Vec<f32>, usize, usize) {
    let (w, h) = (img.width, img.height);
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = vec![0.0f32; sw * sh * 3];
    out.par_chunks_mut(sw * 3).enumerate().for_each(|(j, row)| {
        let (y0, y1) = (j * f, ((j + 1) * f).min(h));
        let mut count = vec![0u32; sw];
        for y in y0..y1 {
            let src = &img.rgb[y * w * 3..(y + 1) * w * 3];
            for (i, (acc, n)) in row.chunks_exact_mut(3).zip(&mut count).enumerate() {
                let (x0, x1) = (i * f, ((i + 1) * f).min(w));
                for p in src[x0 * 3..x1 * 3].chunks_exact(3) {
                    if p.iter().all(|v| v.is_finite()) {
                        for (a, &v) in acc.iter_mut().zip(p) {
                            *a += v.clamp(-MAX_LINEAR, MAX_LINEAR);
                        }
                        *n += 1;
                    }
                }
            }
        }
        for (acc, &n) in row.chunks_exact_mut(3).zip(&count) {
            if n > 0 {
                acc.iter_mut().for_each(|v| *v /= n as f32);
            }
        }
    });
    (out, sw, sh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(w: usize, h: usize) -> Vec<f32> {
        (0..w * h)
            .map(|i| ((i % w) as f32 * 0.37 + (i / w) as f32 * 0.11).sin())
            .collect()
    }

    #[test]
    fn one_broken_value_spoils_only_its_own_window() {
        let (w, h, r) = (40, 30, 3);
        let mut p = vec![0.5f32; w * h];
        p[10 * w + 10] = f32::INFINITY;
        p[20 * w + 5] = f32::NAN;
        let out = box_blur(&p, w, h, r);
        assert!(out.iter().all(|v| v.is_finite()));
        for at in [10 * w + 14, 14 * w + 10, 29 * w + 39] {
            assert!((out[at] - 0.5).abs() < 1e-5, "{at}: {}", out[at]);
        }
    }

    #[test]
    fn a_sigma_past_any_picture_still_plans() {
        assert_eq!(gaussian_plan(f32::INFINITY), GaussianPlan::Identity);
        assert_eq!(gaussian_reach(f32::INFINITY), 0);
        assert_eq!(gaussian_plan(1e30), gaussian_plan(MAX_SIGMA));
    }

    #[test]
    fn transpose_round_trips() {
        let (w, h) = (37, 53);
        let p = ramp(w, h);
        assert_eq!(transpose(&transpose(&p, w, h), h, w), p);
    }

    #[test]
    fn blurs_preserve_constants() {
        let (w, h) = (40, 30);
        let c = vec![0.42f32; w * h];
        for out in [
            box_blur(&c, w, h, 5),
            gaussian_blur(&c, w, h, 1.5),
            gaussian_blur(&c, w, h, 12.0),
        ] {
            assert!(out.iter().all(|v| (v - 0.42).abs() < 1e-5));
        }
    }

    #[test]
    fn box_blur_matches_brute_force() {
        let (w, h, r) = (23, 17, 3usize);
        let p = ramp(w, h);
        let fast = box_blur(&p, w, h, r);
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0.0;
                for dy in -(r as isize)..=r as isize {
                    for dx in -(r as isize)..=r as isize {
                        let xx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                        let yy = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                        acc += p[yy * w + xx];
                    }
                }
                let brute = acc / ((2 * r + 1) * (2 * r + 1)) as f32;
                assert!((fast[y * w + x] - brute).abs() < 1e-4, "({x},{y})");
            }
        }
    }

    #[test]
    fn gaussian_spreads_an_impulse_with_the_right_width() {
        let (w, h) = (201, 201);
        for sigma in [2.0f32, 8.0] {
            let mut p = vec![0.0f32; w * h];
            p[100 * w + 100] = 1.0;
            let out = gaussian_blur(&p, w, h, sigma);
            let total: f32 = out.iter().sum();
            assert!((total - 1.0).abs() < 1e-3, "mass {total}");
            // Variance along x of the centre row's marginal.
            let mut var = 0.0;
            for y in 0..h {
                for x in 0..w {
                    var += out[y * w + x] * ((x as f32 - 100.0).powi(2));
                }
            }
            let measured = var.sqrt();
            assert!(
                (measured - sigma).abs() / sigma < 0.05,
                "sigma {sigma} measured {measured}"
            );
        }
    }

    #[test]
    fn guided_filter_preserves_edges_and_smooths_flats() {
        let (w, h) = (64, 32);
        // Step edge with mild noise on each side.
        let src: Vec<f32> = (0..w * h)
            .map(|i| {
                let x = i % w;
                let base = if x < w / 2 { 0.2 } else { 0.8 };
                base + 0.02 * ((i * 7919) % 13) as f32 / 13.0
            })
            .collect();
        let out = guided_filter(&src, &src, w, h, 4, 1e-3);
        // Edge stays sharp: values two pixels either side of the edge remain far apart.
        let row = 16 * w;
        assert!(out[row + w / 2 + 2] - out[row + w / 2 - 3] > 0.5);
        // Flat regions are smoothed (noise reduced).
        let flat: Vec<f32> = (8..24).map(|x| out[row + x]).collect();
        let spread = flat.iter().cloned().fold(f32::MIN, f32::max)
            - flat.iter().cloned().fold(f32::MAX, f32::min);
        assert!(spread < 0.012, "spread {spread}");
    }
}
